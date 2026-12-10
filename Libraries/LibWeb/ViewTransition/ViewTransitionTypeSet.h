/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/Bindings/RustInterface.h>
#include <LibWeb/Bindings/ViewTransitionTypeSet.h>
#include <LibWeb/Forward.h>

namespace Web::ViewTransition {

// https://drafts.csswg.org/css-view-transitions-2/#viewtransitiontypeset
class ViewTransitionTypeSet final : public Bindings::RustInterfaceCell {
    WEB_RUST_INTERFACE(ViewTransitionTypeSet, view_transition_type_set)

public:
    [[nodiscard]] static GC::Ref<ViewTransitionTypeSet> create(DOM::Document&);
};

}
