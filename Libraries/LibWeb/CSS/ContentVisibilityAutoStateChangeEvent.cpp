/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/CSS/ContentVisibilityAutoStateChangeEvent.h>

namespace Web::CSS {

extern "C" {
// Defined in Bindings/Rust/src/css/content_visibility_auto_state_change_event.rs.
DOM::Event* web_rust_content_visibility_auto_state_change_event_create(HTML::EnvironmentSettingsObject&, FlatPtr type, bool bubbles, bool cancelable, bool composed, bool skipped);
}

GC::Ref<DOM::Event> create_content_visibility_auto_state_change_event(HTML::EnvironmentSettingsObject& settings, Utf16FlyString const& type, DOM::EventInit const& event_init, bool skipped)
{
    return *web_rust_content_visibility_auto_state_change_event_create(settings, type.raw_identity(), event_init.bubbles, event_init.cancelable, event_init.composed, skipped);
}

}
