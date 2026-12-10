/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/ServiceWorker/Clients.h>
#include <LibWeb/ServiceWorker/ServiceWorkerGlobalScope.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::ServiceWorker {

GC_DEFINE_ALLOCATOR(Clients);

GC::Ref<Clients> Clients::create(ServiceWorkerGlobalScope& global_scope)
{
    return GC::Heap::the().allocate<Clients>(global_scope);
}

Clients::Clients(ServiceWorkerGlobalScope& global_scope)
    : m_global_scope(global_scope)
{
}

Clients::~Clients() = default;

void Clients::visit_edges(GC::Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_global_scope);
}

void Clients::get(Utf16String const& id, GC::Ref<WebIDL::Promise> promise)
{
    m_global_scope->query_clients(id, Bindings::ClientType::All, true, promise);
}

void Clients::match_all(Bindings::ClientQueryOptions const& options, GC::Ref<WebIDL::Promise> promise)
{
    m_global_scope->query_clients({}, options.type, options.include_uncontrolled, promise);
}

// https://w3c.github.io/ServiceWorker/#clients-claim
GC::Ref<WebIDL::Promise> Clients::claim()
{
    auto& settings = HTML::relevant_settings_object(*m_global_scope);

    // 1. If the service worker is not an active worker, return a promise rejected with an "InvalidStateError" DOMException.
    if (!m_global_scope->is_active_worker())
        return WebIDL::create_rejected_promise_for(settings, WebIDL::InvalidStateError::create("claim() can only be called by an active service worker"_utf16));

    // 2. Let promise be a new promise.
    // 3. Run the following substeps in parallel:
    //     1. For each service worker client client whose origin is the same as the service worker's origin:
    //         ...
    //         6. If client's active service worker is not the service worker, then:
    //             1. Invoke Handle Service Worker Client Unload with client as the argument.
    //             2. Set client's active service worker to service worker.
    //             3. Invoke Notify Controller Change algorithm with client as the argument.
    //     2. Resolve promise with undefined.
    // 4. Return promise.
    return m_global_scope->claim_clients();
}

}
