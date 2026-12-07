/*
 * Copyright (c) 2023, Andrew Kaster <akaster@serenityos.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Atomic.h>
#include <AK/Diagnostics.h>
#include <AK/HashMap.h>
#include <AK/Mutex.h>
#include <AK/NeverDestroyed.h>
#include <AK/QuickSort.h>
#include <LibCore/EventLoop.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/Responses.h>
#include <LibGC/Heap.h>
#include <LibWeb/Bindings/PrincipalHostDefined.h>
#include <LibWeb/Bindings/WrapperWorld.h>
#include <LibWeb/ContentSecurityPolicy/BlockingAlgorithms.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/DOM/Event.h>
#include <LibWeb/DOM/EventTarget.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/EventNames.h>
#include <LibWeb/HTML/MessagePort.h>
#include <LibWeb/HTML/Navigator.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/ExceptionReporter.h>
#include <LibWeb/HTML/Window.h>
#include <LibWeb/HTML/Worker.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/HTML/WorkerGlobalScope.h>
#include <LibWeb/HTML/WorkerNavigator.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/Page/Page.h>
#include <LibWeb/ServiceWorker/Client.h>
#include <LibWeb/ServiceWorker/FetchEventAbortSignal.h>
#include <LibWeb/ServiceWorker/Job.h>
#include <LibWeb/ServiceWorker/Registration.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/ServiceWorker/ServiceWorkerContainer.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>
#include <LibWeb/StorageAPI/StorageKey.h>
#include <LibWebCommon/ContentSecurityPolicy/Directives/Names.h>
#include <LibWebCommon/HTML/PolicyContainers.h>

namespace Web::HTML {

GC_DEFINE_ALLOCATOR(WorkerAgentParent);

struct NavigationWorkerOwners {
    Mutex mutex;
    HashMap<WorkerAgentOwnerToken, NonnullRefPtr<Core::WeakEventLoopReference>> loops;
};

static NavigationWorkerOwners& navigation_worker_owners()
{
    static NeverDestroyed<NavigationWorkerOwners> owners;
    return *owners;
}

struct NavigationFetchReply {
    AK_ALLOC_WITH_KMALLOC;

    NonnullRefPtr<Core::WeakEventLoopReference> caller;
    WorkerAgentParent::DedicatedWorkerFetchReply reply;
    bool dispatched { false };

    ~NavigationFetchReply()
    {
        if (reply)
            complete(dispatched ? RefPtr<Fetch::Infrastructure::Response> { Fetch::Infrastructure::Response::network_error("The service worker owner stopped during navigation"_string) } : nullptr);
    }

    void complete(RefPtr<Fetch::Infrastructure::Response> response)
    {
        caller->deferred_invoke([reply = move(reply), dispatched = dispatched, response = move(response)] mutable {
            reply(dispatched, move(response));
        });
    }
};

static HashMap<WorkerAgentOwnerToken, GC::Ref<WorkerAgentParent>>& worker_agent_parents()
{
    using Parents = HashMap<WorkerAgentOwnerToken, GC::Ref<WorkerAgentParent>>;
    // NB: Free what this thread kept when it exits.
#ifdef AK_COMPILER_CLANG
    AK_IGNORE_DIAGNOSTIC("-Wexit-time-destructors", static thread_local Parents map)
#else
    static thread_local Parents map;
#endif
    return map;
}

GC::Ref<WorkerAgentParent> WorkerAgentParent::create(URL::URL url, WorkerOptions const& options, bool extended_lifetime,
    GC::Ptr<MessagePort> outside_port, GC::Ref<EnvironmentSettingsObject> outside_settings,
    GC::Ref<DOM::EventTarget> worker_event_target, AgentType agent_type, Optional<ServiceWorkerRegistrationSnapshot> service_worker_registration, GC::Ptr<ServiceWorker::ServiceWorker> service_worker)
{
    auto agent = GC::Heap::the().allocate<WorkerAgentParent>(move(url), options, extended_lifetime, outside_port, outside_settings, worker_event_target, agent_type, move(service_worker_registration), service_worker);
    agent->start();
    return agent;
}

WorkerAgentParent::WorkerAgentParent(URL::URL url, WorkerOptions const& options, bool extended_lifetime, GC::Ptr<MessagePort> outside_port,
    GC::Ref<EnvironmentSettingsObject> outside_settings, GC::Ref<DOM::EventTarget> worker_event_target,
    AgentType agent_type, Optional<ServiceWorkerRegistrationSnapshot> service_worker_registration, GC::Ptr<ServiceWorker::ServiceWorker> service_worker)
    : m_worker_options(options)
    , m_extended_lifetime(extended_lifetime)
    , m_agent_type(agent_type)
    , m_url(move(url))
    , m_service_worker_registration(move(service_worker_registration))
    , m_owner_token(next_owner_token())
    , m_outside_port(outside_port)
    , m_outside_settings(outside_settings)
    , m_worker_event_target(worker_event_target)
    , m_service_worker(service_worker)
{
    VERIFY((m_agent_type == AgentType::ServiceWorker) == !!m_service_worker);
}

void WorkerAgentParent::start()
{
    m_outside_settings->add_owned_worker_agent(*this);

    m_message_port = MessagePort::create(*m_outside_settings);
    m_message_port->entangle_with(*m_outside_port);

    // NB: A dedicated worker always runs in the process of its owner, and the browser process picks that of a shared one.
    auto [data_holder, parked_end_token] = MUST(m_message_port->transfer_to_worker(*m_outside_settings,
        first_is_one_of(m_agent_type, AgentType::DedicatedWorker, AgentType::ServiceWorker) ? MessagePort::WorkerMayBeInOtherProcess::No : MessagePort::WorkerMayBeInOtherProcess::Yes));
    m_parked_end_token = parked_end_token;

    // FIXME: Specification says this supposed to happen in step 11 of onComplete handler defined in https://html.spec.whatwg.org/multipage/workers.html#run-a-worker
    //        but that would require introducing a new IPC message type to communicate this from the worker to its owner,
    //        so let's do it here for now.
    m_outside_port->enable();

    auto serialized_outside_settings = m_outside_settings->serialize();

    // A worker has no display connection of its own, so capture the spawning page's
    // rendering rate to let the worker pace its rendering updates to match.
    auto maximum_frames_per_second = [&]() -> double {
        auto& global = m_outside_settings->global_object();
        if (auto* window = window_from_global_object(global))
            return window->page().client().maximum_frames_per_second();
        if (auto* worker_global_scope = Bindings::worker_global_scope_from_global_object(global))
            return worker_global_scope->page()->client().maximum_frames_per_second();
        return 60.0;
    }();

    // 8. Let callerIsSecureContext be true if outside settings is a secure context; otherwise, false.
    // 9. Let outsideStorageKey be the result of running obtain a storage key for non-storage purposes
    //    given outsideSettings.
    // NB: The browser process obtains outsideStorageKey from outsideSettings, as it holds that environment too.
    WorkerAgentStartRequest request {
        .url = m_url,
        .agent_type = m_agent_type,
        .type = m_worker_options.type,
        .credentials = m_worker_options.credentials,
        .name = m_worker_options.name.to_utf8(),
        .extended_lifetime = m_extended_lifetime,
        .outside_port = move(data_holder),
        .outside_settings = serialized_outside_settings,
        .caller_is_secure_context = is_secure_context(*m_outside_settings),
        .maximum_frames_per_second = maximum_frames_per_second,
        .owner_token = m_owner_token,
        .service_worker_registration = m_service_worker_registration,
    };

    worker_agent_parents().set(m_owner_token, *this);
    auto& page_client = Bindings::principal_host_defined_page(m_outside_settings->realm()).client();

    // NB: A service worker runs on a thread of the process that registered it, like a dedicated worker.
    // FIXME: Service workers should be run by the user agent, independently of the client that registered them.
    if (first_is_one_of(m_agent_type, AgentType::DedicatedWorker, AgentType::ServiceWorker)) {
        m_dedicated_worker_thread_link = page_client.start_dedicated_worker(move(request));
        if (!m_dedicated_worker_thread_link) {
            dispatch_error_event();
            forget_agent();
        } else if (m_service_worker_registration.has_value() && m_service_worker_registration->initially_active) {
            set_navigation_service_worker_active(true);
        }
        return;
    }

    // NB: This blocking IPC call may launch another process.
    //    If spinning the event loop for this can cause other javascript to execute, we're in trouble.
    auto started_agent = page_client.start_worker_agent(move(request));
    m_agent_id = started_agent.agent_id;
    if (m_agent_id == 0) {
        dispatch_error_event();
        forget_agent();
        return;
    }

    // NB: This is before any script can use the port, so that it finds out right now whether its peer is in this process.
    if (!started_agent.is_hosted_in_this_process)
        give_up_on_parked_end();
}

void WorkerAgentParent::give_up_on_parked_end()
{
    MessagePort::give_up_on_parked_end(exchange(m_parked_end_token, 0));
}

void WorkerAgentParent::did_fail_loading_worker_script(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    auto agent_parent = parent->value;
    agent_parent->dispatch_error_event();
    agent_parent->forget_agent();
}

void WorkerAgentParent::did_report_worker_exception(WorkerAgentOwnerToken owner_token, Utf16String message, Utf16String filename, u32 lineno, u32 colno)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    parent->value->dispatch_worker_exception(move(message), move(filename), lineno, colno);
}

void WorkerAgentParent::did_report_content_security_policy_violation(WorkerAgentOwnerToken owner_token, u64 policy_index, String effective_directive, URL::URL resource)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    parent->value->report_content_security_policy_violation(policy_index, move(effective_directive), move(resource));
}

void WorkerAgentParent::did_close_worker(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    parent->value->forget_agent();
}

void WorkerAgentParent::did_worker_agent_die(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    auto agent_parent = parent->value;
    agent_parent->dispatch_error_event();
    agent_parent->forget_agent();
}

void WorkerAgentParent::did_finish_service_worker_lifecycle_step(WorkerAgentOwnerToken owner_token, u64 request_id, bool succeeded)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    auto on_complete = parent->value->m_pending_service_worker_lifecycle_steps.take(request_id);
    if (on_complete.has_value())
        on_complete.value()->function()(succeeded);
}

void WorkerAgentParent::run_service_worker_lifecycle_step(ServiceWorkerLifecycleStep step, GC::Ref<GC::Function<void(bool succeeded)>> on_complete)
{
    VERIFY(m_agent_type == AgentType::ServiceWorker);
    if (!m_dedicated_worker_thread_link) {
        on_complete->function()(false);
        return;
    }
    auto request_id = m_next_service_worker_lifecycle_step_id++;
    m_pending_service_worker_lifecycle_steps.set(request_id, on_complete);
    m_dedicated_worker_thread_link->run_service_worker_lifecycle_step(step, request_id);
}

void WorkerAgentParent::set_navigation_service_worker_active(bool active)
{
    auto& owners = navigation_worker_owners();
    {
        MutexLocker locker(owners.mutex);
        if (active)
            owners.loops.set(m_owner_token, Core::EventLoop::current_weak());
        else
            owners.loops.remove(m_owner_token);
    }
    Bindings::principal_host_defined_page(m_outside_settings->realm()).client().set_navigation_service_worker_active(m_owner_token, active);
}

void WorkerAgentParent::handle_navigation_fetch(WorkerAgentOwnerToken token, URL::URL scope, NonnullRefPtr<Fetch::Infrastructure::Request> request, String resulting_client_id, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal> abort_signal, DedicatedWorkerFetchReply reply)
{
    RefPtr<Core::WeakEventLoopReference> owner_loop;
    {
        auto& owners = navigation_worker_owners();
        MutexLocker locker(owners.mutex);
        if (auto entry = owners.loops.get(token); entry.has_value())
            owner_loop = *entry;
    }
    if (!owner_loop) {
        reply(false, nullptr);
        return;
    }
    auto loop = owner_loop->take();
    if (!loop) {
        reply(false, nullptr);
        return;
    }

    auto pending_reply = adopt_own(*new NavigationFetchReply { Core::EventLoop::current_weak(), move(reply) });
    loop->deferred_invoke([pending_reply = move(pending_reply), token, scope = move(scope), request = move(request), resulting_client_id = move(resulting_client_id), abort_signal = move(abort_signal)] mutable {
        auto entry = worker_agent_parents().find(token);
        auto const origin = request->current_url().origin();
        auto key = StorageAPI::obtain_a_storage_key(origin);
        auto registration = key.has_value() ? ServiceWorker::Registration::get(*key, scope) : Optional<ServiceWorker::Registration&> {};
        auto* worker = registration.has_value() ? registration->active_worker() : nullptr;
        if (entry == worker_agent_parents().end() || !worker || worker->agent != entry->value.ptr()
            || worker->state != ServiceWorker::ServiceWorkerState::Activated || !worker->script_url.origin().is_same_origin(origin)
            || !entry->value->m_dedicated_worker_thread_link) {
            return;
        }
        auto& parent = *entry->value;
        auto fetch_id = parent.m_next_dedicated_worker_fetch_id++;
        pending_reply->dispatched = true;
        parent.m_pending_dedicated_worker_fetches.set(fetch_id, [pending_reply = move(pending_reply)](bool, RefPtr<Fetch::Infrastructure::Response> response) {
            pending_reply->complete(move(response));
        });
        parent.dispatch_service_worker_fetch_event(move(request), {}, move(resulting_client_id), move(abort_signal), GC::create_function(GC::Heap::the(), GC::captures(parent, fetch_id), [](WorkerAgentParent& parent, u64& fetch_id, RefPtr<Fetch::Infrastructure::Response> response) {
            if (auto reply = parent.m_pending_dedicated_worker_fetches.take(fetch_id); reply.has_value())
                reply.value()(true, move(response));
        }));
    });
}

static GC::Ptr<ServiceWorker::ServiceWorkerContainer> service_worker_container_for_client(EnvironmentSettingsObject& settings)
{
    if (auto* window = window_from_global_object(settings.global_object()))
        return window->navigator()->service_worker();
    if (auto* worker = Bindings::worker_global_scope_from_global_object(settings.global_object()))
        return worker->navigator()->service_worker(settings);
    return nullptr;
}

Vector<ServiceWorker::ClientSnapshot> WorkerAgentParent::query_service_worker_clients(WorkerAgentOwnerToken owner_token, Optional<Utf16String> const& id, Bindings::ClientType type, bool include_uncontrolled, bool& insecure_client)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end() || parent->value->m_agent_type != AgentType::ServiceWorker)
        return {};
    auto& agent = *parent->value;
    auto storage_key = StorageAPI::obtain_a_storage_key(agent.m_url.origin());
    if (!storage_key.has_value())
        return {};

    struct Candidate {
        ServiceWorker::ClientSnapshot snapshot;
        double time_origin;
    };
    Vector<Candidate> candidates;
    // FIXME: The worker's owner can only see the environments on its own event loop.
    agent.m_outside_settings->responsible_event_loop().for_each_related_environment_settings_object([&](EnvironmentSettingsObject& settings) {
        if (settings.discarded() || !settings.execution_ready || settings.id.is_empty())
            return;
        if (StorageAPI::obtain_a_storage_key(settings) != storage_key)
            return;
        if (id.has_value() && id->utf16_view() != settings.id.to_string().bytes_as_string_view())
            return;
        auto snapshot = ServiceWorker::ClientSnapshot::from_environment(settings);
        if (!snapshot.has_value())
            return;
        if (!is_secure_context(settings)) {
            if (id.has_value())
                insecure_client = true;
            return;
        }
        if (type != Bindings::ClientType::All && type != snapshot->type)
            return;
        if (!include_uncontrolled && settings.active_service_worker() != agent.m_service_worker->service_worker_record())
            return;
        auto* window = window_from_global_object(settings.global_object());
        if (window && !window->associated_document().is_fully_active())
            return;

        candidates.append({ snapshot.release_value(), settings.time_origin() });
    });
    quick_sort(candidates, [](auto const& a, auto const& b) {
        if (a.snapshot.type == Bindings::ClientType::Window && b.snapshot.type != Bindings::ClientType::Window)
            return true;
        if (a.snapshot.type != Bindings::ClientType::Window && b.snapshot.type == Bindings::ClientType::Window)
            return false;
        return a.time_origin < b.time_origin;
    });
    Vector<ServiceWorker::ClientSnapshot> clients;
    for (auto& candidate : candidates)
        clients.append(move(candidate.snapshot));
    return clients;
}

RefPtr<ServiceWorker::NavigationPreloadSettings> WorkerAgentParent::navigation_preload_settings(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end() || !parent->value->m_service_worker_registration.has_value())
        return {};
    auto& agent = *parent->value;
    auto key = StorageAPI::obtain_a_storage_key(agent.m_url.origin());
    if (!key.has_value())
        return {};
    auto registration = ServiceWorker::Registration::get(*key, agent.m_service_worker_registration->scope_url);
    if (!registration.has_value())
        return {};
    return &registration->navigation_preload_settings();
}

void WorkerAgentParent::claim_service_worker_clients(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end() || !parent->value->m_service_worker_registration.has_value())
        return;
    auto& agent = *parent->value;
    auto key = StorageAPI::obtain_a_storage_key(agent.m_url.origin());
    if (!key.has_value())
        return;
    auto registration = ServiceWorker::Registration::get(*key, agent.m_service_worker_registration->scope_url);
    auto* worker = agent.m_service_worker->service_worker_record();
    if (!registration.has_value() || !worker || registration->active_worker() != worker)
        return;

    agent.m_outside_settings->responsible_event_loop().for_each_related_environment_settings_object([&](auto& client) {
        if (client.discarded() || !client.execution_ready || StorageAPI::obtain_a_storage_key(client) != key || !is_secure_context(client))
            return;
        auto& global = client.global_object();
        if (auto* window = window_from_global_object(global)) {
            auto const& document = window->associated_document();
            if (!document.is_fully_active() || !document.may_be_controlled_by_service_worker())
                return;
        }
        if (Bindings::service_worker_global_scope_from_global_object(global))
            return;
        auto match = ServiceWorker::Registration::match(*key, client.creation_url);
        if (match.ptr() == registration.ptr())
            ServiceWorker::ServiceWorkerContainer::change_controller(client, registration.value(), *worker);
    });
}

void WorkerAgentParent::request_service_worker_skip_waiting(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end() || parent->value->m_agent_type != AgentType::ServiceWorker)
        return;
    auto& agent = *parent->value;
    auto* worker = agent.m_service_worker->service_worker_record();
    if (!worker)
        return;
    worker->skip_waiting = true;
    if (auto registration = worker->registration.strong_ref(); registration && registration->waiting_worker() == worker)
        ServiceWorker::try_activate(agent.m_outside_settings->responsible_event_loop(), *registration);
}

void WorkerAgentParent::store_service_worker_script_resource(WorkerAgentOwnerToken owner_token, ServiceWorkerScriptResource resource)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end() || parent->value->m_agent_type != AgentType::ServiceWorker)
        return;
    auto* worker = parent->value->m_service_worker->service_worker_record();
    if (worker && worker->registration_snapshot.has_value())
        worker->registration_snapshot->script_resources.append(move(resource));
}

Vector<NonnullRefPtr<ServiceWorker::Registration>> WorkerAgentParent::live_service_worker_registrations_for_origin(URL::Origin const& origin)
{
    Vector<NonnullRefPtr<ServiceWorker::Registration>> registrations;
    for (auto const& entry : worker_agent_parents()) {
        auto const& agent = *entry.value;
        if (agent.m_agent_type != AgentType::ServiceWorker || !agent.m_url.origin().is_same_origin(origin))
            continue;
        auto* worker = agent.m_service_worker->service_worker_record();
        if (auto registration = worker ? worker->registration.strong_ref() : nullptr)
            registrations.append(registration.release_nonnull());
    }
    return registrations;
}

bool WorkerAgentParent::keeps_service_worker_alive_after_owner_discard() const
{
    if (m_agent_type != AgentType::ServiceWorker)
        return false;
    auto* worker = m_service_worker->service_worker_record();
    auto registration = worker ? worker->registration.strong_ref() : nullptr;
    return registration && (worker->pending_message_events > 0 || registration->waiting_worker() == worker || (registration->active_worker() == worker && (worker->has_pending_events() || registration->has_clients(m_outside_settings->responsible_event_loop()))));
}

void WorkerAgentParent::service_worker_message_queued()
{
    auto* worker = m_service_worker->service_worker_record();
    VERIFY(worker);
    if (++worker->pending_message_events == 1)
        m_registration_with_pending_messages = worker->registration.strong_ref();
}

void WorkerAgentParent::service_worker_message_finished(WorkerAgentOwnerToken owner_token)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    auto& agent = *parent->value;
    auto* worker = agent.m_service_worker->service_worker_record();
    if (!worker || --worker->pending_message_events > 0)
        return;
    if (auto registration = move(agent.m_registration_with_pending_messages))
        ServiceWorker::client_stopped_using_registration(agent.m_outside_settings->responsible_event_loop(), *registration);
}

bool WorkerAgentParent::owner_discarded() const
{
    return m_outside_settings->discarded();
}

void WorkerAgentParent::post_message_to_service_worker_client(WorkerAgentOwnerToken owner_token, EnvironmentId const& id, SerializedTransferRecord message)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end() || parent->value->m_agent_type != AgentType::ServiceWorker)
        return;
    auto& agent = *parent->value;
    auto origin = agent.m_url.origin();
    auto* worker = agent.m_service_worker->service_worker_record();
    auto settings = GC::make_root(agent.m_outside_settings->responsible_event_loop().environment_settings_object_with_id(id));
    if (!worker || !settings || settings->discarded() || !settings->execution_ready || !settings->origin().is_same_origin(origin))
        return;
    if (auto container = service_worker_container_for_client(*settings))
        container->enqueue_message(*worker, origin, move(message));
}

void WorkerAgentParent::fail_pending_service_worker_lifecycle_steps()
{
    auto pending_steps = move(m_pending_service_worker_lifecycle_steps);
    for (auto& entry : pending_steps)
        entry.value->function()(false);
}

void WorkerAgentParent::did_finish_service_worker_fetch_event(WorkerAgentOwnerToken owner_token, u64 request_id, RefPtr<Fetch::Infrastructure::Response> response)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    auto on_response = parent->value->m_pending_service_worker_fetch_events.take(request_id);
    if (on_response.has_value())
        on_response->on_response->function()(move(response));
}

// https://w3c.github.io/ServiceWorker/#handle-fetch
// NB: The steps of handle fetch that pick the service worker for a dedicated worker's script, which then controls the
//     worker, run here, in the agent of the worker's owner.
void WorkerAgentParent::handle_fetch_of_dedicated_worker(WorkerAgentOwnerToken owner_token, NonnullRefPtr<Fetch::Infrastructure::Request> request, String client_id, bool is_worker_script_fetch, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal> abort_signal, DedicatedWorkerFetchReply reply)
{
    auto entry = worker_agent_parents().find(owner_token);
    if (entry == worker_agent_parents().end()) {
        reply(false, nullptr);
        return;
    }
    auto& parent = *entry->value;

    if (is_worker_script_fetch) {
        // NB: A worker's script is same origin with its owner, whose registrations are the ones to match.
        if (!request->current_url().origin().is_same_origin(parent.m_outside_settings->origin())) {
            reply(parent.m_dedicated_worker_service_worker, nullptr);
            return;
        }

        // NB: The client of a worker's script fetch is the worker's outside settings.
        client_id = parent.m_outside_settings->id.to_string();
        parent.m_dedicated_worker_service_worker = nullptr;

        // 6. If reservedClient is not a secure context, return null.
        // NB: A dedicated worker is a secure context when its owner is.
        if (is_secure_context(*parent.m_outside_settings)) {
            // 8. Let storage key be the result of running obtain a storage key given request's URL's origin.
            auto storage_key = StorageAPI::obtain_a_storage_key(request->current_url().origin());

            // 9. Set registration to the result of running Match Service Worker Registration given storage key and
            //    request's URL.
            auto registration = storage_key.has_value() ? ServiceWorker::Registration::match(*storage_key, request->current_url()) : Optional<ServiceWorker::Registration&> {};

            // 10. If registration is null or registration's active worker is null, return null.
            // 11. If request's destination is not "report", set reservedClient's active service worker to registration's
            //     active worker.
            if (registration.has_value())
                parent.m_dedicated_worker_service_worker = registration->active_worker();
        }
    }

    RefPtr service_worker = parent.m_dedicated_worker_service_worker;
    if (!service_worker || !service_worker->agent || service_worker->state != ServiceWorker::ServiceWorkerState::Activated) {
        reply(service_worker, nullptr);
        return;
    }

    auto fetch_id = parent.m_next_dedicated_worker_fetch_id++;
    parent.m_pending_dedicated_worker_fetches.set(fetch_id, move(reply));
    service_worker->agent->dispatch_service_worker_fetch_event(move(request), move(client_id), {}, move(abort_signal), GC::create_function(GC::Heap::the(), GC::captures(parent, fetch_id), [](WorkerAgentParent& parent, u64& fetch_id, RefPtr<Fetch::Infrastructure::Response> response) {
        if (auto reply = parent.m_pending_dedicated_worker_fetches.take(fetch_id); reply.has_value())
            reply.value()(true, move(response));
    }));
}

void WorkerAgentParent::dispatch_service_worker_fetch_event(NonnullRefPtr<Fetch::Infrastructure::Request> request, String client_id, String resulting_client_id, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal> abort_signal, GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>> on_response)
{
    VERIFY(m_agent_type == AgentType::ServiceWorker);
    auto is_navigation = request->is_navigation_request();
    if (!m_dedicated_worker_thread_link) {
        on_response->function()(is_navigation ? RefPtr<Fetch::Infrastructure::Response> { Fetch::Infrastructure::Response::network_error("The service worker is not running"_string) } : nullptr);
        return;
    }
    auto request_id = m_next_service_worker_fetch_event_id++;
    m_pending_service_worker_fetch_events.set(request_id, { on_response, is_navigation });
    m_dedicated_worker_thread_link->dispatch_service_worker_fetch_event(move(request), move(client_id), move(resulting_client_id), move(abort_signal), request_id);
}

void WorkerAgentParent::fall_back_pending_service_worker_fetch_events()
{
    auto pending_events = move(m_pending_service_worker_fetch_events);
    for (auto& entry : pending_events)
        entry.value.on_response->function()(entry.value.is_navigation ? RefPtr<Fetch::Infrastructure::Response> { Fetch::Infrastructure::Response::network_error("The service worker stopped during navigation"_string) } : nullptr);
}

void WorkerAgentParent::terminate()
{
    if (auto dedicated_worker_thread_link = m_dedicated_worker_thread_link) {
        forget_agent();
        dedicated_worker_thread_link->terminate();
        return;
    }

    if (m_agent_id == 0)
        return;

    auto agent_id = m_agent_id;
    forget_agent();
    Bindings::principal_host_defined_page(m_outside_settings->realm()).client().close_worker_agent(agent_id, m_owner_token);
}

void WorkerAgentParent::terminate_for_site_data_clear()
{
    auto pending_events = move(m_pending_service_worker_fetch_events);
    for (auto& entry : pending_events)
        entry.value.on_response->function()(Fetch::Infrastructure::Response::network_error("Service worker was unregistered by Clear-Site-Data"_string));
    terminate();
}

void WorkerAgentParent::forget_agent()
{
    if (m_agent_type == AgentType::ServiceWorker)
        set_navigation_service_worker_active(false);
    m_agent_id = 0;
    m_dedicated_worker_thread_link = nullptr;
    give_up_on_parked_end();
    worker_agent_parents().remove(m_owner_token);
    m_outside_settings->remove_owned_worker_agent(*this);
    fail_pending_service_worker_lifecycle_steps();
    fall_back_pending_service_worker_fetch_events();
    m_pending_dedicated_worker_fetches.clear();
    if (m_agent_type == AgentType::ServiceWorker) {
        if (auto* worker = m_service_worker->service_worker_record())
            worker->pending_message_events = 0;
        if (auto registration = move(m_registration_with_pending_messages))
            ServiceWorker::client_stopped_using_registration(m_outside_settings->responsible_event_loop(), *registration);
    }
}

void WorkerAgentParent::dispatch_error_event()
{
    // See: https://html.spec.whatwg.org/multipage/workers.html#worker-processing-model, onComplete handler for fetching script.
    // 1. Queue a global task on the DOM manipulation task source given worker's relevant global object to fire an event named error at worker.
    auto outside_settings = GC::Ref { *m_outside_settings };
    auto event_target = GC::Ref { *m_worker_event_target };
    queue_global_task(Task::Source::DOMManipulation, *outside_settings,
        GC::create_function(GC::Heap::the(), GC::captures(event_target, outside_settings), [](auto& event_target, auto& outside_settings) {
            event_target->dispatch_event(DOM::Event::create(
                EventNames::error,
                HighResolutionTime::current_high_resolution_time(*outside_settings)));
        }));
}

void WorkerAgentParent::dispatch_worker_exception(Utf16String message, Utf16String filename, u32 lineno, u32 colno)
{
    // https://html.spec.whatwg.org/multipage/webappapis.html#report-an-exception
    // 7.2: If global implements DedicatedWorkerGlobalScope, queue a global task on the DOM manipulation task source with the global's associated Worker's relevant global object to run these steps:
    queue_global_task(Task::Source::DOMManipulation, *m_outside_settings, GC::create_function(GC::Heap::the(), GC::captures(*this, move(message), move(filename), lineno, colno), [](WorkerAgentParent& self, Utf16String& message, Utf16String& filename, u32 lineno, u32 colno) {
        // 2. Set notHandled to the result of firing an event named error at workerObject, using ErrorEvent, with the
        //    cancelable attribute initialized to true, and additional attributes initialized according to errorInfo.
        // 3. If notHandled is true, then report exception for workerObject's relevant global object with omitError set to true.
        web_html_fire_worker_error_event(self.m_outside_settings.ptr(), self.m_worker_event_target.ptr(), message.raw_identity(), filename.raw_identity(), lineno, colno);
    }));
}

// NB: The worker fetches its script with outside settings as the request's client, from a snapshot of it on the
//     worker's thread. The violations of its policies are reported here, where outside settings' global object is.
void WorkerAgentParent::report_content_security_policy_violation(u64 policy_index, String effective_directive, URL::URL resource)
{
    // NB: A worker's script requests can violate only worker-src, and a module worker's json and text imports
    //     connect-src.
    auto directive = Utf16FlyString::from_utf8(effective_directive);
    if (directive != ContentSecurityPolicy::Directives::Names::WorkerSrc && directive != ContentSecurityPolicy::Directives::Names::ConnectSrc)
        return;
    ContentSecurityPolicy::report_a_violation_found_in_another_process(*m_outside_settings, policy_index, directive, move(resource));
}

WorkerAgentOwnerToken WorkerAgentParent::next_owner_token()
{
    // NB: The client of the owner tells workers apart by their tokens, so these stay unique across the agents of a process.
    static Atomic<WorkerAgentOwnerToken, AK::MemoryOrder::memory_order_relaxed> s_next_owner_token = 0;
    return s_next_owner_token.fetch_add(1) + 1;
}

void WorkerAgentParent::finalize()
{
    Base::finalize();

    worker_agent_parents().remove(m_owner_token);

    if (!heap().is_collecting_everything())
        VERIFY(m_agent_id == 0 && !m_dedicated_worker_thread_link);
}

void WorkerAgentParent::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_message_port);
    visitor.visit(m_outside_port);
    visitor.visit(m_outside_settings);
    visitor.visit(m_worker_event_target);
    visitor.visit(m_service_worker);
    for (auto& entry : m_pending_service_worker_lifecycle_steps)
        visitor.visit(entry.value);
    for (auto& entry : m_pending_service_worker_fetch_events)
        visitor.visit(entry.value.on_response);
}

void WorkerAgentParent::rtc_transform_init(u64 transform_id, SerializedTransferRecord options_record)
{
    if (!m_dedicated_worker_thread_link)
        return;
    options_record.serialized.same_agent_side_table = nullptr;
    m_dedicated_worker_thread_link->rtc_transform_init(transform_id, move(options_record));
}

void WorkerAgentParent::rtc_transform_teardown(u64 transform_id)
{
    m_transform_frame_callbacks.remove(transform_id);
    if (!m_dedicated_worker_thread_link)
        return;
    m_dedicated_worker_thread_link->rtc_transform_teardown(transform_id);
}

void WorkerAgentParent::rtc_transform_encoded_frame(u64 transform_id, WebRTC::EncodedFrame frame)
{
    if (!m_dedicated_worker_thread_link)
        return;
    m_dedicated_worker_thread_link->rtc_transform_encoded_frame(transform_id, move(frame));
}

void WorkerAgentParent::register_transform_frame_callback(u64 transform_id, TransformFrameWrittenCallback callback)
{
    m_transform_frame_callbacks.set(transform_id, move(callback));
}

void WorkerAgentParent::did_write_rtc_transform_encoded_frame(WorkerAgentOwnerToken owner_token, u64 transform_id, WebRTC::EncodedFrame frame)
{
    auto parent = worker_agent_parents().find(owner_token);
    if (parent == worker_agent_parents().end())
        return;
    if (auto it = parent->value->m_transform_frame_callbacks.find(transform_id); it != parent->value->m_transform_frame_callbacks.end())
        it->value(move(frame));
}

}
