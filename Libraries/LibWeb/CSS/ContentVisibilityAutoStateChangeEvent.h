/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/Utf16FlyString.h>
#include <LibGC/Ptr.h>
#include <LibJS/Forward.h>
#include <LibWeb/DOM/Event.h>

namespace Web::CSS {

// The Event of a new trusted ContentVisibilityAutoStateChangeEvent in the realm, for the implementation to fire.
GC::Ref<DOM::Event> create_content_visibility_auto_state_change_event(JS::Realm&, Utf16FlyString const& type, DOM::EventInit const&, bool skipped);

}
