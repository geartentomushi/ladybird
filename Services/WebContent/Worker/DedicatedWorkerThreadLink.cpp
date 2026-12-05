/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibCore/EventLoop.h>
#include <LibWeb/HTML/Scripting/ScriptAbortHandle.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/ServiceWorker/Client.h>
#include <LibWeb/ServiceWorker/FetchEventAbortSignal.h>
#include <LibWeb/WebLocks/AbstractOperations.h>
#include <WebContent/Worker/ConnectionFromClient.h>
#include <WebContent/Worker/DedicatedWorkerThreadLink.h>

namespace WebWorker {

NonnullRefPtr<DedicatedWorkerThreadLink> DedicatedWorkerThreadLink::create(Web::HTML::WorkerAgentOwnerToken owner_token)
{
    return adopt_ref(*new DedicatedWorkerThreadLink(owner_token));
}

DedicatedWorkerThreadLink::DedicatedWorkerThreadLink(Web::HTML::WorkerAgentOwnerToken owner_token)
    : Web::HTML::DedicatedWorkerThreadLink(Web::HTML::WorkerAgentParent::navigation_preload_settings(owner_token))
    , m_owner_token(owner_token)
    , m_owner_event_loop(Core::EventLoop::current_weak())
{
}

DedicatedWorkerThreadLink::~DedicatedWorkerThreadLink() = default;

void DedicatedWorkerThreadLink::attach_worker_connection(ConnectionFromClient& connection)
{
    m_worker_connection = &connection;
    auto worker_lock_agent_id = Web::WebLocks::lock_agent_id();

    MutexLocker locker(m_mutex);
    m_worker_event_loop = Core::EventLoop::current_weak();
    m_worker_script_abort_handle = connection.script_abort_handle();
    m_worker_lock_agent_id = worker_lock_agent_id;
    for (auto& task : m_tasks_posted_before_worker_attached)
        Core::deferred_invoke(run_on_attached_worker_connection(move(task)));
    m_tasks_posted_before_worker_attached.clear();
}

void DedicatedWorkerThreadLink::detach_worker_connection()
{
    m_worker_connection = nullptr;
}

Function<void()> DedicatedWorkerThreadLink::run_on_attached_worker_connection(WorkerConnectionTask task)
{
    return [link = NonnullRefPtr { *this }, task = move(task)] {
        if (link->m_worker_connection)
            task(*link->m_worker_connection);
    };
}

void DedicatedWorkerThreadLink::post_to_worker(WorkerConnectionTask task)
{
    MutexLocker locker(m_mutex);
    if (!m_worker_event_loop) {
        m_tasks_posted_before_worker_attached.append(move(task));
        return;
    }
    m_worker_event_loop->deferred_invoke(run_on_attached_worker_connection(move(task)));
}

void DedicatedWorkerThreadLink::post_to_owner(Function<void()> function)
{
    m_owner_event_loop->deferred_invoke(move(function));
}

void DedicatedWorkerThreadLink::terminate()
{
    RefPtr<Web::HTML::ScriptAbortHandle> worker_script_abort_handle;
    u64 worker_lock_agent_id = 0;
    {
        MutexLocker locker(m_mutex);
        worker_script_abort_handle = m_worker_script_abort_handle;
        worker_lock_agent_id = m_worker_lock_agent_id;
    }
    if (worker_script_abort_handle)
        worker_script_abort_handle->abort_script();

    // NB: The worker may be stuck in script and never get to close, so its locks go from here.
    if (worker_lock_agent_id != 0)
        Web::WebLocks::terminate_remaining_locks_and_requests(worker_lock_agent_id);

    post_to_worker([](ConnectionFromClient& connection) {
        connection.close_worker();
    });
}

void DedicatedWorkerThreadLink::report_script_load_failure_to_owner()
{
    post_to_owner([owner_token = m_owner_token] {
        Web::HTML::WorkerAgentParent::did_fail_loading_worker_script(owner_token);
    });
}

void DedicatedWorkerThreadLink::report_exception_to_owner(Utf16String message, Utf16String filename, u32 lineno, u32 colno)
{
    post_to_owner([owner_token = m_owner_token, message = move(message), filename = move(filename), lineno, colno] mutable {
        Web::HTML::WorkerAgentParent::did_report_worker_exception(owner_token, move(message), move(filename), lineno, colno);
    });
}

void DedicatedWorkerThreadLink::report_content_security_policy_violation_to_owner(u64 policy_index, String effective_directive, URL::URL const& resource)
{
    auto resource_without_thread_unsafe_blob_url_entry = resource;
    resource_without_thread_unsafe_blob_url_entry.set_blob_url_entry({});
    post_to_owner([owner_token = m_owner_token, policy_index, effective_directive = move(effective_directive), resource = move(resource_without_thread_unsafe_blob_url_entry)] mutable {
        Web::HTML::WorkerAgentParent::did_report_content_security_policy_violation(owner_token, policy_index, move(effective_directive), move(resource));
    });
}

void DedicatedWorkerThreadLink::report_close_to_owner()
{
    post_to_owner([owner_token = m_owner_token] {
        Web::HTML::WorkerAgentParent::did_close_worker(owner_token);
    });
}

void DedicatedWorkerThreadLink::report_death_to_owner()
{
    post_to_owner([owner_token = m_owner_token] {
        Web::HTML::WorkerAgentParent::did_worker_agent_die(owner_token);
    });
}

void DedicatedWorkerThreadLink::report_service_worker_lifecycle_step_result_to_owner(u64 request_id, bool succeeded)
{
    post_to_owner([owner_token = m_owner_token, request_id, succeeded] {
        Web::HTML::WorkerAgentParent::did_finish_service_worker_lifecycle_step(owner_token, request_id, succeeded);
    });
}

void DedicatedWorkerThreadLink::report_service_worker_fetch_event_result_to_owner(u64 request_id, RefPtr<Web::Fetch::Infrastructure::Response> response)
{
    post_to_owner([owner_token = m_owner_token, request_id, response = move(response)] mutable {
        Web::HTML::WorkerAgentParent::did_finish_service_worker_fetch_event(owner_token, request_id, move(response));
    });
}

void DedicatedWorkerThreadLink::hand_fetch_to_owners_service_worker(NonnullRefPtr<Web::Fetch::Infrastructure::Request> request, String client_id, bool is_worker_script_fetch, NonnullRefPtr<Web::ServiceWorker::FetchEventAbortSignal> abort_signal, u64 fetch_id)
{
    post_to_owner([link = NonnullRefPtr { *this }, request = move(request), client_id = move(client_id), is_worker_script_fetch, abort_signal = move(abort_signal), fetch_id] mutable {
        Web::HTML::WorkerAgentParent::handle_fetch_of_dedicated_worker(link->m_owner_token, move(request), move(client_id), is_worker_script_fetch, move(abort_signal), [link, fetch_id](bool is_controlled, RefPtr<Web::Fetch::Infrastructure::Response> response) mutable {
            link->post_to_worker([fetch_id, is_controlled, response = move(response)](ConnectionFromClient& connection) mutable {
                connection.page_host().did_handle_fetch_in_owner(fetch_id, is_controlled, move(response));
            });
        });
    });
}

void DedicatedWorkerThreadLink::dispatch_service_worker_fetch_event(NonnullRefPtr<Web::Fetch::Infrastructure::Request> request, String client_id, String resulting_client_id, NonnullRefPtr<Web::ServiceWorker::FetchEventAbortSignal> abort_signal, u64 request_id)
{
    post_to_worker([request = move(request), client_id = move(client_id), resulting_client_id = move(resulting_client_id), abort_signal = move(abort_signal), request_id](ConnectionFromClient& connection) mutable {
        connection.dispatch_service_worker_fetch_event(move(request), move(client_id), move(resulting_client_id), move(abort_signal), request_id);
    });
}

void DedicatedWorkerThreadLink::run_service_worker_lifecycle_step(Web::HTML::ServiceWorkerLifecycleStep step, u64 request_id)
{
    post_to_worker([step, request_id](ConnectionFromClient& connection) {
        connection.run_service_worker_lifecycle_step(step, request_id);
    });
}

void DedicatedWorkerThreadLink::query_service_worker_clients(u64 request_id, Optional<Utf16String> id, Web::Bindings::ClientType type, bool include_uncontrolled)
{
    post_to_owner([link = NonnullRefPtr { *this }, request_id, id = move(id), type, include_uncontrolled] {
        bool insecure_client = false;
        auto clients = Web::HTML::WorkerAgentParent::query_service_worker_clients(link->owner_token(), id, type, include_uncontrolled, insecure_client);
        link->post_to_worker([request_id, clients = move(clients), insecure_client](ConnectionFromClient& connection) mutable {
            connection.did_query_service_worker_clients(request_id, move(clients), insecure_client);
        });
    });
}

void DedicatedWorkerThreadLink::claim_service_worker_clients(u64 request_id)
{
    post_to_owner([link = NonnullRefPtr { *this }, request_id] {
        Web::HTML::WorkerAgentParent::claim_service_worker_clients(link->owner_token());
        link->post_to_worker([request_id](ConnectionFromClient& connection) {
            connection.did_query_service_worker_clients(request_id, {}, false);
        });
    });
}

void DedicatedWorkerThreadLink::request_service_worker_skip_waiting(u64 request_id)
{
    post_to_owner([link = NonnullRefPtr { *this }, request_id] {
        Web::HTML::WorkerAgentParent::request_service_worker_skip_waiting(link->owner_token());
        link->post_to_worker([request_id](ConnectionFromClient& connection) {
            connection.did_query_service_worker_clients(request_id, {}, false);
        });
    });
}

void DedicatedWorkerThreadLink::store_service_worker_script_resource(Web::HTML::ServiceWorkerScriptResource resource)
{
    resource.request_url.set_blob_url_entry({});
    for (auto& url : resource.response_urls)
        url.set_blob_url_entry({});
    post_to_owner([owner_token = m_owner_token, resource = move(resource)] mutable {
        Web::HTML::WorkerAgentParent::store_service_worker_script_resource(owner_token, move(resource));
    });
}

void DedicatedWorkerThreadLink::service_worker_message_finished()
{
    post_to_owner([owner_token = m_owner_token] {
        Web::HTML::WorkerAgentParent::service_worker_message_finished(owner_token);
    });
}

void DedicatedWorkerThreadLink::post_message_to_service_worker_client(Web::HTML::EnvironmentId id, Web::HTML::SerializedTransferRecord message)
{
    message.serialized.same_agent_side_table = nullptr;
    post_to_owner([owner_token = m_owner_token, id = move(id), message = move(message)] mutable {
        Web::HTML::WorkerAgentParent::post_message_to_service_worker_client(owner_token, id, move(message));
    });
}

void DedicatedWorkerThreadLink::post_message_to_service_worker(Optional<Web::ServiceWorker::ClientSnapshot> source, URL::Origin origin, Web::HTML::SerializedTransferRecord message)
{
    message.serialized.same_agent_side_table = nullptr;
    post_to_worker([source = move(source), origin = move(origin), message = move(message)](ConnectionFromClient& connection) mutable {
        connection.post_message_to_service_worker(move(source), move(origin), move(message));
    });
}

void DedicatedWorkerThreadLink::rtc_transform_init(u64 transform_id, Web::HTML::SerializedTransferRecord options_record)
{
    post_to_worker([transform_id, options_record = move(options_record)](ConnectionFromClient& connection) mutable {
        connection.rtc_transform_init(transform_id, move(options_record));
    });
}

void DedicatedWorkerThreadLink::rtc_transform_teardown(u64 transform_id)
{
    post_to_worker([transform_id](ConnectionFromClient& connection) {
        connection.rtc_transform_teardown(transform_id);
    });
}

void DedicatedWorkerThreadLink::rtc_transform_encoded_frame(u64 transform_id, Web::WebRTC::EncodedFrame frame)
{
    post_to_worker([transform_id, frame = move(frame)](ConnectionFromClient& connection) mutable {
        connection.rtc_transform_encoded_frame(transform_id, move(frame));
    });
}

}
