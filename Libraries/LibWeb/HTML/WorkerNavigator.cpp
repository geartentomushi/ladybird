/*
 * Copyright (c) 2022, Andreas Kling <andreas@ladybird.org>
 * Copyright (c) 2024, Jamie Mansfield <jmansfield@cadixdev.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/HTML/WorkerGlobalScope.h>
#include <LibWeb/HTML/WorkerNavigator.h>
#include <LibWeb/ServiceWorker/ServiceWorkerContainer.h>

namespace Web::HTML {

extern "C" {
// Defined in Bindings/Rust/src/html/worker_navigator.rs.
void* web_rust_worker_navigator_create(WorkerGlobalScope*);
ServiceWorker::ServiceWorkerContainer* web_rust_worker_navigator_service_worker(WorkerNavigator*, EnvironmentSettingsObject*);
}

GC::Ref<WorkerNavigator> WorkerNavigator::create(WorkerGlobalScope& global_scope)
{
    return *static_cast<WorkerNavigator*>(web_rust_worker_navigator_create(&global_scope));
}

GC::Ref<ServiceWorker::ServiceWorkerContainer> WorkerNavigator::service_worker(EnvironmentSettingsObject& settings)
{
    return *web_rust_worker_navigator_service_worker(this, &settings);
}

}
