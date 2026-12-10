/*
 * Copyright (c) 2021, Luke Wilde <lukew@serenityos.org>
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use libjs_rust::api::{Trace, Value, Vm};

use crate::bindings::interface::{Ref, Wrappable, allocate};
use crate::bindings::{CallContext, WebIdlResult};
use crate::dom::abort_signal::{AbortSignal, AnyAbortSignal};

#[derive(Trace)]
pub(crate) struct AbortController {
    signal: AnyAbortSignal,
}

impl Wrappable for AbortController {}

impl AbortController {
    pub(crate) fn new(signal: AnyAbortSignal) -> Self {
        Self { signal }
    }

    // https://dom.spec.whatwg.org/#dom-abortcontroller-abortcontroller
    pub(crate) fn create(vm: &Vm) -> Ref<Self> {
        // 1. Let signal be a new AbortSignal object.
        let signal = AbortSignal::create(vm);

        // 2. Set this’s signal to signal.
        allocate(vm, |_| Self::new(AnyAbortSignal::AbortSignal(signal)))
    }

    pub(crate) fn construct(cx: &mut CallContext) -> WebIdlResult<Ref<Self>> {
        Ok(Self::create(cx.vm()))
    }

    pub(crate) fn signal(&self) -> Ref<AbortSignal> {
        match self.signal {
            AnyAbortSignal::AbortSignal(signal) => signal,
            AnyAbortSignal::TaskSignal(_) => {
                unreachable!("Navigation creates an AbortController, not a TaskController")
            }
        }
    }

    // https://dom.spec.whatwg.org/#dom-abortcontroller-signal
    pub(crate) fn get_signal(&self, _: &mut CallContext) -> WebIdlResult<AnyAbortSignal> {
        // The signal getter steps are to return this’s signal.
        Ok(self.signal)
    }

    // https://dom.spec.whatwg.org/#dom-abortcontroller-abort
    pub(crate) fn abort(&self, cx: &mut CallContext, reason: Option<Value>) -> WebIdlResult<()> {
        // The abort(reason) method steps are to signal abort on this with reason if it is given.
        self.signal_abort(cx, reason);
        Ok(())
    }

    // https://dom.spec.whatwg.org/#abortcontroller-signal-abort
    fn signal_abort(&self, cx: &CallContext, reason: Option<Value>) {
        // To signal abort on an AbortController controller with an optional reason, signal abort on controller’s signal with reason if it is given.
        self.signal.signal_abort(cx.vm(), reason, cx.realm());
    }
}
