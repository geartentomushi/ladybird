/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/Function.h>
#include <AK/Mutex.h>
#include <AK/NonnullRefPtr.h>
#include <AK/String.h>
#include <AK/Utf16String.h>
#include <AK/Vector.h>
#include <LibCore/Forward.h>
#include <LibGC/Forward.h>
#include <LibURL/URL.h>
#include <LibWeb/Forward.h>
#include <LibWeb/HTML/DedicatedWorkerThreadLink.h>
#include <LibWebCommon/HTML/WorkerAgentForward.h>
#include <WebContent/Worker/Forward.h>

namespace WebWorker {

class DedicatedWorkerThreadLink final : public Web::HTML::DedicatedWorkerThreadLink {
public:
    static NonnullRefPtr<DedicatedWorkerThreadLink> create(Web::HTML::WorkerAgentOwnerToken);
    virtual ~DedicatedWorkerThreadLink() override;

    Web::HTML::WorkerAgentOwnerToken owner_token() const { return m_owner_token; }

    void attach_worker_connection(ConnectionFromClient&);
    void detach_worker_connection();

    void post_to_owner(Function<void()>);

    void report_script_load_failure_to_owner();
    void report_exception_to_owner(Utf16String message, Utf16String filename, u32 lineno, u32 colno);
    void report_content_security_policy_violation_to_owner(u64 policy_index, String effective_directive, URL::URL const& resource);
    void report_close_to_owner();
    void report_death_to_owner();
    void report_service_worker_lifecycle_step_result_to_owner(u64 request_id, bool succeeded);
    void report_service_worker_fetch_event_result_to_owner(u64 request_id, RefPtr<Web::Fetch::Infrastructure::Response>);
    void hand_fetch_to_owners_service_worker(NonnullRefPtr<Web::Fetch::Infrastructure::Request>, String client_id, bool is_worker_script_fetch, NonnullRefPtr<Web::ServiceWorker::FetchEventAbortSignal>, u64 fetch_id);

    virtual void terminate() override;

    virtual void run_service_worker_lifecycle_step(Web::HTML::ServiceWorkerLifecycleStep, u64 request_id) override;
    virtual void dispatch_service_worker_fetch_event(NonnullRefPtr<Web::Fetch::Infrastructure::Request>, String client_id, String resulting_client_id, NonnullRefPtr<Web::ServiceWorker::FetchEventAbortSignal>, u64 request_id) override;
    virtual void query_service_worker_clients(u64 request_id, Optional<Utf16String> id, Web::Bindings::ClientType, bool include_uncontrolled) override;
    virtual void claim_service_worker_clients(u64 request_id) override;
    virtual void request_service_worker_skip_waiting(u64 request_id) override;
    virtual void store_service_worker_script_resource(Web::HTML::ServiceWorkerScriptResource) override;
    virtual void service_worker_message_finished() override;
    virtual void post_message_to_service_worker_client(Web::HTML::EnvironmentId, Web::HTML::SerializedTransferRecord) override;
    virtual void post_message_to_service_worker(Optional<Web::ServiceWorker::ClientSnapshot>, URL::Origin, Web::HTML::SerializedTransferRecord) override;
    virtual void rtc_transform_init(u64 transform_id, Web::HTML::SerializedTransferRecord options_record) override;
    virtual void rtc_transform_teardown(u64 transform_id) override;
    virtual void rtc_transform_encoded_frame(u64 transform_id, Web::WebRTC::EncodedFrame) override;

private:
    explicit DedicatedWorkerThreadLink(Web::HTML::WorkerAgentOwnerToken);

    using WorkerConnectionTask = Function<void(ConnectionFromClient&)>;
    void post_to_worker(WorkerConnectionTask);
    Function<void()> run_on_attached_worker_connection(WorkerConnectionTask);

    Web::HTML::WorkerAgentOwnerToken m_owner_token { 0 };
    NonnullRefPtr<Core::WeakEventLoopReference> m_owner_event_loop;

    Mutex m_mutex;
    RefPtr<Core::WeakEventLoopReference> m_worker_event_loop;
    RefPtr<Web::HTML::ScriptAbortHandle> m_worker_script_abort_handle;
    u64 m_worker_lock_agent_id { 0 };
    Vector<WorkerConnectionTask> m_tasks_posted_before_worker_attached;

    ConnectionFromClient* m_worker_connection { nullptr };
};

}

// NB: The tasks the link keeps cross between threads, so they can't be GC::Functions. They capture no cells.
GC_UNTRACED_CAPTURE_WITH_ROOTED_CALLBACKS(WebWorker::DedicatedWorkerThreadLink);
