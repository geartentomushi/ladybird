/*
 * Copyright (c) 2023, Andrew Kaster <akaster@serenityos.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/HashMap.h>
#include <AK/Utf16String.h>
#include <LibURL/URL.h>
#include <LibWeb/Bindings/Worker.h>
#include <LibWeb/Forward.h>
#include <LibWeb/HTML/DedicatedWorkerThreadLink.h>
#include <LibWebCommon/Bindings/Request.h>
#include <LibWebCommon/HTML/WorkerAgentTypes.h>

namespace Web::ServiceWorker {

class Registration;

}

namespace Web::HTML {

// https://html.spec.whatwg.org/multipage/workers.html#workeroptions
struct WorkerOptions {
    Utf16String name;
    Bindings::WorkerType type { Bindings::WorkerType::Classic };
    Bindings::RequestCredentials credentials { Bindings::RequestCredentials::SameOrigin };
};

// FIXME: Figure out a better naming convention for this type of parent/child process pattern.
class WorkerAgentParent : public GC::Cell {
    GC_CELL(WorkerAgentParent, GC::Cell);
    GC_DECLARE_ALLOCATOR(WorkerAgentParent);

public:
    static GC::Ref<WorkerAgentParent> create(URL::URL, WorkerOptions const&, bool extended_lifetime,
        GC::Ptr<MessagePort> outside_port, GC::Ref<EnvironmentSettingsObject> outside_settings,
        GC::Ref<DOM::EventTarget> worker_event_target, AgentType,
        Optional<ServiceWorkerRegistrationSnapshot> service_worker_registration = {}, GC::Ptr<ServiceWorker::ServiceWorker> service_worker = nullptr);

    static WEB_API void did_fail_loading_worker_script(WorkerAgentOwnerToken);
    static WEB_API void did_report_worker_exception(WorkerAgentOwnerToken, Utf16String message, Utf16String filename, u32 lineno, u32 colno);
    static WEB_API void did_report_content_security_policy_violation(WorkerAgentOwnerToken, u64 policy_index, String effective_directive, URL::URL resource);
    static WEB_API void did_close_worker(WorkerAgentOwnerToken);
    static WEB_API void did_worker_agent_die(WorkerAgentOwnerToken);
    static WEB_API void did_finish_service_worker_lifecycle_step(WorkerAgentOwnerToken, u64 request_id, bool succeeded);
    static WEB_API void did_finish_service_worker_fetch_event(WorkerAgentOwnerToken, u64 request_id, RefPtr<Fetch::Infrastructure::Response>);
    static WEB_API Vector<ServiceWorker::ClientSnapshot> query_service_worker_clients(WorkerAgentOwnerToken, Optional<Utf16String> const&, Bindings::ClientType, bool include_uncontrolled, bool& insecure_client);
    static WEB_API void claim_service_worker_clients(WorkerAgentOwnerToken);
    static WEB_API RefPtr<ServiceWorker::NavigationPreloadSettings> navigation_preload_settings(WorkerAgentOwnerToken);
    static WEB_API void request_service_worker_skip_waiting(WorkerAgentOwnerToken);
    static WEB_API void store_service_worker_script_resource(WorkerAgentOwnerToken, ServiceWorkerScriptResource);
    static Vector<NonnullRefPtr<ServiceWorker::Registration>> live_service_worker_registrations_for_origin(URL::Origin const&);
    void service_worker_message_queued();
    static WEB_API void service_worker_message_finished(WorkerAgentOwnerToken);
    static WEB_API void post_message_to_service_worker_client(WorkerAgentOwnerToken, EnvironmentId const&, SerializedTransferRecord);
    static WEB_API void did_write_rtc_transform_encoded_frame(WorkerAgentOwnerToken, u64 transform_id, WebRTC::EncodedFrame);

    // Replies with whether a service worker controls the dedicated worker, and with that service worker's response or
    // null for the fetch to go on to the network.
    using DedicatedWorkerFetchReply = Function<void(bool is_controlled, RefPtr<Fetch::Infrastructure::Response>)>;
    static WEB_API void handle_fetch_of_dedicated_worker(WorkerAgentOwnerToken, NonnullRefPtr<Fetch::Infrastructure::Request>, String client_id, bool is_worker_script_fetch, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal>, DedicatedWorkerFetchReply);
    static WEB_API void handle_navigation_fetch(WorkerAgentOwnerToken, URL::URL scope, NonnullRefPtr<Fetch::Infrastructure::Request>, String resulting_client_id, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal>, DedicatedWorkerFetchReply);

    void terminate();
    void terminate_for_site_data_clear();

    // Fails the step if the service worker's script fails to load or run, or the worker goes away.
    void run_service_worker_lifecycle_step(ServiceWorkerLifecycleStep, GC::Ref<GC::Function<void(bool succeeded)>> on_complete);
    void set_navigation_service_worker_active(bool);
    WEB_API void dispatch_service_worker_fetch_event(NonnullRefPtr<Fetch::Infrastructure::Request>, String client_id, String resulting_client_id, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal>, GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>> on_response);
    bool keeps_service_worker_alive_after_owner_discard() const;
    bool owner_discarded() const;

protected:
    virtual void visit_edges(Cell::Visitor&) override;
    virtual void finalize() override;

public:
    GC::Ptr<MessagePort> outside_port() const { return m_outside_port; }
    DedicatedWorkerThreadLink* dedicated_worker_thread_link() const { return m_dedicated_worker_thread_link.ptr(); }

    void rtc_transform_init(u64 transform_id, SerializedTransferRecord options_record);
    void rtc_transform_teardown(u64 transform_id);
    void rtc_transform_encoded_frame(u64 transform_id, WebRTC::EncodedFrame);

    using TransformFrameWrittenCallback = AK::Function<void(WebRTC::EncodedFrame)>;
    void register_transform_frame_callback(u64 transform_id, TransformFrameWrittenCallback callback);

private:
    WorkerAgentParent(URL::URL, WorkerOptions const&, bool extended_lifetime, GC::Ptr<MessagePort> outside_port,
        GC::Ref<EnvironmentSettingsObject> outside_settings, GC::Ref<DOM::EventTarget> worker_event_target,
        AgentType, Optional<ServiceWorkerRegistrationSnapshot> service_worker_registration, GC::Ptr<ServiceWorker::ServiceWorker>);

    void start();
    void forget_agent();
    void fail_pending_service_worker_lifecycle_steps();
    void fall_back_pending_service_worker_fetch_events();
    void give_up_on_parked_end();
    void dispatch_error_event();
    void dispatch_worker_exception(Utf16String message, Utf16String filename, u32 lineno, u32 colno);
    void report_content_security_policy_violation(u64 policy_index, String effective_directive, URL::URL resource);

    static WorkerAgentOwnerToken next_owner_token();

    WorkerOptions m_worker_options;
    bool m_extended_lifetime { false };
    AgentType m_agent_type { AgentType::DedicatedWorker };
    URL::URL m_url;
    Optional<ServiceWorkerRegistrationSnapshot> m_service_worker_registration;
    WorkerAgentId m_agent_id { 0 };
    RefPtr<DedicatedWorkerThreadLink> m_dedicated_worker_thread_link;
    WorkerAgentOwnerToken m_owner_token { 0 };
    u64 m_parked_end_token { 0 };

    GC::Ptr<MessagePort> m_message_port;
    GC::Ptr<MessagePort> m_outside_port;
    GC::Ref<EnvironmentSettingsObject> m_outside_settings;
    GC::Ref<DOM::EventTarget> m_worker_event_target;
    GC::Ptr<ServiceWorker::ServiceWorker> m_service_worker;
    RefPtr<ServiceWorker::Registration> m_registration_with_pending_messages;

    HashMap<u64, TransformFrameWrittenCallback> m_transform_frame_callbacks;

    HashMap<u64, GC::Ref<GC::Function<void(bool succeeded)>>> m_pending_service_worker_lifecycle_steps;
    u64 m_next_service_worker_lifecycle_step_id { 1 };
    struct PendingServiceWorkerFetchEvent {
        GC::Ref<GC::Function<void(RefPtr<Fetch::Infrastructure::Response>)>> on_response;
        bool is_navigation;
    };
    HashMap<u64, PendingServiceWorkerFetchEvent> m_pending_service_worker_fetch_events;
    u64 m_next_service_worker_fetch_event_id { 1 };
    RefPtr<ServiceWorker::ServiceWorkerRecord> m_dedicated_worker_service_worker;
    HashMap<u64, DedicatedWorkerFetchReply> m_pending_dedicated_worker_fetches;
    u64 m_next_dedicated_worker_fetch_id { 1 };
};

}
