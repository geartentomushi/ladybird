/*
 * Copyright (c) 2024, Tim Ledbetter <tim.ledbetter@ladybird.org>
 * Copyright (c) 2024, Jamie Mansfield <jmansfield@cadixdev.org>
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibGC/Ptr.h>
#include <LibWeb/Bindings/RustInterface.h>
#include <LibWeb/Bindings/ServiceWorkerContainer.h>
#include <LibWeb/Forward.h>

namespace Web::ServiceWorker {

// https://w3c.github.io/ServiceWorker/#serviceworkercontainer-interface
class Registration;

// ServiceWorkerContainer is implemented in Bindings/Rust/src/service_worker/service_worker_container.rs.
class ServiceWorkerContainer final : public Bindings::RustInterfaceCell {
    WEB_RUST_INTERFACE(ServiceWorkerContainer, service_worker_container)

public:
    // A new ServiceWorkerContainer whose service worker client is the environment settings object.
    [[nodiscard]] static GC::Ref<ServiceWorkerContainer> create(HTML::EnvironmentSettingsObject&);
    static void resolve_ready_promises_after_activation(HTML::EventLoop&);
    void refresh_ready();
    static void change_controller(HTML::EnvironmentSettingsObject&, Registration&, ServiceWorkerRecord&);
    void start_messages();
    void enqueue_message(ServiceWorkerRecord&, URL::Origin const&, HTML::SerializedTransferRecord);
    bool dispatch_event(GC::Ref<DOM::Event>);
};

}
