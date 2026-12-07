/*
 * Copyright (c) 2024, Tim Ledbetter <tim.ledbetter@ladybird.org>
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/DOM/Event.h>
#include <LibWeb/DOM/EventTarget.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/ServiceWorker/Job.h>
#include <LibWeb/ServiceWorker/NavigationPreloadManager.h>
#include <LibWeb/ServiceWorker/Registration.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>
#include <LibWeb/ServiceWorker/ServiceWorkerRegistration.h>
#include <LibWeb/WebIDL/Promise.h>

namespace Web::ServiceWorker {

extern "C" {
// Declared in Bindings/Rust/src/service_worker/service_worker_registration.rs.
ServiceWorkerRegistration* web_rust_service_worker_registration_create(void* realm, Registration const*, ServiceWorker* installing, ServiceWorker* waiting, ServiceWorker* active);
void web_rust_service_worker_registration_set_worker(ServiceWorkerRegistration*, u8 slot, ServiceWorker*);
DOM::EventTarget* web_rust_service_worker_registration_event_target(ServiceWorkerRegistration*);

void web_service_worker_registration_unref(Registration const*);
FlatPtr web_service_worker_registration_scope_url(Registration const*);
Bindings::ServiceWorkerUpdateViaCache web_service_worker_registration_update_via_cache(Registration const*);
NavigationPreloadManager* web_service_worker_registration_create_navigation_preload(Registration const*);
void web_service_worker_registration_schedule_unregister(Registration const*, WebIDL::Promise*);
}

GC::Ref<ServiceWorkerRegistration> ServiceWorkerRegistration::create(HTML::EnvironmentSettingsObject& environment, Registration const& registration, GC::Ptr<ServiceWorker> installing, GC::Ptr<ServiceWorker> waiting, GC::Ptr<ServiceWorker> active)
{
    registration.ref();
    return *web_rust_service_worker_registration_create(&environment.realm(), &registration, installing.ptr(), waiting.ptr(), active.ptr());
}

void web_service_worker_registration_unref(Registration const* registration)
{
    registration->unref();
}

FlatPtr web_service_worker_registration_scope_url(Registration const* registration)
{
    return Utf16String::from_ascii_without_validation(registration->scope_url().serialize().bytes()).into_raw();
}

Bindings::ServiceWorkerUpdateViaCache web_service_worker_registration_update_via_cache(Registration const* registration)
{
    return registration->update_via_cache();
}

NavigationPreloadManager* web_service_worker_registration_create_navigation_preload(Registration const* registration)
{
    return NavigationPreloadManager::create(*registration).ptr();
}

void web_service_worker_registration_schedule_unregister(Registration const* registration, WebIDL::Promise* promise)
{
    auto& settings = HTML::relevant_settings_object(promise->promise());
    schedule_job(Job::create(Job::Type::Unregister, registration->storage_key(), registration->scope_url(), {}, promise, settings));
}

void ServiceWorkerRegistration::set_installing(GC::Ptr<ServiceWorker> worker)
{
    web_rust_service_worker_registration_set_worker(this, 0, worker.ptr());
}

void ServiceWorkerRegistration::set_waiting(GC::Ptr<ServiceWorker> worker)
{
    web_rust_service_worker_registration_set_worker(this, 1, worker.ptr());
}

void ServiceWorkerRegistration::set_active(GC::Ptr<ServiceWorker> worker)
{
    web_rust_service_worker_registration_set_worker(this, 2, worker.ptr());
}

bool ServiceWorkerRegistration::dispatch_event(GC::Ref<DOM::Event> event)
{
    return web_rust_service_worker_registration_event_target(this)->dispatch_event(event);
}

}
