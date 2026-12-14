/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::cell::Cell;
use core::ffi::c_void;
use core::ptr::NonNull;

use ak::Utf16String;
use libjs_rust::api::{
    EmbedderCell, EmbedderClass, EmbedderValue, Gc, GcRefCell, NativeFunction, PropertyKey, Realm, Root, Trace, Value,
    Vm,
};

use crate::bindings::callback::CallbackFunction;
use crate::bindings::cpp_cell::{LentCppCell, cpp_class};
use crate::bindings::environment_settings_object::{CppEnvironmentSettingsObject, settings_object_of_realm};
use crate::bindings::global_object::window_from_global_object;
use crate::bindings::interface::{
    Ref, Wrappable, allocate, cell_into_abi, with_temporary_execution_context_and_callbacks,
};
use crate::bindings::promise::{
    TaskId, WebIdlPromise, create_promise, create_rejected_promise_from_exception, promise_realm, reject_promise,
    reject_promise_with_exception, remove_tasks, resolve_promise,
};
use crate::bindings::world::{self, BrandedCallContext, StoredPromise};
use crate::bindings::{Exception, WebIdlResult};
use crate::dom::abort_signal::{AbortAlgorithm, AnyAbortSignal};

use super::task_signal::TaskSignal;

unsafe extern "C" {
    fn web_bindings_current_scheduling_state() -> *mut c_void;
    fn web_bindings_set_current_scheduling_state(state: *mut c_void) -> *mut c_void;
    fn web_bindings_delay_scheduler_task(
        settings: *mut c_void,
        milliseconds: u64,
        cell: *mut c_void,
        run: unsafe extern "C" fn(*mut c_void),
        discard: unsafe extern "C" fn(*mut c_void),
    );
    fn web_bindings_queue_scheduler_task(
        settings: *mut c_void,
        cell: *mut c_void,
        run: unsafe extern "C" fn(*mut c_void),
        discard: unsafe extern "C" fn(*mut c_void),
        priority: unsafe extern "C" fn(*mut c_void) -> u8,
    ) -> u64;
}

#[derive(Clone, Copy, PartialEq, Eq, Trace)]
#[repr(u8)]
pub(crate) enum TaskPriority {
    UserBlocking = 4,
    UserVisible = 2,
    Background = 0,
}

pub(crate) struct SchedulerPostTaskOptions {
    pub(crate) signal: Option<AnyAbortSignal>,
    pub(crate) priority: Option<TaskPriority>,
    pub(crate) delay: u64,
}

#[derive(Clone, Copy, Trace)]
enum PrioritySource {
    Fixed(TaskPriority),
    Signal(Ref<TaskSignal>),
}

#[derive(Trace)]
pub(crate) struct Scheduler {
    realm: Gc<Realm>,
}

impl Wrappable for Scheduler {
    fn relevant_realm(&self) -> Option<Gc<Realm>> {
        Some(self.realm)
    }
}

#[derive(Trace)]
struct TaskSteps {
    callback: Option<CallbackFunction>,
    result: WebIdlPromise,
    state: SchedulingState,
    abort_algorithm_id: Cell<Option<u64>>,
}

#[derive(Clone, Copy, Trace)]
struct SchedulingState {
    realm: Gc<Realm>,
    signal: Option<AnyAbortSignal>,
    priority: PrioritySource,
}

impl EmbedderValue for SchedulingState {
    const CLASS: &'static EmbedderClass<Self> = &SCHEDULING_STATE_CLASS;
}

static SCHEDULING_STATE_CLASS: EmbedderClass<SchedulingState> = EmbedderClass::new("SchedulingState");

impl SchedulingState {
    fn default_for(realm: Gc<Realm>) -> Self {
        Self {
            realm,
            signal: None,
            priority: PrioritySource::Fixed(TaskPriority::UserVisible),
        }
    }

    fn current(realm: Gc<Realm>) -> Option<Self> {
        // SAFETY: The event loop traces the live SchedulingState cell while it is current.
        let cell = NonNull::new(unsafe { web_bindings_current_scheduling_state() }.cast::<EmbedderCell<Self>>())?;
        let state = unsafe { Gc::from_non_null(cell) };
        (state.realm == realm).then_some(**state)
    }

    fn with_current<R>(self, vm: &Vm, steps: impl FnOnce() -> R) -> R {
        let state = Self::CLASS.allocate(vm, |_| self);
        // SAFETY: The new cell is live, and we root the previous state until it is restored.
        let previous = unsafe { web_bindings_set_current_scheduling_state(state.as_ptr().cast()) };
        let previous = Root::new(
            vm,
            NonNull::new(previous.cast::<EmbedderCell<Self>>()).map(|cell| unsafe { Gc::from_non_null(cell) }),
        );
        let result = steps();
        unsafe {
            web_bindings_set_current_scheduling_state(
                previous
                    .get()
                    .map_or(core::ptr::null_mut(), |cell| cell.as_ptr().cast()),
            )
        };
        result
    }
}

impl TaskSteps {
    fn remove_abort_algorithm(&self, vm: &Vm) {
        if let Some((signal, algorithm)) = self.state.signal.zip(self.abort_algorithm_id.take()) {
            signal.remove_abort_algorithm(vm, algorithm);
        }
    }
}

#[derive(Trace)]
struct ScheduledTask {
    realm: Gc<Realm>,
    steps: GcRefCell<Option<TaskSteps>>,
    #[gc(untraced)]
    id: Cell<Option<TaskId>>,
}

type TaskRef = Gc<EmbedderCell<ScheduledTask>>;

static SCHEDULED_TASK_CLASS: EmbedderClass<ScheduledTask> = EmbedderClass::new("ScheduledTask");

impl EmbedderValue for ScheduledTask {
    const CLASS: &'static EmbedderClass<Self> = &SCHEDULED_TASK_CLASS;
}

impl ScheduledTask {
    fn delay(task: TaskRef, milliseconds: u64) {
        let settings = settings_object_of_realm(Vm::of_this_thread(), task.realm);
        // SAFETY: The settings object and task are live. HTML traces the task until the timer runs or is discarded.
        unsafe {
            web_bindings_delay_scheduler_task(
                settings.as_ptr(),
                milliseconds,
                task.as_ptr().cast(),
                Self::timer_elapsed,
                Self::discard,
            );
        }
    }

    unsafe extern "C" fn timer_elapsed(cell: *mut c_void) {
        // SAFETY: HTML passes the live cell that delay() supplied.
        let (vm, task) = unsafe { (Vm::of_this_thread(), Self::from_abi(cell)) };
        Self::enqueue(vm, task);
    }

    fn enqueue(_: &Vm, task: TaskRef) {
        if task.steps.borrow().is_none() {
            return;
        }
        let settings = settings_object_of_realm(Vm::of_this_thread(), task.realm);
        // SAFETY: The settings object and task are live. HTML traces the task until it runs or is discarded.
        let id = unsafe {
            web_bindings_queue_scheduler_task(
                settings.as_ptr(),
                task.as_ptr().cast(),
                Self::run,
                Self::discard,
                Self::priority,
            )
        };
        if task.steps.borrow().is_some() {
            task.id.set(Some(TaskId::from_host_id(id)));
        }
    }

    fn abort(vm: &Vm, task: TaskRef) {
        let Some(steps) = task.steps.replace(None) else { return };
        let steps = Root::new(vm, steps);
        let steps = steps.get();
        if let Some(id) = task.id.take() {
            remove_tasks(task.realm, &[id]);
        }
        let signal = steps.state.signal.expect("an abort algorithm belongs to a signal");
        reject_promise(vm, steps.result, signal.reason().raw());
    }

    unsafe fn from_abi(cell: *mut c_void) -> TaskRef {
        // SAFETY: HTML passes the live cell that enqueue() or delay() supplied.
        unsafe { Gc::from_non_null(NonNull::new_unchecked(cell.cast())) }
    }

    unsafe extern "C" fn run(cell: *mut c_void) {
        // SAFETY: HTML passes the live cell that enqueue() supplied.
        let (vm, task) = unsafe { (Vm::of_this_thread(), Self::from_abi(cell)) };
        task.id.set(None);
        let pending = {
            let steps = task.steps.borrow();
            let steps = steps.as_ref().expect("only pending tasks can run");
            Root::new(vm, (steps.callback.clone(), steps.result, steps.state))
        };
        let (callback, result, state) = pending.get();

        // Invoke callback with « » and "rethrow". Resolve the promise with its result, or reject it with the exception.
        with_temporary_execution_context_and_callbacks(promise_realm(*result), || {
            if let Some(callback) = callback {
                state.with_current(vm, || match callback.invoke_detached(vm, (), ()) {
                    Ok(value) => resolve_promise(vm, *result, value.raw()),
                    Err(error) => reject_promise_with_exception(vm, *result, error),
                });
            } else {
                resolve_promise(vm, *result, Value::UNDEFINED);
            }
            if let Some(steps) = task.steps.replace(None) {
                steps.remove_abort_algorithm(vm);
            }
        });
    }

    unsafe extern "C" fn discard(cell: *mut c_void) {
        // SAFETY: HTML passes the live cell that enqueue() or delay() supplied.
        let (vm, task) = unsafe { (Vm::of_this_thread(), Self::from_abi(cell)) };
        if let Some(steps) = task.steps.replace(None) {
            steps.remove_abort_algorithm(vm);
        }
    }

    unsafe extern "C" fn priority(cell: *mut c_void) -> u8 {
        // SAFETY: HTML passes the live cell that enqueue() supplied.
        let task = unsafe { Self::from_abi(cell) };
        let steps = task.steps.borrow();
        let steps = steps.as_ref().expect("only pending tasks have a priority");
        let priority = match steps.state.priority {
            PrioritySource::Fixed(priority) => priority as u8,
            PrioritySource::Signal(signal) => signal.current_priority() as u8,
        };
        priority + u8::from(steps.callback.is_none())
    }
}

impl Scheduler {
    // https://wicg.github.io/scheduling-apis/#schedule-a-posttask-task
    pub(crate) fn post_task<'w>(
        &self,
        cx: &BrandedCallContext<'w>,
        callback: CallbackFunction,
        options: SchedulerPostTaskOptions,
    ) -> WebIdlResult<world::Promise<'w>> {
        let signal = options.signal;
        // 4–8. Choose the explicit priority, TaskSignal’s dynamic priority, or "user-visible".
        let priority = match (options.priority, signal) {
            (Some(priority), _) => PrioritySource::Fixed(priority),
            (None, Some(AnyAbortSignal::TaskSignal(signal))) => PrioritySource::Signal(signal),
            _ => PrioritySource::Fixed(TaskPriority::UserVisible),
        };
        Ok(StoredPromise::from(self.schedule(
            cx,
            Some(callback),
            SchedulingState {
                realm: self.realm,
                signal,
                priority,
            },
            options.delay,
        ))
        .load(cx))
    }

    // https://wicg.github.io/scheduling-apis/#schedule-a-yield-continuation
    pub(crate) fn r#yield<'w>(&self, cx: &BrandedCallContext<'w>) -> WebIdlResult<world::Promise<'w>> {
        if let Some(window) = window_from_global_object(self.realm.global_object())
            && !window.associated_document().is_fully_active()
        {
            return Ok(StoredPromise::from(create_rejected_promise_from_exception(
                cx.vm(),
                cx.realm(),
                Exception::Dom(
                    "NotSupportedError",
                    Utf16String::from_utf8("Cannot yield in a detached document"),
                ),
            ))
            .load(cx));
        }
        let state = SchedulingState::current(self.realm).unwrap_or_else(|| SchedulingState::default_for(self.realm));
        Ok(StoredPromise::from(self.schedule(cx, None, state, 0)).load(cx))
    }

    fn schedule(
        &self,
        cx: &BrandedCallContext<'_>,
        callback: Option<CallbackFunction>,
        state: SchedulingState,
        delay: u64,
    ) -> WebIdlPromise {
        let vm = cx.vm();
        let result = create_promise(vm, cx.realm());
        let signal = state.signal;
        if let Some(signal) = signal.filter(|signal| signal.aborted()) {
            reject_promise(vm, result, signal.reason().raw());
            return result;
        }

        let task = ScheduledTask::CLASS.allocate(vm, |_| ScheduledTask {
            realm: self.realm,
            steps: GcRefCell::new(Some(TaskSteps {
                callback,
                result,
                state,
                abort_algorithm_id: Cell::new(None),
            })),
            id: Cell::new(None),
        });

        // 10. If signal is not null, add the handle’s abort steps to signal.
        if let Some(signal) = signal {
            let algorithm = NativeFunction::create(
                vm,
                task,
                |vm, task| {
                    ScheduledTask::abort(vm, *task);
                    Ok(Value::UNDEFINED)
                },
                0,
                &PropertyKey::from_utf8(""),
                Some(cx.realm()),
                None,
                None,
            );
            let id = signal.add_abort_algorithm(vm, AbortAlgorithm::Rust(algorithm));
            if let Some(steps) = task.steps.borrow().as_ref() {
                steps.abort_algorithm_id.set(id);
            }
        }

        // 11–13. Enqueue the task after the requested delay, or immediately if there is none.
        if delay > 0 {
            ScheduledTask::delay(task, delay);
        } else {
            ScheduledTask::enqueue(vm, task);
        }

        // 14. Return result.
        result
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn web_rust_scheduler_background_state(
    settings: &LentCppCell<cpp_class::EnvironmentSettingsObject>,
) -> *mut c_void {
    let vm = Vm::of_this_thread();
    let realm = CppEnvironmentSettingsObject::from_lent(settings).realm();
    SchedulingState::CLASS
        .allocate(vm, |_| SchedulingState {
            realm,
            signal: None,
            priority: PrioritySource::Fixed(TaskPriority::Background),
        })
        .as_ptr()
        .cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn web_rust_scheduler_create(
    settings: &LentCppCell<cpp_class::EnvironmentSettingsObject>,
) -> *mut c_void {
    let vm = Vm::of_this_thread();
    let realm = CppEnvironmentSettingsObject::from_lent(settings).realm();
    cell_into_abi(allocate(vm, |_| Scheduler { realm }))
}
