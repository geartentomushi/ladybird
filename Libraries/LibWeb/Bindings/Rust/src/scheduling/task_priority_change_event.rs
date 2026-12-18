/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::ffi::c_void;
use core::ptr::NonNull;

use ak::Utf16String;
use libjs_rust::api::{Gc, Realm, Trace, Vm};

use crate::bindings::WebIdlResult;
use crate::bindings::event_target::CppEvent;
use crate::bindings::interface::{Ref, Wrappable, allocate};
use crate::bindings::world::BrandedCallContext;
use crate::dom::event::EventInit;

use super::scheduler::TaskPriority;

pub(crate) struct TaskPriorityChangeEventInit {
    pub(crate) parent: EventInit,
    pub(crate) previous_priority: TaskPriority,
}

#[derive(Trace)]
pub(crate) struct TaskPriorityChangeEvent {
    event: CppEvent,
    previous_priority: TaskPriority,
}

impl Wrappable for TaskPriorityChangeEvent {
    fn cpp_parent(&self) -> Option<NonNull<c_void>> {
        self.event.as_cpp_parent()
    }
}

impl TaskPriorityChangeEvent {
    fn create(vm: &Vm, realm: Gc<Realm>, name: &Utf16String, init: TaskPriorityChangeEventInit) -> Ref<Self> {
        let event = CppEvent::create_for_owner(
            realm,
            name,
            init.parent.bubbles,
            init.parent.cancelable,
            init.parent.composed,
        );
        let event = allocate(vm, |_| Self {
            event,
            previous_priority: init.previous_priority,
        });
        event.event.set_owner(event);
        event
    }

    pub(crate) fn construct(
        cx: &BrandedCallContext<'_>,
        name: Utf16String,
        init: TaskPriorityChangeEventInit,
    ) -> WebIdlResult<Ref<Self>> {
        Ok(Self::create(cx.vm(), cx.realm(), &name, init))
    }

    pub(crate) fn create_trusted(vm: &Vm, realm: Gc<Realm>, previous_priority: TaskPriority) -> Ref<Self> {
        let event = Self::create(
            vm,
            realm,
            &Utf16String::from_ascii(b"prioritychange"),
            TaskPriorityChangeEventInit {
                parent: EventInit {
                    bubbles: false,
                    cancelable: false,
                    composed: false,
                },
                previous_priority,
            },
        );
        event.event.set_is_trusted(true);
        event
    }

    pub(crate) fn event(&self) -> &CppEvent {
        &self.event
    }

    pub(crate) fn previous_priority(&self, _: &BrandedCallContext<'_>) -> WebIdlResult<TaskPriority> {
        Ok(self.previous_priority)
    }
}
