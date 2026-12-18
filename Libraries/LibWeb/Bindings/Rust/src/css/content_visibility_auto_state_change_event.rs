/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

//! ContentVisibilityAutoStateChangeEvent, https://drafts.csswg.org/css-contain-2/#content-visibility-auto-state-change

use core::ffi::c_void;
use core::ptr::NonNull;

use ak::Utf16String;
use libjs_rust::api::{Gc, Realm, Trace, Vm};

use crate::bindings::WebIdlResult;
use crate::bindings::cpp_cell::{LentCppCell, cpp_class};
use crate::bindings::environment_settings_object::CppEnvironmentSettingsObject;
use crate::bindings::event_target::CppEvent;
use crate::bindings::interface::{Ref, Wrappable, allocate};
use crate::bindings::lent_string::LentUtf16FlyString;
use crate::bindings::world::BrandedCallContext;
use crate::dom::event::EventInit;

/// The dictionary ContentVisibilityAutoStateChangeEventInit of CSS/ContentVisibilityAutoStateChangeEvent.idl.
pub(crate) struct ContentVisibilityAutoStateChangeEventInit {
    pub(crate) parent: EventInit,
    pub(crate) skipped: bool,
}

// https://drafts.csswg.org/css-contain-2/#content-visibility-auto-state-change
#[derive(Trace)]
pub(crate) struct ContentVisibilityAutoStateChangeEvent {
    event: CppEvent,
    skipped: bool,
}

impl Wrappable for ContentVisibilityAutoStateChangeEvent {
    fn cpp_parent(&self) -> Option<NonNull<c_void>> {
        self.event.as_cpp_parent()
    }
}

impl ContentVisibilityAutoStateChangeEvent {
    fn create(
        vm: &Vm,
        realm: Gc<Realm>,
        event_name: &Utf16String,
        event_init: &EventInit,
        skipped: bool,
    ) -> Ref<ContentVisibilityAutoStateChangeEvent> {
        let event = CppEvent::create_for_owner(
            realm,
            event_name,
            event_init.bubbles,
            event_init.cancelable,
            event_init.composed,
        );
        let object = allocate(vm, |_| ContentVisibilityAutoStateChangeEvent { event, skipped });
        object.event.set_owner(object);
        object
    }

    pub(crate) fn construct(
        cx: &BrandedCallContext<'_>,
        r#type: Utf16String,
        event_init_dict: ContentVisibilityAutoStateChangeEventInit,
    ) -> WebIdlResult<Ref<ContentVisibilityAutoStateChangeEvent>> {
        Ok(Self::create(
            cx.vm(),
            cx.realm(),
            &r#type,
            &event_init_dict.parent,
            event_init_dict.skipped,
        ))
    }

    pub(crate) fn event(&self) -> &CppEvent {
        &self.event
    }

    // https://drafts.csswg.org/css-contain-2/#dom-contentvisibilityautostatechangeevent-skipped
    pub(crate) fn skipped(&self, _: &BrandedCallContext<'_>) -> WebIdlResult<bool> {
        Ok(self.skipped)
    }
}

/// The Event of a new trusted ContentVisibilityAutoStateChangeEvent in the realm, for the implementation to fire.
#[unsafe(no_mangle)]
pub extern "C" fn web_rust_content_visibility_auto_state_change_event_create(
    settings: &LentCppCell<cpp_class::EnvironmentSettingsObject>,
    r#type: LentUtf16FlyString<'_>,
    bubbles: bool,
    cancelable: bool,
    composed: bool,
    skipped: bool,
) -> *mut c_void {
    let event_init = EventInit {
        bubbles,
        cancelable,
        composed,
    };
    let r#type: Utf16String = r#type.to_utf16_fly_string().into();
    let realm = CppEnvironmentSettingsObject::from_lent(settings).realm();
    let event =
        ContentVisibilityAutoStateChangeEvent::create(Vm::of_this_thread(), realm, &r#type, &event_init, skipped);
    event.event().as_ptr()
}
