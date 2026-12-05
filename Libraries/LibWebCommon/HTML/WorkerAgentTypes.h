/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteBuffer.h>
#include <AK/Utf16String.h>
#include <LibHTTP/Header.h>
#include <LibIPC/Forward.h>
#include <LibURL/URL.h>
#include <LibWebCommon/Bindings/ServiceWorkerRegistration.h>
#include <LibWebCommon/Export.h>
#include <LibWebCommon/HTML/Scripting/SerializedEnvironmentSettingsObject.h>
#include <LibWebCommon/HTML/SerializationRecords.h>
#include <LibWebCommon/HTML/WorkerAgentForward.h>
#include <LibWebCommon/HTML/WorkerTypes.h>
#include <LibWebCommon/StorageAPI/StorageKey.h>

namespace Web::HTML {

// Generous enough for a site that starts a worker per CPU core, as compute-heavy sites do. A worker on a thread costs
// less than a process, but still has a heap, JIT threads and connections to itself, and one page can start them all.
// The Browser allows this many per top-level site, and a WebContent process this many on its threads.
static constexpr size_t maximum_worker_count = 64;

struct ServiceWorkerScriptResource {
    URL::URL request_url;
    Vector<URL::URL> response_urls;
    Vector<HTTP::Header> headers;
    ByteBuffer body;
    bool opaque { false };
};

// The service worker registration that a service worker agent runs for.
struct ServiceWorkerRegistrationSnapshot {
    URL::URL scope_url;
    Bindings::ServiceWorkerUpdateViaCache update_via_cache { Bindings::ServiceWorkerUpdateViaCache::Imports };
    bool initially_active { false };
    bool force_bypass_cache { false };
    Vector<ServiceWorkerScriptResource> script_resources;
};

struct WEBCOMMON_API WorkerAgentStartRequest {
    URL::URL url;
    AgentType agent_type { AgentType::DedicatedWorker };
    WorkerType type { WorkerType::Classic };
    RequestCredentials credentials { RequestCredentials::SameOrigin };
    String name;
    bool extended_lifetime { false };
    TransferDataEncoder outside_port;
    SerializedEnvironmentSettingsObject outside_settings;
    bool caller_is_secure_context { false };
    // The rendering rate of the spawning page, used to pace rendering updates in worker event
    // loops, which have no display connection of their own.
    double maximum_frames_per_second { 60.0 };
    WorkerAgentOwnerToken owner_token { 0 };
    Optional<ServiceWorkerRegistrationSnapshot> service_worker_registration;
};

}

namespace IPC {

template<>
WEBCOMMON_API ErrorOr<void> encode(Encoder&, Web::HTML::ServiceWorkerScriptResource const&);

template<>
WEBCOMMON_API ErrorOr<Web::HTML::ServiceWorkerScriptResource> decode(Decoder&);

template<>
WEBCOMMON_API ErrorOr<void> encode(Encoder&, Web::HTML::ServiceWorkerRegistrationSnapshot const&);

template<>
WEBCOMMON_API ErrorOr<Web::HTML::ServiceWorkerRegistrationSnapshot> decode(Decoder&);

template<>
WEBCOMMON_API ErrorOr<void> encode(Encoder&, Web::HTML::WorkerAgentStartRequest const&);

template<>
WEBCOMMON_API ErrorOr<Web::HTML::WorkerAgentStartRequest> decode(Decoder&);

}
