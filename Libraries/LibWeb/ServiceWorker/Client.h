/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/Bindings/Wrappable.h>
#include <LibWeb/WebIDL/ExceptionOr.h>
#include <LibWebCommon/Bindings/Client.h>
#include <LibWebCommon/Bindings/Document.h>
#include <LibWebCommon/HTML/Scripting/EnvironmentId.h>

namespace Web::Bindings {

struct StructuredSerializeOptions;

}

namespace Web::ServiceWorker {

struct ClientSnapshot {
    HTML::EnvironmentId id;
    String url;
    Bindings::ClientType type;
    Bindings::FrameType frame_type;
    Bindings::DocumentVisibilityState visibility_state { Bindings::DocumentVisibilityState::Hidden };
    bool focused { false };
    Vector<Utf16String> ancestor_origins {};

    static Optional<ClientSnapshot> from_environment(HTML::EnvironmentSettingsObject&);
};

// https://w3c.github.io/ServiceWorker/#client-interface
class Client : public Bindings::GCAllocatedWrappable {
    WEB_WRAPPABLE(Client, Bindings::GCAllocatedWrappable);
    GC_DECLARE_ALLOCATOR(Client);

public:
    static GC::Ref<Client> create(ServiceWorkerGlobalScope&, ClientSnapshot);
    virtual ~Client() override;

    String const& url() const { return m_snapshot.url; }
    Utf16String id() const;
    Bindings::ClientType type() const { return m_snapshot.type; }
    Bindings::FrameType frame_type() const { return m_snapshot.frame_type; }

    WebIDL::ExceptionOr<void> post_message(JS::VM&, JS::Value, GC::RootVector<GC::Ref<JS::Object>> const&);
    WebIDL::ExceptionOr<void> post_message(JS::VM&, JS::Value, Bindings::StructuredSerializeOptions const&);

protected:
    Client(ServiceWorkerGlobalScope&, ClientSnapshot);
    ClientSnapshot const& snapshot() const { return m_snapshot; }
    virtual void visit_edges(GC::Cell::Visitor&) override;

private:
    GC::Ref<ServiceWorkerGlobalScope> m_global_scope;
    ClientSnapshot m_snapshot;
};

}
