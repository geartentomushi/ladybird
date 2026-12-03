/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/Bindings/RustInterface.h>
#include <LibWeb/Bindings/Scheduler.h>

namespace Web::Scheduling {

class Scheduler final : public Bindings::RustInterfaceCell {
    WEB_RUST_INTERFACE(Scheduler, scheduler)
};

}
