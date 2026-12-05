/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/ServiceWorker/Client.h>

namespace Web::ServiceWorker {

class WindowClient final : public Client {
    WEB_WRAPPABLE(WindowClient, Client);
    GC_DECLARE_ALLOCATOR(WindowClient);

public:
    static GC::Ref<WindowClient> create(ServiceWorkerGlobalScope&, ClientSnapshot);
    virtual ~WindowClient() override;

    Bindings::DocumentVisibilityState visibility_state() const { return snapshot().visibility_state; }
    bool focused() const { return snapshot().focused; }
    Vector<Utf16String> const& ancestor_origins() const { return snapshot().ancestor_origins; }

private:
    WindowClient(ServiceWorkerGlobalScope&, ClientSnapshot);
};

}
