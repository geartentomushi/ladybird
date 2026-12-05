/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibJS/Runtime/VM.h>
#include <LibWeb/Bindings/MessagePort.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/HTML/DedicatedWorkerGlobalScope.h>
#include <LibWeb/HTML/LocalNavigable.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/SharedWorkerGlobalScope.h>
#include <LibWeb/HTML/StructuredSerialize.h>
#include <LibWeb/HTML/Window.h>
#include <LibWeb/ServiceWorker/Client.h>
#include <LibWeb/ServiceWorker/ServiceWorkerGlobalScope.h>
#include <LibWeb/ServiceWorker/WindowClient.h>

namespace Web::ServiceWorker {

GC_DEFINE_ALLOCATOR(Client);
GC_DEFINE_ALLOCATOR(WindowClient);

Optional<ClientSnapshot> ClientSnapshot::from_environment(HTML::EnvironmentSettingsObject& settings)
{
    ClientSnapshot snapshot { settings.id, settings.creation_url.serialize(), Bindings::ClientType::Window, Bindings::FrameType::None };
    if (auto* window = HTML::window_from_global_object(settings.global_object())) {
        auto& document = window->associated_document();
        auto navigable = document.navigable();
        if (!navigable)
            return {};
        if (navigable->parent())
            snapshot.frame_type = Bindings::FrameType::Nested;
        else if (navigable->active_browsing_context_is_auxiliary())
            snapshot.frame_type = Bindings::FrameType::Auxiliary;
        else
            snapshot.frame_type = Bindings::FrameType::TopLevel;
        snapshot.visibility_state = document.visibility_state();
        snapshot.focused = document.has_focus();
        if (auto const& origins = document.internal_ancestor_origin_objects_list(); origins.has_value()) {
            for (auto const& origin : *origins)
                snapshot.ancestor_origins.append(Utf16String::from_utf8(origin.serialize()));
        }
    } else if (Bindings::impl_from<HTML::DedicatedWorkerGlobalScope>(&settings.global_object())) {
        snapshot.type = Bindings::ClientType::Worker;
    } else if (Bindings::impl_from<HTML::SharedWorkerGlobalScope>(&settings.global_object())) {
        snapshot.type = Bindings::ClientType::Sharedworker;
    } else {
        return {};
    }

    return snapshot;
}

GC::Ref<Client> Client::create(ServiceWorkerGlobalScope& scope, ClientSnapshot snapshot)
{
    if (snapshot.type == Bindings::ClientType::Window)
        return WindowClient::create(scope, move(snapshot));
    return GC::Heap::the().allocate<Client>(scope, move(snapshot));
}

GC::Ref<WindowClient> WindowClient::create(ServiceWorkerGlobalScope& scope, ClientSnapshot snapshot)
{
    return GC::Heap::the().allocate<WindowClient>(scope, move(snapshot));
}

WindowClient::WindowClient(ServiceWorkerGlobalScope& scope, ClientSnapshot snapshot)
    : Client(scope, move(snapshot))
{
}

WindowClient::~WindowClient() = default;

Client::Client(ServiceWorkerGlobalScope& scope, ClientSnapshot snapshot)
    : m_global_scope(scope)
    , m_snapshot(move(snapshot))
{
}

Client::~Client() = default;

void Client::visit_edges(GC::Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_global_scope);
}

Utf16String Client::id() const
{
    return Utf16String::from_utf8(m_snapshot.id.to_string());
}

// https://w3c.github.io/ServiceWorker/#dom-client-postmessage-message-transfer
WebIDL::ExceptionOr<void> Client::post_message(JS::VM& vm, JS::Value message, GC::RootVector<GC::Ref<JS::Object>> const& transfer)
{
    auto serialized = TRY(HTML::structured_serialize_with_transfer(*vm.current_realm(), message, transfer.span()));
    m_global_scope->post_message_to_client(m_snapshot.id, move(serialized));
    return {};
}

// https://w3c.github.io/ServiceWorker/#dom-client-postmessage-message-options
WebIDL::ExceptionOr<void> Client::post_message(JS::VM& vm, JS::Value message, Bindings::StructuredSerializeOptions const& options)
{
    return post_message(vm, message, options.transfer);
}

}
