/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibCore/ImmutableBytes.h>
#include <LibGC/Heap.h>
#include <LibJS/Runtime/Realm.h>
#include <LibWeb/Bindings/Wrappable.h>
#include <LibWeb/Fetch/Infrastructure/HTTP/Bodies.h>
#include <LibWeb/Fetch/Request.h>
#include <LibWeb/Fetch/Response.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/ServiceWorker/FetchEvent.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::ServiceWorker {

GC_DEFINE_ALLOCATOR(FetchEvent);

GC::Ref<FetchEvent> FetchEvent::create(JS::Realm& realm, Utf16FlyString const& event_name, Init const& init)
{
    return GC::Heap::the().allocate<FetchEvent>(realm, event_name, ExtendableEventInit {}, init, HighResolutionTime::current_high_resolution_time(realm.global_object()));
}

// https://w3c.github.io/ServiceWorker/#dom-fetchevent-fetchevent
WebIDL::ExceptionOr<GC::Ref<FetchEvent>> FetchEvent::construct_impl(JS::Realm& realm, Utf16FlyString const& event_name, FetchEventInit const& event_init)
{
    Init init {
        .request = *event_init.request,
        .client_id = event_init.client_id.to_utf8(),
        .resulting_client_id = event_init.resulting_client_id.to_utf8(),
        .replaces_client_id = event_init.replaces_client_id.to_utf8(),
    };
    return GC::Heap::the().allocate<FetchEvent>(realm, event_name, event_init, init, HighResolutionTime::current_high_resolution_time(realm.global_object()));
}

FetchEvent::FetchEvent(JS::Realm& realm, Utf16FlyString const& event_name, ExtendableEventInit const& event_init, Init const& init, HighResolutionTime::DOMHighResTimeStamp time_stamp)
    : ExtendableEvent(event_name, event_init, time_stamp)
    , m_realm(realm)
    , m_request(init.request)
    // FIXME: Resolve with the navigation preload response, once navigation requests are handled.
    , m_preload_response(WebIDL::create_resolved_promise(realm, JS::js_undefined()))
    , m_client_id(init.client_id)
    , m_resulting_client_id(init.resulting_client_id)
    , m_replaces_client_id(init.replaces_client_id)
    , m_handled(WebIDL::create_promise(realm))
{
    // NB: handled is rejected for every fetch the service worker does not respond to, which is not an error.
    WebIDL::mark_promise_as_handled(m_handled);
}

FetchEvent::~FetchEvent() = default;

void FetchEvent::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_realm);
    visitor.visit(m_request);
    visitor.visit(m_preload_response);
    visitor.visit(m_handled);
    visitor.visit(m_on_response);
}

// https://w3c.github.io/ServiceWorker/#dom-fetchevent-respondwith
WebIDL::ExceptionOr<void> FetchEvent::respond_with(GC::Ref<WebIDL::Promise> response_promise)
{
    // 1. Let event be this.
    // 2. If event's dispatch flag is unset, throw an "InvalidStateError" DOMException.
    if (!dispatched())
        return WebIDL::InvalidStateError::create("respondWith() can only be called while the event is dispatched"_utf16);

    // 3. If event's respond-with entered flag is set, throw an "InvalidStateError" DOMException.
    if (m_respond_with_entered)
        return WebIDL::InvalidStateError::create("respondWith() has already been called"_utf16);

    // 4. Add lifetime promise r to event.
    TRY(wait_until(response_promise));

    // 5. Set event's stop propagation flag and stop immediate propagation flag.
    stop_immediate_propagation();

    // 6. Set event's respond-with entered flag.
    m_respond_with_entered = true;

    // 7. Set event's wait to respond flag.
    m_wait_to_respond = true;

    // 8. Let targetRealm be event's relevant Realm.
    auto& target_realm = *m_realm;

    // 9. Upon rejection of r:
    auto on_rejected = GC::create_function(GC::Heap::the(), GC::captures(*this), [](FetchEvent& self, JS::Value) -> WebIDL::ExceptionOr<JS::Value> {
        // 1. Set event's respond-with error flag.
        self.m_respond_with_error = true;

        // 2. Unset event's wait to respond flag.
        self.set_potential_response(nullptr);
        return JS::js_undefined();
    });

    // 10. Upon fulfillment of r with response:
    auto on_fulfilled = GC::create_function(GC::Heap::the(), GC::captures(*this, target_realm), [](FetchEvent& self, JS::Realm& target_realm, JS::Value value) -> WebIDL::ExceptionOr<JS::Value> {
        // 1. If response is not a Response object, then set the respond-with error flag.
        auto* response = value.is_object() ? Bindings::impl_from<Fetch::Response>(&value.as_object()) : nullptr;
        if (!response) {
            self.m_respond_with_error = true;
            self.set_potential_response(nullptr);
            return JS::js_undefined();
        }

        // 2. Else:
        //    1. If response is disturbed or locked, then set the respond-with error flag.
        if (response->is_unusable()) {
            self.m_respond_with_error = true;
            self.set_potential_response(nullptr);
            return JS::js_undefined();
        }

        //    2. Let potentialResponse be a copy of response's associated response, except for its body.
        auto response_view = response->response();
        auto potential_response = response_view->record()->clone();
        potential_response->set_body({});

        //    3. If response's body is non-null, run these substeps: [enqueue its chunks into a new body]
        // AD-HOC: The response crosses over to the agent that started the fetch, so its body is read fully into
        //         bytes instead of streamed.
        // NB: An opaque response hides its body, which the client still needs.
        auto body = response_view->unsafe_response()->body();
        if (!body) {
            //    4. Set event's potential response to potentialResponse.
            // 3. Unset event's wait to respond flag.
            self.set_potential_response(move(potential_response));
            return JS::js_undefined();
        }

        // NB: Only the event holds potentialResponse, so that nothing on this thread keeps it once it is handed over.
        self.m_response_awaiting_body = move(potential_response);
        auto process_body = GC::create_function(GC::Heap::the(), GC::captures(self), [](FetchEvent& self, ByteBuffer bytes) {
            auto potential_response = self.m_response_awaiting_body.release_nonnull();
            potential_response->set_body(Fetch::Infrastructure::ResponseBody::from_bytes(Core::ImmutableBytes::adopt(move(bytes))));
            self.set_potential_response(move(potential_response));
        });
        auto process_body_error = GC::create_function(GC::Heap::the(), GC::captures(self), [](FetchEvent& self, JS::Value) {
            self.m_response_awaiting_body = nullptr;
            self.m_respond_with_error = true;
            self.set_potential_response(nullptr);
        });
        body->fully_read(target_realm, process_body, process_body_error, GC::Ref { target_realm.global_object() });
        return JS::js_undefined();
    });

    WebIDL::react_to_promise(response_promise, on_fulfilled, on_rejected);
    return {};
}

void FetchEvent::set_potential_response(RefPtr<Fetch::Infrastructure::Response> response)
{
    m_potential_response = move(response);
    m_wait_to_respond = false;
    if (auto on_response = exchange(m_on_response, nullptr))
        respond(*on_response);
}

// https://w3c.github.io/ServiceWorker/#handle-fetch (steps 24.4 and on)
void FetchEvent::wait_for_response(OnResponse on_response)
{
    // If e's respond-with entered flag is unset: reject eventHandled with a "NetworkError" DOMException, and HTTP
    // fetch goes on without the service worker.
    if (!m_respond_with_entered) {
        HTML::TemporaryExecutionContext context { *m_realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
        WebIDL::reject_promise(*m_realm, m_handled, WebIDL::NetworkError::create("The service worker did not respond"_utf16));

        // If eventCanceled is true, return a network error.
        if (cancelled()) {
            on_response->function()(Fetch::Infrastructure::Response::network_error("The service worker canceled the fetch event"_string));
            return;
        }
        on_response->function()(nullptr);
        return;
    }

    // Wait for task to have executed or for parallelQueue to have its wait to respond flag unset.
    if (m_wait_to_respond) {
        m_on_response = on_response;
        return;
    }
    respond(on_response);
}

void FetchEvent::respond(OnResponse on_response)
{
    HTML::TemporaryExecutionContext context { *m_realm, HTML::TemporaryExecutionContext::CallbacksEnabled::Yes };
    // If respondWithEntered is true and e's respond-with error flag is set, return a network error.
    if (m_respond_with_error || !m_potential_response) {
        WebIDL::reject_promise(*m_realm, m_handled, WebIDL::NetworkError::create("The service worker's response failed"_utf16));
        on_response->function()(Fetch::Infrastructure::Response::network_error("The service worker's response failed"_string));
        return;
    }

    // Return response, resolving eventHandled once it is used.
    // NB: The response is reference counted without atomics, so this thread lets go of it as it hands it over.
    WebIDL::resolve_promise(*m_realm, m_handled, JS::js_undefined());
    on_response->function()(exchange(m_potential_response, nullptr));
}

}
