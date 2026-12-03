/*
 * Copyright (c) 2024, Andrew Kaster <andrew@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/RefCounted.h>
#include <AK/WeakPtr.h>
#include <LibGC/Root.h>
#include <LibURL/URL.h>
#include <LibWeb/Bindings/ServiceWorker.h>
#include <LibWeb/Bindings/Worker.h>
#include <LibWeb/Forward.h>
#include <LibWebCommon/HTML/WorkerAgentTypes.h>

namespace Web::ServiceWorker {

class Registration;

// https://w3c.github.io/ServiceWorker/#dfn-service-worker
// This class corresponds to "service worker", not "ServiceWorker"
// FIXME: This should be owned and managed at the user agent level
// FIXME: A lot of the fields for this struct actually need to live in the Agent for the service worker
struct ServiceWorkerRecord : public RefCounted<ServiceWorkerRecord> {
    ServiceWorkerRecord();
    ~ServiceWorkerRecord();

    void run_if_needed(HTML::EnvironmentSettingsObject&);

    // https://w3c.github.io/ServiceWorker/#dfn-state
    // A service worker has an associated state, which is one of "parsed", "installing", "installed", "activating", "activated", and "redundant". It is initially "parsed".
    ServiceWorkerState state = ServiceWorkerState::Parsed;

    // https://w3c.github.io/ServiceWorker/#dfn-script-url
    // A service worker has an associated script url (a URL).
    URL::URL script_url;

    // https://w3c.github.io/ServiceWorker/#dfn-type
    // A service worker has an associated type which is either "classic" or "module". Unless stated otherwise, it is "classic".
    WorkerType worker_type = WorkerType::Classic;

    Optional<HTML::ServiceWorkerRegistrationSnapshot> registration_snapshot;
    WeakPtr<Registration> registration;

    // https://w3c.github.io/ServiceWorker/#dfn-classic-scripts-imported-flag
    // A service worker has an associated classic scripts imported flag. It is initially unset.
    bool classic_scripts_imported { false };

    // The agent the service worker runs in, while it is running.
    // FIXME: This should be owned by the user agent, not by the client that registered the service worker.
    GC::Root<HTML::WorkerAgentParent> agent;

    // https://w3c.github.io/ServiceWorker/#service-worker-has-no-pending-events
    // NB: Set while the activate event's extend lifetime promises are pending.
    bool has_pending_events() const { return activation_event_pending || pending_message_events > 0; }
    bool activation_event_pending { false };
    size_t pending_message_events { 0 };
    bool skip_waiting { false };

    // FIXME: A lot more fields after this...
};

}
