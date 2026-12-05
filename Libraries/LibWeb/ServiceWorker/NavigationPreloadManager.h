/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/Bindings/Wrappable.h>
#include <LibWeb/ServiceWorker/Registration.h>
#include <LibWeb/WebIDL/Promise.h>

namespace Web::ServiceWorker {

class NavigationPreloadManager final : public Bindings::GCAllocatedWrappable {
    WEB_WRAPPABLE(NavigationPreloadManager, Bindings::GCAllocatedWrappable);
    GC_DECLARE_ALLOCATOR(NavigationPreloadManager);

public:
    static GC::Ref<NavigationPreloadManager> create(Registration const&);
    virtual ~NavigationPreloadManager() override;

    void enable(GC::Ref<WebIDL::Promise>);
    void disable(GC::Ref<WebIDL::Promise>);
    void set_header_value(String const&, GC::Ref<WebIDL::Promise>);
    void get_state(GC::Ref<WebIDL::Promise>);

private:
    explicit NavigationPreloadManager(Registration const&);
    void set_enabled(bool, GC::Ref<WebIDL::Promise>);
    bool check_active_worker(GC::Ref<WebIDL::Promise>) const;

    NonnullRefPtr<Registration const> m_registration;
};

}
