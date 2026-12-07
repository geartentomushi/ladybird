/*
 * Copyright (c) 2024, Andrew Kaster <andrew@ladybird.org>
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/OwnPtr.h>
#include <LibWeb/DOM/Event.h>
#include <LibWeb/DOM/EventTarget.h>
#include <LibWeb/HTML/DedicatedWorkerThreadLink.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/WorkerAgentParent.h>
#include <LibWeb/ServiceWorker/Client.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>
#include <LibWebCommon/HTML/SerializationRecords.h>

namespace Web::ServiceWorker {

extern "C" {
// Declared in Bindings/Rust/src/service_worker/service_worker.rs.
ServiceWorker* web_rust_service_worker_create(void* realm, HTML::EnvironmentSettingsObject*, ServiceWorkerRecord*, Bindings::ServiceWorkerState);
void web_rust_service_worker_set_state(ServiceWorker*, Bindings::ServiceWorkerState);
DOM::EventTarget* web_rust_service_worker_event_target(ServiceWorker*);
ServiceWorkerRecord* web_rust_service_worker_record(ServiceWorker*);

FlatPtr web_service_worker_record_script_url(ServiceWorkerRecord*);
void web_service_worker_record_unref(ServiceWorkerRecord*);
void web_service_worker_post_message(ServiceWorkerRecord*, HTML::EnvironmentSettingsObject*, HTML::SerializedTransferRecord*);
}

GC::Ref<ServiceWorker> ServiceWorker::create(HTML::EnvironmentSettingsObject& environment, ServiceWorkerRecord& service_worker)
{
    service_worker.ref();
    return *web_rust_service_worker_create(&environment.realm(), &environment, &service_worker, service_worker.state);
}

void ServiceWorker::set_service_worker_state(Bindings::ServiceWorkerState state)
{
    web_rust_service_worker_set_state(this, state);
}

bool ServiceWorker::dispatch_event(GC::Ref<DOM::Event> event)
{
    return event_target().dispatch_event(event);
}

DOM::EventTarget& ServiceWorker::event_target()
{
    return *web_rust_service_worker_event_target(this);
}

ServiceWorkerRecord* ServiceWorker::service_worker_record()
{
    return web_rust_service_worker_record(this);
}

void web_service_worker_record_unref(ServiceWorkerRecord* worker)
{
    worker->unref();
}

void web_service_worker_post_message(ServiceWorkerRecord* worker, HTML::EnvironmentSettingsObject* source, HTML::SerializedTransferRecord* record)
{
    auto owned_record = adopt_own(*record);
    if (worker->state == ServiceWorkerState::Activated)
        worker->run_if_needed(*source);
    if (auto& agent = worker->agent; agent && agent->dedicated_worker_thread_link()) {
        agent->service_worker_message_queued();
        agent->dedicated_worker_thread_link()->post_message_to_service_worker(ClientSnapshot::from_environment(*source), source->origin(), move(*owned_record));
    }
}

FlatPtr web_service_worker_record_script_url(ServiceWorkerRecord* service_worker)
{
    return Utf16String::from_ascii_without_validation(service_worker->script_url.serialize().bytes()).into_raw();
}

}
