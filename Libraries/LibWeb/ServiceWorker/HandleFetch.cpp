/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/HashMap.h>
#include <AK/NeverDestroyed.h>
#include <LibCore/EventLoop.h>
#include <LibGC/Function.h>
#include <LibGC/Root.h>
#include <LibHTTP/HeaderList.h>
#include <LibJS/Runtime/VM.h>
#include <LibWeb/DOM/AbortSignal.h>
#include <LibWeb/Fetch/Infrastructure/FetchController.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/Page/Page.h>
#include <LibWeb/ServiceWorker/FetchEventAbortSignal.h>
#include <LibWeb/ServiceWorker/HandleFetch.h>
#include <LibWeb/ServiceWorker/ServiceWorkerGlobalScope.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>

namespace Web::ServiceWorker {

// NB: The request crosses over to another thread, so it gets a copy of its own, sharing nothing that is reference counted
//     without atomics.
static NonnullRefPtr<Fetch::Infrastructure::Request> copy_of_request_for_another_thread(Fetch::Infrastructure::Request const& request)
{
    auto copy = request.clone();
    if (auto const& overrides = copy->generated_header_overrides()) {
        auto overrides_copy = HTTP::HeaderList::create();
        for (auto const& header : *overrides)
            overrides_copy->append(header);
        copy->set_generated_header_overrides(move(overrides_copy));
    }
    return copy;
}

using AbortSteps = GC::Function<void(Optional<IPC::MessageDataType>)>;

static auto& fetch_event_abort_steps()
{
    static thread_local NeverDestroyed<HashMap<u64, GC::Root<AbortSteps>>> steps;
    return *steps;
}

void clear_fetch_event_abort_signals()
{
    fetch_event_abort_steps().clear();
}

FetchEventAbortSignal::FetchEventAbortSignal() = default;

FetchEventAbortSignal::~FetchEventAbortSignal()
{
    if (m_target.has_value()) {
        m_target->loop->deferred_invoke([token = m_target->token] {
            fetch_event_abort_steps().remove(token);
        });
    }
}

void FetchEventAbortSignal::Target::post_abort(SerializedReason reason)
{
    loop->deferred_invoke([token = token, reason = move(reason)] mutable {
        if (auto steps = fetch_event_abort_steps().take(token); steps.has_value())
            (*steps)->function()(move(reason));
    });
}

void FetchEventAbortSignal::abort(Optional<HTML::IPCSerializationRecord> const& reason)
{
    MutexLocker locker(m_mutex);
    if (m_aborted)
        return;
    m_aborted = true;
    // Only the serialized bytes can be sent to another agent, not any same-agent buffer aliases.
    if (reason.has_value())
        m_reason = reason->data;
    if (m_target.has_value())
        m_target.release_value().post_abort(exchange(m_reason, {}));
}

static void signal_fetch_event_abort(DOM::AbortSignal& signal, ServiceWorkerGlobalScope& scope, Optional<IPC::MessageDataType> reason)
{
    auto& realm = Bindings::main_world_realm(scope);
    Optional<HTML::IPCSerializationRecord> record;
    if (reason.has_value())
        record = HTML::IPCSerializationRecord { reason.release_value() };
    signal.signal_abort(Fetch::Infrastructure::deserialize_serialized_abort_reason(realm.global_object(), record), realm.global_object());
}

void FetchEventAbortSignal::follow(DOM::AbortSignal& signal, ServiceWorkerGlobalScope& scope)
{
    static thread_local u64 next_token = 0;
    auto token = next_token++;
    auto step = GC::create_function(GC::Heap::the(), GC::captures(signal, scope), [](auto& signal, auto& scope, SerializedReason reason) {
        HTML::queue_global_task(HTML::Task::Source::Networking, Bindings::main_world_realm(scope).global_object(), GC::create_function(GC::Heap::the(), GC::captures(signal, scope, move(reason)), [](auto& signal, auto& scope, auto& reason) {
            HTML::TemporaryExecutionContext context { Bindings::main_world_realm(scope), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
            signal_fetch_event_abort(signal, scope, move(reason));
        }));
    });
    fetch_event_abort_steps().set(token, GC::make_root(step));

    SerializedReason reason;
    {
        MutexLocker locker(m_mutex);
        if (!m_aborted) {
            m_target = Target { Core::EventLoop::current_weak(), token };
            return;
        }
        reason = exchange(m_reason, {});
    }

    fetch_event_abort_steps().remove(token);
    signal_fetch_event_abort(signal, scope, move(reason));
}

// https://w3c.github.io/ServiceWorker/#handle-fetch
void handle_fetch(GC::Ref<Fetch::Infrastructure::FetchController> controller, NonnullRefPtr<Fetch::Infrastructure::Request> request)
{
    // NB: The agent that started the fetch decided as it started that the client's active service worker handles the
    //     request, the steps up to queueing the fetch event on the worker.
    auto on_response = GC::create_function(GC::Heap::the(), GC::captures(controller), [](GC::Ref<Fetch::Infrastructure::FetchController>& controller, RefPtr<Fetch::Infrastructure::Response> response) {
        controller->resolve_service_worker_fetch(move(response));
    });
    auto abort_signal = adopt_ref(*new FetchEventAbortSignal);
    controller->add_service_worker_fetch_abort_signal(abort_signal);

    if (controller->hands_fetch_to_owners_service_worker()) {
        controller->page()->client().hand_fetch_to_owners_service_worker(copy_of_request_for_another_thread(request), controller->service_worker_client_id(), controller->is_dedicated_worker_script_fetch(), abort_signal, on_response);
        return;
    }

    auto const& active_worker = controller->service_worker_to_handle_fetch();

    // AD-HOC: A worker that is gone or no longer activated cannot handle the request, which goes on to the network.
    if (!active_worker || !active_worker->agent || active_worker->state != ServiceWorkerState::Activated) {
        controller->resolve_service_worker_fetch(nullptr);
        return;
    }

    // AD-HOC: Main fetch can change a navigation's URL after its worker was picked (an HSTS upgrade, say), and a
    //         worker only handles navigations to its own origin, so any other goes on to the network.
    if (request->is_navigation_request() && !active_worker->script_url.origin().is_same_origin(request->current_url().origin())) {
        controller->resolve_service_worker_fetch(nullptr);
        return;
    }

    auto request_for_worker = copy_of_request_for_another_thread(request);

    // AD-HOC: A navigation that followed redirects reaches the worker as a request for the URL the redirects led to, as
    //         in other engines. Its redirect mode is "manual", so a response to a forwarded event.request must not list
    //         the earlier hops, which the request keeps only for its SameSite and Fetch Metadata checks.
    if (request_for_worker->is_navigation_request())
        request_for_worker->move_earlier_hops_out_of_url_list();

    active_worker->agent->dispatch_service_worker_fetch_event(move(request_for_worker), controller->service_worker_client_id(), controller->service_worker_resulting_client_id(), move(abort_signal), on_response);
}

}
