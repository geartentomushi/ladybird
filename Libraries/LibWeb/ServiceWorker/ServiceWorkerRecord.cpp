/*
 * Copyright (c) 2024, Andrew Kaster <andrew@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/HTML/MessagePort.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>

namespace Web::ServiceWorker {

ServiceWorkerRecord::ServiceWorkerRecord() = default;

ServiceWorkerRecord::~ServiceWorkerRecord() = default;

// https://w3c.github.io/ServiceWorker/#run-service-worker-algorithm
void ServiceWorkerRecord::run_if_needed(HTML::EnvironmentSettingsObject& client)
{
    if ((agent && agent->dedicated_worker_thread_link()) || !registration_snapshot.has_value()
        || state == ServiceWorkerState::Redundant || client.discarded())
        return;

    if (!registration_snapshot->script_resources.contains([&](auto const& resource) { return resource.request_url == script_url; }))
        return;

    // FIXME: Run in an agent owned by the user agent rather than by the client.
    HTML::WorkerOptions options {};
    options.type = worker_type;
    auto worker_object = client.get_service_worker_object(this);
    auto outside_port = HTML::MessagePort::create(client);
    auto snapshot = *registration_snapshot;
    snapshot.initially_active = state == ServiceWorkerState::Activated;
    agent = HTML::WorkerAgentParent::create(script_url, options, false, outside_port, client, worker_object->event_target(), HTML::AgentType::ServiceWorker, move(snapshot), worker_object);
}

}
