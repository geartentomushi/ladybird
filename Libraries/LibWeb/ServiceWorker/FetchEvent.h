/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/String.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/Responses.h>
#include <LibGC/Function.h>
#include <LibWeb/Bindings/FetchEvent.h>
#include <LibWeb/ServiceWorker/ExtendableEvent.h>

namespace Web::ServiceWorker {

using FetchEventInit = Bindings::FetchEventInit;

void close_pending_response_body_producers();

// https://w3c.github.io/ServiceWorker/#fetchevent-interface
class FetchEvent final : public ExtendableEvent {
    WEB_WRAPPABLE(FetchEvent, ExtendableEvent);
    GC_DECLARE_ALLOCATOR(FetchEvent);

public:
    struct Init {
        GC::Ref<Fetch::Request> request;
        String client_id;
        String resulting_client_id;
        String replaces_client_id;
        GC::Ptr<WebIDL::Promise> preload_response {};
    };

    using OnResponse = GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>>;

    [[nodiscard]] static GC::Ref<FetchEvent> create(JS::Realm&, Utf16FlyString const& event_name, Init const&);
    static WebIDL::ExceptionOr<GC::Ref<FetchEvent>> construct_impl(JS::Realm&, Utf16FlyString const& event_name, FetchEventInit const&);
    virtual ~FetchEvent() override;

    GC::Ref<Fetch::Request> request() const { return m_request; }
    GC::Ref<WebIDL::Promise> preload_response()
    {
        m_preload_response_accessed = true;
        return m_preload_response;
    }
    void set_preload_cleanup(GC::Ref<GC::Function<void()>> cleanup) { m_preload_cleanup = cleanup; }
    String const& client_id() const { return m_client_id; }
    String const& resulting_client_id() const { return m_resulting_client_id; }
    String const& replaces_client_id() const { return m_replaces_client_id; }
    GC::Ref<WebIDL::Promise> handled() const { return m_handled; }

    WebIDL::ExceptionOr<void> respond_with(GC::Ref<WebIDL::Promise>);

    // Handle fetch's steps once the event is dispatched: calls on_response with null if no listener responded, with a
    // network error if responding failed, and otherwise with the response.
    void wait_for_response(OnResponse on_response);

private:
    FetchEvent(JS::Realm&, Utf16FlyString const& event_name, ExtendableEventInit const&, Init const&, HighResolutionTime::DOMHighResTimeStamp);

    virtual void visit_edges(Cell::Visitor&) override;

    void set_potential_response(RefPtr<Fetch::Infrastructure::Response>);
    void finish_preload();
    void respond(OnResponse);

    GC::Ref<JS::Realm> m_realm;
    GC::Ref<Fetch::Request> m_request;
    GC::Ref<WebIDL::Promise> m_preload_response;
    bool m_preload_response_accessed { false };
    GC::Ptr<GC::Function<void()>> m_preload_cleanup;
    String m_client_id;
    String m_resulting_client_id;
    String m_replaces_client_id;
    GC::Ref<WebIDL::Promise> m_handled;

    // https://w3c.github.io/ServiceWorker/#fetchevent-potential-response
    RefPtr<Fetch::Infrastructure::Response> m_potential_response;

    // https://w3c.github.io/ServiceWorker/#fetchevent-respond-with-entered-flag
    bool m_respond_with_entered { false };

    // https://w3c.github.io/ServiceWorker/#fetchevent-respond-with-error-flag
    bool m_respond_with_error { false };

    // https://w3c.github.io/ServiceWorker/#fetchevent-wait-to-respond-flag
    bool m_wait_to_respond { false };

    GC::Ptr<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>> m_on_response;
};

}
