/*
 * Copyright (c) 2022, Andreas Kling <andreas@ladybird.org>
 * Copyright (c) 2024, Jamie Mansfield <jmansfield@cadixdev.org>
 * Copyright (c) 2026, Sam Atkins <sam@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Root.h>
#include <LibJS/HostClassBuilder.h>
#include <LibJS/Runtime/Realm.h>
#include <LibURL/RustIntegration.h>
#include <LibWeb/Bindings/WrapperWorld.h>
#include <LibWeb/DOM/Event.h>
#include <LibWeb/HTML/MessageEvent.h>
#include <LibWeb/HTML/MessagePort.h>
#include <LibWeb/ServiceWorker/ServiceWorker.h>

namespace Web::HTML {

extern "C" {
// Defined in Bindings/Rust/src/html/exports.rs.
DOM::Event* web_rust_html_create_message_event(JSVM*, void* realm, FlatPtr type, JSValue data, MessagePort* const* ports, size_t count, MessagePort* source, JSValue service_worker_source, URL::FFI::FfiOrigin const* origin);
DOM::Event* web_rust_html_create_message_event_for_create_event(JSVM*, void* realm);
}

GC::Ref<DOM::Event> create_message_event(JS::Realm& realm, Utf16FlyString const& type, MessageEventInit const& event_init, Optional<URL::Origin> const& origin)
{
    GC::RootVector<MessagePort*> ports;
    ports.ensure_capacity(event_init.ports.size());
    for (auto const& port : event_init.ports)
        ports.unchecked_append(port.ptr());

    GC::Root<JS::HostObject> service_worker_source;
    if (event_init.service_worker_source)
        service_worker_source = GC::make_root(Bindings::wrap(Bindings::host_defined_wrapper_world(realm), realm, event_init.service_worker_source));

    auto create = [&](URL::FFI::FfiOrigin const* ffi_origin) {
        auto source = service_worker_source ? JS::Value(service_worker_source.ptr()) : JS::js_null();
        return web_rust_html_create_message_event(JS::HostABI::vm_to_abi(realm.vm()), &realm, type.raw_identity(), JS::HostABI::value_to_abi(event_init.data), ports.data(), ports.size(), event_init.source.ptr(), JS::HostABI::value_to_abi(source), ffi_origin);
    };
    if (!origin.has_value())
        return *create(nullptr);

    DOM::Event* event = nullptr;
    URL::RustIntegration::lend_origin_to_ffi(*origin, [&](URL::FFI::FfiOrigin const& ffi_origin) {
        event = create(&ffi_origin);
    });
    return *event;
}

GC::Ref<DOM::Event> create_message_event(JS::Realm& realm)
{
    return *web_rust_html_create_message_event_for_create_event(JS::HostABI::vm_to_abi(realm.vm()), &realm);
}

}
