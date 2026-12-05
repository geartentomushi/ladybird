/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/AtomicRefCounted.h>
#include <AK/ByteBuffer.h>
#include <AK/String.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/Requests.h>
#include <LibFetch/Fetch/Infrastructure/HTTP/Responses.h>
#include <LibWeb/Forward.h>
#include <LibWeb/ServiceWorker/NavigationPreloadSettings.h>
#include <LibWeb/WebRTC/EncodedFrame.h>
#include <LibWebCommon/Bindings/Client.h>
#include <LibWebCommon/HTML/Scripting/EnvironmentId.h>
#include <LibWebCommon/HTML/SerializationRecords.h>

namespace Web::ServiceWorker {

class FetchEventAbortSignal;

}

namespace Web::HTML {

struct ServiceWorkerScriptResource;

enum class ServiceWorkerLifecycleStep : u8 {
    RunScript,
    Install,
    Activate,
};

class DedicatedWorkerThreadLink : public AtomicRefCounted<DedicatedWorkerThreadLink> {
public:
    virtual ~DedicatedWorkerThreadLink() = default;

    RefPtr<ServiceWorker::NavigationPreloadSettings> const& navigation_preload_settings() const { return m_navigation_preload_settings; }

    virtual void terminate() = 0;

    // Replies once the step is done, with whether it succeeded.
    virtual void run_service_worker_lifecycle_step(ServiceWorkerLifecycleStep, u64 request_id) = 0;
    // Replies with the service worker's response to the request, or with null for the fetch to go on to the network.
    virtual void dispatch_service_worker_fetch_event(NonnullRefPtr<Fetch::Infrastructure::Request>, String client_id, String resulting_client_id, NonnullRefPtr<ServiceWorker::FetchEventAbortSignal>, u64 request_id) = 0;
    virtual void query_service_worker_clients(u64 request_id, Optional<Utf16String> id, Bindings::ClientType, bool include_uncontrolled) = 0;
    virtual void claim_service_worker_clients(u64 request_id) = 0;
    virtual void request_service_worker_skip_waiting(u64 request_id) = 0;
    virtual void store_service_worker_script_resource(ServiceWorkerScriptResource) = 0;
    virtual void service_worker_message_finished() = 0;
    virtual void post_message_to_service_worker_client(EnvironmentId, SerializedTransferRecord) = 0;
    virtual void post_message_to_service_worker(Optional<ServiceWorker::ClientSnapshot>, URL::Origin, SerializedTransferRecord) = 0;

    virtual void rtc_transform_init(u64 transform_id, SerializedTransferRecord options_record) = 0;
    virtual void rtc_transform_teardown(u64 transform_id) = 0;
    virtual void rtc_transform_encoded_frame(u64 transform_id, WebRTC::EncodedFrame) = 0;

protected:
    explicit DedicatedWorkerThreadLink(RefPtr<ServiceWorker::NavigationPreloadSettings> settings)
        : m_navigation_preload_settings(move(settings))
    {
    }

private:
    RefPtr<ServiceWorker::NavigationPreloadSettings> const m_navigation_preload_settings;
};

}
