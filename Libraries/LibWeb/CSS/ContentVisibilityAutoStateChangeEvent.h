/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/Utf16FlyString.h>
#include <LibGC/Ptr.h>
#include <LibWeb/DOM/Event.h>
#include <LibWeb/Forward.h>

namespace Web::CSS {

// The Event of a new trusted ContentVisibilityAutoStateChangeEvent in the realm, for the implementation to fire.
GC::Ref<DOM::Event> create_content_visibility_auto_state_change_event(HTML::EnvironmentSettingsObject&, Utf16FlyString const& type, DOM::EventInit const&, bool skipped);

}
