/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/DOM/Document.h>
#include <LibWeb/ViewTransition/ViewTransitionTypeSet.h>

namespace Web::ViewTransition {

extern "C" ViewTransitionTypeSet* web_rust_view_transition_type_set_create(DOM::Document*);

GC::Ref<ViewTransitionTypeSet> ViewTransitionTypeSet::create(DOM::Document& document)
{
    return *web_rust_view_transition_type_set_create(&document);
}

}
