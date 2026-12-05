/*
 * Copyright (c) 2024-2025, Shannon Booth <shannon@serenityos.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibFetch/Fetch/Fetching/Checks.h>
#include <LibFetch/Fetch/Fetching/EngineFetching.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/MIME.h>
#include <LibGC/Heap.h>
#include <LibJS/Runtime/Array.h>
#include <LibJS/Runtime/Error.h>
#include <LibWeb/Bindings/WrapperWorld.h>
#include <LibWeb/ContentSecurityPolicy/BlockingAlgorithms.h>
#include <LibWeb/CookieStore/CookieStore.h>
#include <LibWeb/DOM/AbortSignal.h>
#include <LibWeb/DOM/EventTarget.h>
#include <LibWeb/Fetch/BodyInit.h>
#include <LibWeb/Fetch/Fetching/ClientContextSnapshots.h>
#include <LibWeb/Fetch/Fetching/Fetching.h>
#include <LibWeb/Fetch/Headers.h>
#include <LibWeb/Fetch/Infrastructure/FetchAlgorithms.h>
#include <LibWeb/Fetch/Infrastructure/FetchController.h>
#include <LibWeb/Fetch/Infrastructure/HTTP/Bodies.h>
#include <LibWeb/Fetch/Infrastructure/HTTP/ResponseView.h>
#include <LibWeb/Fetch/Request.h>
#include <LibWeb/Fetch/Response.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/EventNames.h>
#include <LibWeb/HTML/MessagePort.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HTML/StructuredSerialize.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/Page/Page.h>
#include <LibWeb/ServiceWorker/Clients.h>
#include <LibWeb/ServiceWorker/EventNames.h>
#include <LibWeb/ServiceWorker/ExtendableEvent.h>
#include <LibWeb/ServiceWorker/ExtendableMessageEvent.h>
#include <LibWeb/ServiceWorker/FetchEvent.h>
#include <LibWeb/ServiceWorker/FetchEventAbortSignal.h>
#include <LibWeb/ServiceWorker/Job.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/ServiceWorker/ServiceWorkerGlobalScope.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRegistration.h>
#include <LibWeb/StorageAPI/StorageKey.h>
#include <LibWeb/Streams/ReadableStream.h>
#include <LibWeb/WebIDL/CallbackType.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::ServiceWorker {

GC_DEFINE_ALLOCATOR(ServiceWorkerGlobalScope);

ServiceWorkerGlobalScope::~ServiceWorkerGlobalScope() = default;

ServiceWorkerGlobalScope::ServiceWorkerGlobalScope(GC::Ref<Web::Page> page)
    : HTML::WorkerGlobalScope(page)
{
}

void ServiceWorkerGlobalScope::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);

    visitor.visit(m_cookie_store);
    visitor.visit(m_clients);
    for (auto& query : m_pending_client_queries)
        visitor.visit(query.value.promise);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-oninstall
void ServiceWorkerGlobalScope::set_oninstall(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(EventNames::install, value);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-oninstall
GC::Ptr<WebIDL::CallbackType> ServiceWorkerGlobalScope::oninstall()
{
    return event_handler_attribute(EventNames::install);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onactivate
void ServiceWorkerGlobalScope::set_onactivate(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(EventNames::activate, value);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onactivate
GC::Ptr<WebIDL::CallbackType> ServiceWorkerGlobalScope::onactivate()
{
    return event_handler_attribute(EventNames::activate);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onfetch
void ServiceWorkerGlobalScope::set_onfetch(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(EventNames::fetch, value);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onfetch
GC::Ptr<WebIDL::CallbackType> ServiceWorkerGlobalScope::onfetch()
{
    return event_handler_attribute(EventNames::fetch);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onmessage
void ServiceWorkerGlobalScope::set_onmessage(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(EventNames::message, value);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onmessage
GC::Ptr<WebIDL::CallbackType> ServiceWorkerGlobalScope::onmessage()
{
    return event_handler_attribute(EventNames::message);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onmessageerror
void ServiceWorkerGlobalScope::set_onmessageerror(GC::Ptr<WebIDL::CallbackType> value)
{
    set_event_handler_attribute(EventNames::messageerror, value);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-onmessageerror
GC::Ptr<WebIDL::CallbackType> ServiceWorkerGlobalScope::onmessageerror()
{
    return event_handler_attribute(EventNames::messageerror);
}

// https://cookiestore.spec.whatwg.org/#ServiceWorkerGlobalScope
GC::Ref<CookieStore::CookieStore> ServiceWorkerGlobalScope::cookie_store()
{
    // The cookieStore getter steps are to return this’s associated CookieStore.
    if (!m_cookie_store)
        m_cookie_store = CookieStore::CookieStore::create(realm());
    return *m_cookie_store;
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-skipwaiting
GC::Ref<WebIDL::Promise> ServiceWorkerGlobalScope::skip_waiting()
{
    // 1. Let promise be a new promise.
    // 2. Run the following substeps in parallel:
    //     1. Set service worker's skip waiting flag.
    //     2. Invoke Try Activate with service worker's containing service worker registration.
    //     3. Resolve promise with undefined.
    // 3. Return promise.
    auto promise = WebIDL::create_promise(realm());
    auto request_id = m_next_client_query_id++;
    m_pending_client_queries.set(request_id, PendingClientQuery { promise, ClientRequest::Void });
    if (m_thread_link)
        m_thread_link->request_service_worker_skip_waiting(request_id);
    else
        did_query_clients(request_id, {}, false);
    return promise;
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-clients
GC::Ref<Clients> ServiceWorkerGlobalScope::clients()
{
    // The clients getter steps are to return the Clients object that is associated with this.
    if (!m_clients)
        m_clients = Clients::create(*this);
    return *m_clients;
}

bool ServiceWorkerGlobalScope::is_active_worker() const
{
    return m_registration && m_service_worker && m_registration->active_worker() == m_service_worker.ptr();
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-registration
GC::Ref<ServiceWorkerRegistration> ServiceWorkerGlobalScope::registration()
{
    // The registration getter steps are to return the result of getting the service worker registration object
    // representing this's service worker's containing service worker registration in this's relevant settings object.
    VERIFY(m_registration);
    return HTML::relevant_settings_object(*this).get_service_worker_registration_object(*m_registration);
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworkerglobalscope-serviceworker
GC::Ref<ServiceWorker> ServiceWorkerGlobalScope::service_worker()
{
    // The serviceWorker getter steps are to return the result of getting the service worker object that represents
    // this's service worker in this's relevant settings object.
    VERIFY(m_service_worker);
    return HTML::relevant_settings_object(*this).get_service_worker_object(m_service_worker.ptr());
}

void ServiceWorkerGlobalScope::set_up_service_worker(HTML::ServiceWorkerRegistrationSnapshot const& registration, RefPtr<HTML::DedicatedWorkerThreadLink> thread_link)
{
    m_thread_link = move(thread_link);
    m_script_resources = registration.script_resources;
    m_restarting = registration.initially_active;
    m_force_bypass_cache = registration.force_bypass_cache;
    auto storage_key = StorageAPI::obtain_a_storage_key(HTML::relevant_settings_object(*this));
    VERIFY(storage_key.has_value());
    m_registration = Registration::set(storage_key.release_value(), registration.scope_url, registration.update_via_cache);
    if (m_thread_link && m_thread_link->navigation_preload_settings())
        m_registration->share_navigation_preload_settings(*m_thread_link->navigation_preload_settings());

    m_service_worker = adopt_ref(*new ServiceWorkerRecord);
    m_service_worker->script_url = url();
    m_service_worker->worker_type = type();
    if (registration.initially_active) {
        m_service_worker->state = ServiceWorkerState::Activated;
        m_registration->set_active_worker(m_service_worker);
    }
}

// https://w3c.github.io/ServiceWorker/#importscripts
void ServiceWorkerGlobalScope::fetch_script(NonnullRefPtr<Fetch::Infrastructure::Request> request, HTML::ProcessCustomFetchResponse on_response, bool allow_install_time_fetch)
{
    auto& realm = this->realm();
    for (auto const& resource : m_script_resources) {
        if (resource.request_url != request->url())
            continue;
        auto response = Fetch::Infrastructure::Response::create();
        response->set_url_list(resource.response_urls);
        response->set_header_list(HTTP::HeaderList::create(resource.headers));
        response->set_request_includes_credentials(!resource.opaque);
        if (allow_install_time_fetch) {
            request->set_client(HTML::relevant_settings_object(*this).address());
            Fetch::Fetching::populate_request_from_client(*request, Fetch::Fetching::resolve_fetch_client(*request));
            auto is_allowed = [&] {
                auto report_violation = ContentSecurityPolicy::violation_reporter_for_request(realm, request);
                if (!response->url().has_value() || !Fetch::Fetching::upgrade_and_check_request_security(*request, report_violation))
                    return false;

                // An HSTS upgrade is stored as the first response URL, not a redirect.
                if (request->current_url().scheme() == "http"sv) {
                    auto upgraded_url = request->current_url();
                    upgraded_url.set_scheme("https"sv);
                    if (upgraded_url == resource.response_urls.first())
                        request->current_url() = move(upgraded_url);
                }

                // Replay the stored redirect chain under the worker's policy without fetching it again.
                for (size_t i = 1; i < resource.response_urls.size(); ++i) {
                    request->url_list().append(resource.response_urls[i]);
                    request->set_redirect_count(i);
                    if (!Fetch::Fetching::upgrade_and_check_request_security(*request, report_violation))
                        return false;
                }
                if (request->current_url() != *response->url())
                    return false;

                auto const& embedder_policy = request->policy_container().get<NonnullRefPtr<HTML::PolicyContainer const>>()->embedder_policy;
                if (resource.opaque && Fetch::Fetching::cross_origin_resource_policy_check(request->origin().get<URL::Origin>(), embedder_policy, *response) == Fetch::Infrastructure::RequestOrResponseBlocking::Blocked)
                    return false;

                return Fetch::Fetching::check_response_security(*request, *response, report_violation);
            };
            if (!is_allowed()) {
                on_response->function()(Fetch::Infrastructure::ResponseView::network_error("Stored service worker import was blocked"_string), Empty {});
                return;
            }
        }
        if (resource.opaque)
            response = Fetch::Infrastructure::OpaqueFilteredResponse::create(move(response));
        on_response->function()(Fetch::Infrastructure::ResponseView::create(response, nullptr),
            Core::ImmutableBytes::adopt(resource.body));
        return;
    }
    if (m_restarting || !allow_install_time_fetch || type() == WorkerType::Module
        || (m_service_worker->state != ServiceWorkerState::Parsed && m_service_worker->state != ServiceWorkerState::Installing)) {
        on_response->function()(Fetch::Infrastructure::ResponseView::network_error("Installed service worker script resource is missing"_string), Empty {});
        return;
    }

    request->set_service_workers_mode(Fetch::Infrastructure::Request::ServiceWorkersMode::None);
    request->set_bypass_http_memory_cache();
    if (m_registration->update_via_cache() == Bindings::ServiceWorkerUpdateViaCache::None || m_force_bypass_cache || m_registration->is_stale())
        request->set_cache_mode(HTTP::CacheMode::NoCache);
    // Only classic importScripts() can fetch a missing resource, and its HTML event loop is paused.
    Fetch::Infrastructure::FetchAlgorithms::Input algorithms { Fetch::Engine::BodyIntent::SyncAccumulate };
    algorithms.process_response_consume_body = GC::create_function(heap(), GC::captures(*this, request->url(), on_response), [](auto& scope, auto& request_url, auto& on_response, GC::Ref<Fetch::Infrastructure::ResponseView> response, Fetch::Infrastructure::FetchAlgorithms::BodyBytes body) {
        auto unfiltered = response->unsafe_response();
        auto mime_type = Fetch::Infrastructure::extract_mime_type(unfiltered->header_list());
        auto* bytes = body.template get_pointer<Core::ImmutableBytes>();
        if (!bytes || !Fetch::Infrastructure::is_ok_status(unfiltered->status()) || !mime_type.has_value() || !mime_type->is_javascript()) {
            on_response->function()(Fetch::Infrastructure::ResponseView::network_error("Invalid service worker import response"_string), Empty {});
            return;
        }
        HTML::ServiceWorkerScriptResource resource {
            .request_url = request_url,
            .response_urls = unfiltered->url_list(),
            .headers = unfiltered->header_list()->headers(),
            .body = MUST(ByteBuffer::copy(bytes->bytes())),
            .opaque = response->is_cors_cross_origin(),
        };
        scope.m_script_resources.append(resource);
        if (scope.m_thread_link)
            scope.m_thread_link->store_service_worker_script_resource(move(resource));
        on_response->function()(response, move(body));
    });
    Fetch::Fetching::fetch(realm, request, Fetch::Infrastructure::FetchAlgorithms::create(move(algorithms)));
}

// https://w3c.github.io/ServiceWorker/#installation-algorithm
void ServiceWorkerGlobalScope::did_finish_install(bool succeeded)
{
    if (!m_registration)
        return;
    auto& event_loop = HTML::relevant_settings_object(*this).responsible_event_loop();

    // 14. If installFailed is true, then:
    if (!succeeded) {
        // 1. Run the Update Worker State algorithm passing registration's installing worker and "redundant".
        update_worker_state(event_loop, *m_service_worker, ServiceWorkerState::Redundant);

        // 2. Run the Update Registration State algorithm passing registration, "installing" and null.
        update_registration_state(event_loop, *m_registration, RegistrationWorkerSlot::Installing, nullptr);
        return;
    }

    // 17. Run the Update Registration State algorithm passing registration, "waiting" and registration's installing worker.
    update_registration_state(event_loop, *m_registration, RegistrationWorkerSlot::Waiting, m_service_worker);

    // 18. Run the Update Registration State algorithm passing registration, "installing" and null.
    update_registration_state(event_loop, *m_registration, RegistrationWorkerSlot::Installing, nullptr);

    // 19. Run the Update Worker State algorithm passing registration's waiting worker and "installed".
    update_worker_state(event_loop, *m_service_worker, ServiceWorkerState::Installed);
}

void ServiceWorkerGlobalScope::run_lifecycle_step(HTML::ServiceWorkerLifecycleStep step, GC::Ref<GC::Function<void(bool succeeded)>> on_complete)
{
    // NB: Steps only run once the worker's script has been evaluated, which is all RunScript waits for.
    if (step == HTML::ServiceWorkerLifecycleStep::RunScript) {
        on_complete->function()(true);
        return;
    }

    auto const& event_name = step == HTML::ServiceWorkerLifecycleStep::Install ? EventNames::install : EventNames::activate;

    // NB: Mirror the state changes that the registration makes before it dispatches the event, and after it.
    if (m_registration) {
        auto& event_loop = HTML::relevant_settings_object(*this).responsible_event_loop();
        if (step == HTML::ServiceWorkerLifecycleStep::Install) {
            // https://w3c.github.io/ServiceWorker/#installation-algorithm (steps 1-3 and 8-9)
            update_registration_state(event_loop, *m_registration, RegistrationWorkerSlot::Installing, m_service_worker);
            update_worker_state(event_loop, *m_service_worker, ServiceWorkerState::Installing);
            fire_update_found(event_loop, *m_registration);
            on_complete = GC::create_function(GC::Heap::the(), GC::captures(*this, on_complete), [](ServiceWorkerGlobalScope& self, GC::Ref<GC::Function<void(bool)>>& on_complete, bool succeeded) {
                self.did_finish_install(succeeded);
                on_complete->function()(succeeded);
            });
        } else {
            // https://w3c.github.io/ServiceWorker/#activation-algorithm (steps 3-5 and 12)
            update_registration_state(event_loop, *m_registration, RegistrationWorkerSlot::Active, m_service_worker);
            update_registration_state(event_loop, *m_registration, RegistrationWorkerSlot::Waiting, nullptr);
            update_worker_state(event_loop, *m_service_worker, ServiceWorkerState::Activating);
            on_complete = GC::create_function(GC::Heap::the(), GC::captures(*this, on_complete), [](ServiceWorkerGlobalScope& self, GC::Ref<GC::Function<void(bool)>>& on_complete, bool succeeded) {
                update_worker_state(HTML::relevant_settings_object(self).responsible_event_loop(), *self.m_service_worker, ServiceWorkerState::Activated);
                on_complete->function()(succeeded);
            });
        }
    }

    // https://w3c.github.io/ServiceWorker/#installation-algorithm (step 11.3)
    // https://w3c.github.io/ServiceWorker/#activation-algorithm (step 10.2)
    // Queue a task task on installingWorker's / activeWorker's event loop using the DOM manipulation task source to
    // run the following steps:
    HTML::queue_global_task(HTML::Task::Source::DOMManipulation, realm().global_object(), GC::create_function(GC::Heap::the(), GC::captures(*this, event_name, on_complete), [](ServiceWorkerGlobalScope& self, Utf16FlyString& event_name, GC::Ref<GC::Function<void(bool)>>& on_complete) {
        auto& realm = self.realm();

        // 1. Let e be the result of creating an event with InstallEvent / ExtendableEvent.
        // 2. Initialize e's type attribute to install / activate.
        // FIXME: Create an InstallEvent for install, once it is implemented.
        auto event = ExtendableEvent::create(event_name, {}, HighResolutionTime::current_high_resolution_time(realm.global_object()));
        event->set_is_trusted(true);

        // 3. Dispatch e at installingWorker's / activeWorker's global object.
        self.dispatch_event(event);

        // 4. WaitForAsynchronousExtensions: Run the following substeps in parallel:
        //    1. Wait until e is not active.
        //    2. If e's timed out flag is set, set installFailed to true.
        //    3. Let p be the result of getting a promise to wait for all of e's extend lifetime promises.
        //    4. Upon rejection of p, set installFailed to true.
        // FIXME: Time out events that are extended for too long.
        event->wait_for_extend_lifetime_promises(realm, on_complete);
    }));
}

struct NavigationPreloadAbortAlgorithm final : GC::Cell {
    GC_CELL(NavigationPreloadAbortAlgorithm, GC::Cell);
    GC_DECLARE_ALLOCATOR(NavigationPreloadAbortAlgorithm);

    Optional<DOM::AbortSignal::AbortAlgorithmID> id;
    GC::Ptr<Streams::ReadableStream> body_stream;

    virtual void visit_edges(Visitor& visitor) override
    {
        Base::visit_edges(visitor);
        visitor.visit(body_stream);
    }
};

GC_DEFINE_ALLOCATOR(NavigationPreloadAbortAlgorithm);

// https://w3c.github.io/ServiceWorker/#handle-fetch
static GC::Ref<WebIDL::Promise> start_navigation_preload(ServiceWorkerGlobalScope& scope, Fetch::Infrastructure::Request const& request, DOM::AbortSignal& signal, ByteString const& header_value, GC::Ref<NavigationPreloadAbortAlgorithm> abort_algorithm)
{
    auto& realm = scope.realm();
    if (signal.aborted())
        return WebIDL::create_rejected_promise(realm, signal.reason());

    // NB: Clone the navigation itself, not the Request exposed to script, to keep its client and cookie context.
    auto preload_request = request.clone();
    // The client address belongs to the navigation's agent; the preload uses the original client snapshot.
    preload_request->set_client({});
    preload_request->set_initiator_type(Fetch::Infrastructure::Request::InitiatorType::Navigation);
    preload_request->header_list()->append({ "Service-Worker-Navigation-Preload"sv, header_value });
    preload_request->set_service_workers_mode(Fetch::Infrastructure::Request::ServiceWorkersMode::None);

    auto promise = WebIDL::create_promise(realm);
    Fetch::Infrastructure::FetchAlgorithms::Input algorithms { Fetch::Engine::BodyIntent::DeliverStreamToConsumerAgent };
    algorithms.process_response = GC::create_function(realm.heap(), GC::captures(promise, signal, abort_algorithm), [](auto& promise, auto& signal, auto& abort_algorithm, GC::Ref<Fetch::Infrastructure::ResponseView> response) {
        if (signal.aborted())
            return;
        auto& realm = WebIDL::promise_realm(promise);
        HTML::TemporaryExecutionContext context { realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        if (response->is_network_error()) {
            WebIDL::reject_promise(realm, promise, JS::TypeError::create(realm, "Navigation preload failed"_utf16));
            return;
        }
        if (auto body = response->body())
            abort_algorithm->body_stream = body->stream();
        auto response_object = Fetch::Response::create(response, Fetch::Headers::Guard::Immutable);
        WebIDL::resolve_promise(realm, promise, Bindings::wrap(Bindings::host_defined_wrapper_world(realm), realm, response_object));
    });
    algorithms.process_response_end_of_body = GC::create_function(realm.heap(), GC::captures(signal, abort_algorithm), [](auto& signal, auto& abort_algorithm, GC::Ref<Fetch::Infrastructure::ResponseView>) {
        abort_algorithm->body_stream = nullptr;
        if (abort_algorithm->id.has_value())
            signal.remove_abort_algorithm(abort_algorithm->id.release_value());
    });
    auto controller = Fetch::Fetching::fetch(realm, *preload_request, Fetch::Infrastructure::FetchAlgorithms::create(move(algorithms)), Fetch::Fetching::UseParallelQueue::Yes);
    abort_algorithm->id = signal.add_abort_algorithm(GC::create_function(realm.heap(), GC::captures(controller, signal, promise, abort_algorithm), [](auto& controller, auto& signal, auto& promise, auto& abort_algorithm) {
        auto& realm = WebIDL::promise_realm(promise);
        HTML::TemporaryExecutionContext context { realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        auto reason = signal.reason();
        controller->abort(realm, reason);
        WebIDL::reject_promise(realm, promise, reason);
        if (auto stream = exchange(abort_algorithm->body_stream, nullptr); stream && stream->is_readable())
            stream->error(reason);
    }));
    return promise;
}

// https://w3c.github.io/ServiceWorker/#create-fetch-event-and-dispatch
void ServiceWorkerGlobalScope::dispatch_fetch_event(NonnullRefPtr<Fetch::Infrastructure::Request> request, String client_id, String resulting_client_id, NonnullRefPtr<FetchEventAbortSignal> abort_signal, GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>> on_response)
{
    // Queue a task task to run the following substeps:
    // FIXME: Use the handle fetch task source.
    HTML::queue_global_task(HTML::Task::Source::Networking, realm().global_object(), GC::create_function(GC::Heap::the(), GC::captures(*this, request, client_id, resulting_client_id, abort_signal, on_response), [](ServiceWorkerGlobalScope& self, NonnullRefPtr<Fetch::Infrastructure::Request>& request, String& client_id, String& resulting_client_id, NonnullRefPtr<FetchEventAbortSignal>& abort_signal, GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>>& on_response) {
        auto& realm = self.realm();
        HTML::TemporaryExecutionContext context { realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };

        // 1. Let requestObject be the result of creating a Request object, given requestForServiceWorker, a new Headers
        //    object's guard which is "immutable", and workerRealm.
        auto signal = DOM::AbortSignal::create();
        abort_signal->follow(*signal, self);
        GC::Ptr<WebIDL::Promise> preload_response;
        GC::Ptr<DOM::AbortSignal> preload_signal;
        GC::Ptr<NavigationPreloadAbortAlgorithm> preload_abort_algorithm;
        if (request->is_navigation_request() && request->method() == "GET"sv && self.m_registration && self.has_event_listener(EventNames::fetch)) {
            auto settings = self.m_registration->navigation_preload_settings().state();
            if (settings.enabled) {
                preload_signal = MUST(DOM::AbortSignal::create_dependent_abort_signal({ { *signal } }));
                preload_abort_algorithm = realm.heap().allocate<NavigationPreloadAbortAlgorithm>();
                preload_response = start_navigation_preload(self, request, *preload_signal, settings.header_value, *preload_abort_algorithm);
                WebIDL::mark_promise_as_handled(*preload_response);
            }
        }
        GC::Ptr<Fetch::Infrastructure::Body> body;
        if (auto const* request_body = request->body().get_pointer<Fetch::Infrastructure::FetchBody>())
            body = Fetch::safely_extract_body(realm, request_body->source().value()).body;
        auto request_object = Fetch::Request::create(request, Fetch::Headers::Guard::Immutable, signal, body);

        // 2. Initialize e's type attribute to fetch, its cancelable attribute to true, its request attribute to
        //    requestObject, its clientId attribute to client's id, and its resultingClientId attribute to reservedClient's
        //    id if request is a non-subresource request.
        // FIXME: Set replacesClientId.
        auto event = FetchEvent::create(realm, EventNames::fetch, { .request = request_object, .client_id = move(client_id), .resulting_client_id = move(resulting_client_id), .replaces_client_id = {}, .preload_response = preload_response });
        event->set_cancelable(true);
        event->set_is_trusted(true);
        if (preload_signal) {
            event->set_preload_cleanup(GC::create_function(realm.heap(), GC::captures(preload_signal, preload_abort_algorithm, realm), [](auto& preload_signal, auto& abort_algorithm, auto& realm) {
                if (!abort_algorithm->id.has_value())
                    return;
                if (auto stream = abort_algorithm->body_stream; stream && (stream->has_been_locked() || stream->is_disturbed()))
                    return;
                preload_signal->signal_abort(JS::js_undefined(), realm.global_object());
            }));
        }

        // 3. Dispatch e at activeWorker's global object.
        self.dispatch_event(event);

        // 4. Wait for the respond-with entered flag, the wait to respond flag and the respond-with error flag.
        event->wait_for_response(on_response);
    }));
}

void ServiceWorkerGlobalScope::query_clients(Optional<Utf16String> id, Bindings::ClientType type, bool include_uncontrolled, GC::Ref<WebIDL::Promise> promise)
{
    auto request_id = m_next_client_query_id++;
    m_pending_client_queries.set(request_id, PendingClientQuery { promise, id.has_value() ? ClientRequest::Get : ClientRequest::MatchAll });
    if (m_thread_link)
        m_thread_link->query_service_worker_clients(request_id, move(id), type, include_uncontrolled);
    else
        did_query_clients(request_id, {}, false);
}

GC::Ref<WebIDL::Promise> ServiceWorkerGlobalScope::claim_clients()
{
    auto promise = WebIDL::create_promise(realm());
    auto request_id = m_next_client_query_id++;
    m_pending_client_queries.set(request_id, PendingClientQuery { promise, ClientRequest::Void });
    if (m_thread_link)
        m_thread_link->claim_service_worker_clients(request_id);
    else
        did_query_clients(request_id, {}, false);
    return promise;
}

void ServiceWorkerGlobalScope::did_query_clients(u64 request_id, Vector<ClientSnapshot> clients, bool insecure_client)
{
    auto query = m_pending_client_queries.take(request_id);
    if (!query.has_value())
        return;

    auto& realm = WebIDL::promise_realm(query->promise);
    HTML::TemporaryExecutionContext context { realm };
    if (query->request == ClientRequest::Void) {
        WebIDL::resolve_promise(query->promise, JS::js_undefined());
        return;
    }
    if (insecure_client) {
        WebIDL::reject_promise(query->promise, WebIDL::SecurityError::create(realm, "The client is not a secure context"_utf16));
        return;
    }

    GC::RootVector<JS::Value> values;
    auto& world = Bindings::host_defined_wrapper_world(realm);
    for (auto& client : clients)
        values.append(Bindings::wrap(world, realm, Client::create(*this, move(client))));
    if (query->request == ClientRequest::Get) {
        WebIDL::resolve_promise(query->promise, values.is_empty() ? JS::js_undefined() : values.first());
        return;
    }
    auto array = JS::Array::create_from(realm, values);
    MUST(array->set_integrity_level(JS::Object::IntegrityLevel::Frozen));
    WebIDL::resolve_promise(query->promise, array);
}

void ServiceWorkerGlobalScope::post_message_to_client(HTML::EnvironmentId const& id, HTML::SerializedTransferRecord message)
{
    if (m_thread_link)
        m_thread_link->post_message_to_service_worker_client(id, move(message));
}

// https://w3c.github.io/ServiceWorker/#dom-serviceworker-postmessage-message-options (step 6)
void ServiceWorkerGlobalScope::receive_client_message(Optional<ClientSnapshot> source, URL::Origin origin, HTML::SerializedTransferRecord message)
{
    auto& realm = this->realm();
    HTML::TemporaryExecutionContext context { realm };
    ExtendableMessageEvent::Init init;
    init.origin = origin.serialize();
    GC::RootVector<JS::Value> event_values;
    auto& world = Bindings::host_defined_wrapper_world(realm);
    if (source.has_value()) {
        init.source = Bindings::wrap(world, realm, Client::create(*this, source.release_value()));
        event_values.append(init.source);
    }

    auto deserialized = HTML::structured_deserialize_with_transfer(message, realm);
    auto const& type = deserialized.is_exception() ? HTML::EventNames::messageerror : HTML::EventNames::message;
    GC::RootVector<JS::Value> ports;
    if (!deserialized.is_exception()) {
        auto result = deserialized.release_value();
        init.data = result.deserialized;
        event_values.append(init.data);
        for (auto const& item : result.transferred_values) {
            if (Bindings::impl_from<HTML::MessagePort>(item.ptr()))
                ports.append(item.ptr());
        }
    }
    auto port_array = JS::Array::create_from(realm, ports);
    MUST(port_array->set_integrity_level(JS::Object::IntegrityLevel::Frozen));
    init.ports = port_array;
    event_values.append(init.ports);
    auto event = ExtendableMessageEvent::create(realm, type, init);
    event->set_is_trusted(true);
    HTML::queue_global_task(HTML::Task::Source::DOMManipulation, realm.global_object(), GC::create_function(GC::Heap::the(), GC::captures(*this, event), [](ServiceWorkerGlobalScope& scope, GC::Ref<ExtendableMessageEvent>& event) {
        scope.dispatch_event(event);
        if (scope.m_thread_link) {
            event->wait_for_extend_lifetime_promises(scope.realm(), GC::create_function(scope.heap(), GC::captures(scope), [](ServiceWorkerGlobalScope& scope, bool) {
                scope.m_thread_link->service_worker_message_finished();
            }));
        }
    }));
}

}
