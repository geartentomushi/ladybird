/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use libjs_rust::api::Trace;

use crate::bindings::WebIdlResult;
use crate::bindings::interface::{Inherits, Ref, Wrappable, allocate};
use crate::bindings::world::BrandedCallContext;
use crate::dom::abort_controller::AbortController;
use crate::dom::abort_signal::AnyAbortSignal;

use super::scheduler::TaskPriority;
use super::task_signal::TaskSignal;

pub(crate) struct TaskControllerInit {
    pub(crate) priority: TaskPriority,
}

#[derive(Trace)]
pub(crate) struct TaskController {
    controller: AbortController,
}

impl Wrappable for TaskController {}

impl Inherits<AbortController> for TaskController {
    fn parent(&self) -> &AbortController {
        &self.controller
    }
}

impl TaskController {
    // https://wicg.github.io/scheduling-apis/#dom-taskcontroller-taskcontroller
    pub(crate) fn construct(cx: &BrandedCallContext<'_>, init: TaskControllerInit) -> WebIdlResult<Ref<Self>> {
        // 1. Let signal be a new TaskSignal object.
        // 2. Set signal’s priority to init["priority"].
        let signal = TaskSignal::create(cx.vm(), cx.realm(), init.priority);

        // 3. Set this’s signal to signal.
        Ok(allocate(cx.vm(), |_| Self {
            controller: AbortController::new(AnyAbortSignal::TaskSignal(signal)),
        }))
    }

    // https://wicg.github.io/scheduling-apis/#dom-taskcontroller-setpriority
    pub(crate) fn set_priority(&self, cx: &BrandedCallContext<'_>, priority: TaskPriority) -> WebIdlResult<()> {
        let AnyAbortSignal::TaskSignal(signal) = self.controller.get_signal(cx)? else {
            unreachable!("a TaskController always owns a TaskSignal");
        };
        signal.signal_priority_change(cx.vm(), priority)
    }
}
