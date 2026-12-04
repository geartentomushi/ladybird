/*
 * Copyright (c) 2024-2025, Shannon Booth <shannon@serenityos.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/HTML/DedicatedWorkerThreadLink.h>
#include <LibWeb/HTML/Scripting/Fetching.h>
#include <LibWeb/HTML/WorkerGlobalScope.h>
#include <LibWeb/ServiceWorker/Client.h>
#include <LibWeb/ServiceWorker/Registration.h>
#include <LibWebCommon/HTML/WorkerAgentTypes.h>

namespace Web::ServiceWorker {

// https://w3c.github.io/ServiceWorker/#serviceworkerglobalscope
class WEB_API ServiceWorkerGlobalScope : public HTML::WorkerGlobalScope {
    WEB_WRAPPABLE(ServiceWorkerGlobalScope, HTML::WorkerGlobalScope);
    GC_DECLARE_ALLOCATOR(ServiceWorkerGlobalScope);

public:
    virtual ~ServiceWorkerGlobalScope() override;

    void set_oninstall(GC::Ptr<WebIDL::CallbackType>);
    GC::Ptr<WebIDL::CallbackType> oninstall();

    void set_onactivate(GC::Ptr<WebIDL::CallbackType>);
    GC::Ptr<WebIDL::CallbackType> onactivate();

    void set_onfetch(GC::Ptr<WebIDL::CallbackType>);
    GC::Ptr<WebIDL::CallbackType> onfetch();

    void set_onmessage(GC::Ptr<WebIDL::CallbackType>);
    GC::Ptr<WebIDL::CallbackType> onmessage();

    void set_onmessageerror(GC::Ptr<WebIDL::CallbackType>);
    GC::Ptr<WebIDL::CallbackType> onmessageerror();

    [[nodiscard]] GC::Ref<CookieStore::CookieStore> cookie_store();

    GC::Ref<WebIDL::Promise> skip_waiting();

    GC::Ref<Clients> clients();
    GC::Ref<ServiceWorkerRegistration> registration();
    GC::Ref<ServiceWorker> service_worker();

    void set_up_service_worker(HTML::ServiceWorkerRegistrationSnapshot const&, RefPtr<HTML::DedicatedWorkerThreadLink>);
    WEB_API void fetch_script(NonnullRefPtr<Fetch::Infrastructure::Request>, HTML::ProcessCustomFetchResponse, bool allow_install_time_fetch = false);

    void query_clients(Optional<Utf16String> id, Bindings::ClientType, bool include_uncontrolled, GC::Ref<WebIDL::Promise>);
    GC::Ref<WebIDL::Promise> claim_clients();
    WEB_API void did_query_clients(u64 request_id, Vector<ClientSnapshot>, bool insecure_client);
    void post_message_to_client(HTML::EnvironmentId const&, HTML::SerializedTransferRecord);
    WEB_API void receive_client_message(Optional<ClientSnapshot>, URL::Origin, HTML::SerializedTransferRecord);

    // https://w3c.github.io/ServiceWorker/#dfn-active-worker
    bool is_active_worker() const;

    // Runs a step of the service worker's lifecycle that its registration asked for from another agent.
    void run_lifecycle_step(HTML::ServiceWorkerLifecycleStep, GC::Ref<GC::Function<void(bool succeeded)>> on_complete);

    // Runs handle fetch's steps on the worker for request: calls on_response with null for the fetch to go on to the
    // network, or with the worker's response.
    void dispatch_fetch_event(NonnullRefPtr<Fetch::Infrastructure::Request>, String client_id, String resulting_client_id, NonnullRefPtr<FetchEventAbortSignal>, GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>> on_response);

protected:
    explicit ServiceWorkerGlobalScope(GC::Ref<Web::Page>);

private:
    virtual void initialize_web_interfaces_impl() override;
    virtual void visit_edges(Cell::Visitor&) override;

    void did_finish_install(bool succeeded);

    GC::Ptr<CookieStore::CookieStore> m_cookie_store;
    GC::Ptr<Clients> m_clients;
    RefPtr<HTML::DedicatedWorkerThreadLink> m_thread_link;
    Vector<HTML::ServiceWorkerScriptResource> m_script_resources;
    bool m_restarting { false };
    bool m_force_bypass_cache { false };
    enum class ClientRequest { Get,
        MatchAll,
        Void };
    struct PendingClientQuery {
        GC::Ref<WebIDL::Promise> promise;
        ClientRequest request;
    };
    HashMap<u64, PendingClientQuery> m_pending_client_queries;
    u64 m_next_client_query_id { 1 };

    // NB: The service worker registration and the service worker live in the agent of the client that registered the
    //     service worker. This agent keeps its own copy of both, which follows the lifecycle steps run on it.
    // FIXME: Share them with the client's agent, once service workers are managed by the user agent.
    RefPtr<Registration> m_registration;
    RefPtr<ServiceWorkerRecord> m_service_worker;
};

}
