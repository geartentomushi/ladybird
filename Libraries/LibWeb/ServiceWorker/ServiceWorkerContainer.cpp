/*
 * Copyright (c) 2024, Tim Ledbetter <tim.ledbetter@ladybird.org>
 * Copyright (c) 2024, Jamie Mansfield <jmansfield@cadixdev.org>
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibURL/RustIntegration.h>
#include <LibWeb/DOM/Event.h>
#include <LibWeb/DOM/EventTarget.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/EventNames.h>
#include <LibWeb/HTML/Navigator.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Window.h>
#include <LibWeb/HTML/WorkerGlobalScope.h>
#include <LibWeb/HTML/WorkerNavigator.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/ServiceWorker/Job.h>
#include <LibWeb/ServiceWorker/Registration.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/ServiceWorker/ServiceWorkerContainer.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRecord.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRegistration.h>
#include <LibWeb/WebIDL/Promise.h>
#include <LibWebCommon/HTML/SerializationRecords.h>

namespace Web::ServiceWorker {

extern "C" {
// Declared in Bindings/Rust/src/service_worker/service_worker_container.rs.
ServiceWorkerContainer* web_rust_service_worker_container_create(HTML::EnvironmentSettingsObject*);
DOM::EventTarget* web_rust_service_worker_container_event_target(ServiceWorkerContainer*);
HTML::EnvironmentSettingsObject* web_rust_service_worker_container_client(ServiceWorkerContainer*);
void web_rust_service_worker_container_refresh_ready(ServiceWorkerContainer*);
void web_rust_service_worker_container_start_messages(ServiceWorkerContainer*);
void web_rust_service_worker_container_enqueue_message(ServiceWorkerContainer*, ServiceWorker*, URL::FFI::FfiOrigin const*, HTML::SerializedTransferRecord*);
ServiceWorker* web_service_worker_container_controller(HTML::EnvironmentSettingsObject*);
bool web_service_worker_container_client_discarded(HTML::EnvironmentSettingsObject*);

ServiceWorkerRegistration* web_service_worker_match_registration_object(URL::FFI::FfiOrigin const*, URL::FFI::RustUrl const*, WebIDL::Promise*, bool require_active_worker);
void web_service_worker_for_each_registration_object(URL::FFI::FfiOrigin const*, WebIDL::Promise*, void* registration_objects, void (*on_registration_object)(void*, ServiceWorkerRegistration*));
void web_service_worker_schedule_register_job(URL::FFI::FfiOrigin const*, URL::FFI::RustUrl const* scope_url, URL::FFI::RustUrl const* script_url, WebIDL::Promise*, HTML::EnvironmentSettingsObject* client, URL::FFI::RustUrl const* referrer, Bindings::WorkerType, Bindings::ServiceWorkerUpdateViaCache);
}

GC::Ref<ServiceWorkerContainer> ServiceWorkerContainer::create(HTML::EnvironmentSettingsObject& service_worker_client)
{
    return *web_rust_service_worker_container_create(&service_worker_client);
}

static GC::Ptr<ServiceWorkerContainer> container_for_client(HTML::EnvironmentSettingsObject& client)
{
    if (auto* window = Bindings::window_from_global_object(client.global_object()))
        return window->navigator()->service_worker();
    if (auto* worker = Bindings::worker_global_scope_from_global_object(client.global_object()))
        return worker->navigator()->service_worker(client);
    return nullptr;
}

void ServiceWorkerContainer::resolve_ready_promises_after_activation(HTML::EventLoop& event_loop)
{
    event_loop.for_each_related_environment_settings_object([](auto& client) {
        if (!client.discarded()) {
            if (auto container = container_for_client(client))
                container->refresh_ready();
        }
    });
}

void ServiceWorkerContainer::refresh_ready()
{
    web_rust_service_worker_container_refresh_ready(this);
}

void ServiceWorkerContainer::change_controller(HTML::EnvironmentSettingsObject& client, Registration& registration, ServiceWorkerRecord& worker)
{
    if (client.active_service_worker() == &worker)
        return;
    client.set_active_service_worker(registration, worker);
    HTML::queue_global_task(HTML::Task::Source::DOMManipulation, client.global_object(), GC::create_function(GC::Heap::the(), GC::captures(client), [](auto& client) {
        if (client.discarded())
            return;
        if (auto container = container_for_client(client)) {
            auto event = DOM::Event::create(HTML::EventNames::controllerchange, HighResolutionTime::current_high_resolution_time(client));
            event->set_is_trusted(true);
            container->dispatch_event(event);
        }
    }));
}

void ServiceWorkerContainer::start_messages()
{
    web_rust_service_worker_container_start_messages(this);
}

void ServiceWorkerContainer::enqueue_message(ServiceWorkerRecord& worker, URL::Origin const& origin, HTML::SerializedTransferRecord message)
{
    // The source wrapper belongs to the receiving client.
    auto source = web_rust_service_worker_container_client(this)->get_service_worker_object(&worker);
    URL::RustIntegration::lend_origin_to_ffi(origin, [&](auto const& ffi_origin) {
        web_rust_service_worker_container_enqueue_message(this, source.ptr(), &ffi_origin, &message);
    });
}

bool ServiceWorkerContainer::dispatch_event(GC::Ref<DOM::Event> event)
{
    return web_rust_service_worker_container_event_target(this)->dispatch_event(event);
}

ServiceWorker* web_service_worker_container_controller(HTML::EnvironmentSettingsObject* client)
{
    if (auto* worker = client->active_service_worker(); worker && client->origin().is_same_origin(worker->script_url.origin()))
        return client->get_service_worker_object(worker).ptr();
    return nullptr;
}

bool web_service_worker_container_client_discarded(HTML::EnvironmentSettingsObject* client)
{
    return client->discarded();
}

static URL::URL url_from_rust(URL::FFI::RustUrl const& rust_url)
{
    URL::URL url;
    url.set_from_rust(rust_url);
    return url;
}

ServiceWorkerRegistration* web_service_worker_match_registration_object(URL::FFI::FfiOrigin const* storage_key_origin, URL::FFI::RustUrl const* url, WebIDL::Promise* promise, bool require_active_worker)
{
    StorageAPI::StorageKey const storage_key { URL::RustIntegration::origin_from_ffi(*storage_key_origin) };
    auto registration = Registration::match(storage_key, url_from_rust(*url));
    if (!registration.has_value() || (require_active_worker && !registration->active_worker()))
        return nullptr;
    return HTML::relevant_settings_object(promise->promise()).get_service_worker_registration_object(*registration).ptr();
}

void web_service_worker_for_each_registration_object(URL::FFI::FfiOrigin const* storage_key_origin, WebIDL::Promise* promise, void* registration_objects, void (*on_registration_object)(void*, ServiceWorkerRegistration*))
{
    StorageAPI::StorageKey const storage_key { URL::RustIntegration::origin_from_ffi(*storage_key_origin) };
    for (auto const* registration : Registration::for_storage_key(storage_key))
        on_registration_object(registration_objects, HTML::relevant_settings_object(promise->promise()).get_service_worker_registration_object(*registration).ptr());
}

void web_service_worker_schedule_register_job(URL::FFI::FfiOrigin const* storage_key_origin, URL::FFI::RustUrl const* scope_url, URL::FFI::RustUrl const* script_url, WebIDL::Promise* promise, HTML::EnvironmentSettingsObject* client, URL::FFI::RustUrl const* referrer, Bindings::WorkerType worker_type, Bindings::ServiceWorkerUpdateViaCache update_via_cache)
{
    StorageAPI::StorageKey const storage_key { URL::RustIntegration::origin_from_ffi(*storage_key_origin) };
    auto job = Job::create(Job::Type::Register, storage_key, url_from_rust(*scope_url), url_from_rust(*script_url), promise, client);
    job->worker_type = worker_type;
    job->update_via_cache = update_via_cache;
    job->referrer = url_from_rust(*referrer);
    schedule_job(job);
}

}
