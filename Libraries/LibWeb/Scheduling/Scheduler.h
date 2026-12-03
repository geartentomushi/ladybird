/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibJS/HostClassBuilder.h>
#include <LibJS/Runtime/Realm.h>
#include <LibJS/Runtime/VM.h>
#include <LibWeb/Bindings/RustInterface.h>
#include <LibWeb/Bindings/Scheduler.h>

namespace Web::Scheduling {

extern "C" void* web_rust_scheduler_create(JSVM*, void* realm);

class Scheduler final : public Bindings::RustInterfaceCell {
    WEB_RUST_INTERFACE(Scheduler, scheduler)

public:
    static GC::Ref<Scheduler> create(JS::Realm& realm)
    {
        return *static_cast<Scheduler*>(web_rust_scheduler_create(JS::HostABI::vm_to_abi(realm.vm()), &realm));
    }
};

}
