/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::cell::Cell;
use core::ffi::c_void;
use core::ptr::NonNull;

use ak::Utf16String;
use libjs_rust::api::{EmbedderCell, Gc, GcRefCell, GcWeak, MarkedVec, Realm, Trace, Vm};

use crate::bindings::event_target::{CppEventTarget, EventListenerListChanged, GetTheParent};
use crate::bindings::interface::{Inherits, Ref, Wrappable, Wrapped, allocate};
use crate::bindings::world::BrandedCallContext;
use crate::bindings::{Exception, WebIdlResult};
use crate::dom::abort_signal::{AbortSignal, AnyAbortSignal};

use super::scheduler::TaskPriority;
use super::task_priority_change_event::TaskPriorityChangeEvent;

pub(crate) enum TaskPriorityOrTaskSignal {
    TaskPriority(TaskPriority),
    TaskSignal(Ref<TaskSignal>),
}

pub(crate) struct TaskSignalAnyInit {
    pub(crate) priority: TaskPriorityOrTaskSignal,
}

type WeakTaskSignal = GcWeak<EmbedderCell<Wrapped<TaskSignal>>>;

#[derive(Trace)]
struct PriorityDependent {
    signal: WeakTaskSignal,
    retained_signal: Cell<Option<Ref<TaskSignal>>>,
}

#[derive(Trace)]
pub(crate) struct TaskSignal {
    abort_signal: AbortSignal,
    realm: Gc<Realm>,
    priority: Cell<TaskPriority>,
    priority_changing: Cell<bool>,
    source: WeakTaskSignal,
    dependents: GcRefCell<Vec<PriorityDependent>>,
    dependent: bool,
}

impl Wrappable for TaskSignal {
    fn cpp_parent(&self) -> Option<NonNull<c_void>> {
        self.abort_signal.cpp_parent()
    }

    fn relevant_realm(&self) -> Option<Gc<Realm>> {
        Some(self.realm)
    }

    const OWNS_EXTERNAL_MEMORY: bool = true;

    fn external_memory_size(&self) -> usize {
        self.abort_signal.external_memory_size().saturating_add(
            self.dependents
                .borrow()
                .capacity()
                .saturating_mul(size_of::<PriorityDependent>()),
        )
    }
}

impl Inherits<AbortSignal> for TaskSignal {
    fn parent(&self) -> &AbortSignal {
        &self.abort_signal
    }
}

impl GetTheParent for TaskSignal {
    fn get_the_parent(&self) -> Option<CppEventTarget> {
        None
    }
}

impl EventListenerListChanged for TaskSignal {
    fn event_listener_list_changed(this: Ref<Self>) {
        // https://wicg.github.io/scheduling-apis/#sec-task-signal-garbage-collection
        let Some(source) = this.source.get() else { return };
        let has_listener = this.abort_signal.event_target().has_event_listener("prioritychange");
        if let Some(dependent) = source
            .dependents
            .borrow()
            .iter()
            .find(|dependent| dependent.signal.get() == Some(this))
        {
            dependent.retained_signal.set(has_listener.then_some(this));
        }
    }
}

impl TaskSignal {
    fn new(vm: &Vm, realm: Gc<Realm>, priority: TaskPriority, dependent: bool, source: Option<Ref<Self>>) -> Ref<Self> {
        let signal = allocate(vm, |defer_gc| Self {
            abort_signal: AbortSignal::new(defer_gc),
            realm,
            priority: Cell::new(priority),
            priority_changing: Cell::new(false),
            source: source.map_or_else(GcWeak::null, |source| GcWeak::new(vm.heap(), source)),
            dependents: GcRefCell::default(),
            dependent,
        });
        let target = signal.abort_signal.event_target();
        target.set_owner(signal);
        target.set_event_listener_list_changed_steps::<Self>();
        signal
    }

    pub(crate) fn create(vm: &Vm, realm: Gc<Realm>, priority: TaskPriority) -> Ref<Self> {
        Self::new(vm, realm, priority, false, None)
    }

    // https://wicg.github.io/scheduling-apis/#dom-tasksignal-any
    pub(crate) fn any(
        cx: &BrandedCallContext<'_>,
        signals: MarkedVec<'_, AnyAbortSignal>,
        init: TaskSignalAnyInit,
    ) -> WebIdlResult<Ref<Self>> {
        // A priority dependency connects directly to the original source, if it is still live.
        let (priority, source) = match init.priority {
            TaskPriorityOrTaskSignal::TaskPriority(priority) => (priority, None),
            TaskPriorityOrTaskSignal::TaskSignal(signal) => {
                let source = if signal.dependent {
                    signal.source.get()
                } else {
                    Some(signal)
                };
                (signal.current_priority(), source)
            }
        };
        let vm = cx.vm();
        let result = Self::new(vm, cx.realm(), priority, true, source);
        AbortSignal::initialize_dependent_abort_signal(vm, AnyAbortSignal::TaskSignal(result), &signals.values());
        if let Some(source) = source {
            let mut dependents = source.dependents.borrow_mut(vm);
            dependents.retain(|dependent| dependent.signal.get().is_some());
            dependents.push(PriorityDependent {
                signal: GcWeak::new(vm.heap(), result),
                retained_signal: Cell::new(None),
            });
        }
        Ok(result)
    }

    pub(crate) fn current_priority(&self) -> TaskPriority {
        self.priority.get()
    }

    pub(crate) fn priority(&self, _: &BrandedCallContext<'_>) -> WebIdlResult<TaskPriority> {
        Ok(self.current_priority())
    }

    // https://wicg.github.io/scheduling-apis/#signal-priority-change
    pub(crate) fn signal_priority_change(&self, vm: &Vm, priority: TaskPriority) -> WebIdlResult<()> {
        // 1. If signal’s priority changing is true, then throw a "NotAllowedError" DOMException.
        if self.priority_changing.get() {
            return Err(Exception::Dom(
                "NotAllowedError",
                Utf16String::from_ascii(b"The signal's priority is already changing"),
            ));
        }
        // 2. If signal’s priority equals priority then return.
        if self.current_priority() == priority {
            return Ok(());
        }

        // 3. Set signal’s priority changing to true.
        self.priority_changing.set(true);
        // 4. Let previousPriority be signal’s priority.
        // 5. Set signal’s priority to priority.
        let previous_priority = self.priority.replace(priority);
        // 6. Tasks observe the signal’s current priority when the event loop selects the next task.
        // 7. Fire an event named prioritychange at signal using TaskPriorityChangeEvent.
        let event = TaskPriorityChangeEvent::create_trusted(vm, self.realm, previous_priority);
        self.abort_signal.event_target().dispatch_event(event.event());

        // 8. For each dependentSignal of signal’s dependent signals, signal priority change on dependentSignal with priority.
        let dependents = MarkedVec::new(vm);
        for dependent in self.dependents.borrow().iter() {
            if let Some(dependent) = dependent.signal.get() {
                dependents.push(dependent);
            }
        }
        let result = dependents
            .values()
            .iter()
            .try_for_each(|dependent| dependent.signal_priority_change(vm, priority));

        // 9. Set signal’s priority changing to false.
        self.priority_changing.set(false);
        result
    }
}
