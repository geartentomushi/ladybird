/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::cell::RefCell;

use ak::Utf16FlyString;
use libjs_rust::api::{Gc, PrimitiveString, Set, Trace, Value, Vm};

use crate::bindings::interface::{Ref, Wrappable, allocate};
use crate::bindings::setlike::{Setlike, WorldEntries, WritableSetlike};
use crate::bindings::world::BrandedCallContext;

// https://drafts.csswg.org/css-view-transitions-2/#viewtransitiontypeset
#[derive(Trace)]
pub(crate) struct ViewTransitionTypeSet {
    #[gc(untraced)]
    types: RefCell<Vec<Utf16FlyString>>,
    entries: WorldEntries<Set>,
}

impl Wrappable for ViewTransitionTypeSet {}

fn type_of_value(value: Value) -> Utf16FlyString {
    Utf16FlyString::from_utf16_string(value.as_string().utf16_string_in_place())
}

impl Setlike for ViewTransitionTypeSet {
    fn set_entries(&self, cx: &BrandedCallContext<'_>) -> Gc<Set> {
        self.entries.get_or_create(cx, || {
            let set = Set::create(cx.vm(), cx.realm());
            for name in self.types.borrow().iter() {
                let value = Value::from_string(PrimitiveString::create_from_fly_string(cx.vm(), name));
                set.set_add(cx.vm(), value);
            }
            set
        })
    }

    fn set_entries_size(&self) -> usize {
        self.types.borrow().len()
    }

    fn set_entries_contain(&self, value: Value) -> bool {
        self.types.borrow().contains(&type_of_value(value))
    }
}

impl WritableSetlike for ViewTransitionTypeSet {
    fn set_add(&self, cx: &BrandedCallContext<'_>, value: Value) {
        let name = type_of_value(value);
        if !self.types.borrow().contains(&name) {
            self.types.borrow_mut().push(name);
            self.entries.for_each_live(cx.vm(), |set| set.set_add(cx.vm(), value));
        }
    }

    fn set_remove(&self, cx: &BrandedCallContext<'_>, value: Value) -> bool {
        let name = type_of_value(value);
        let position = self.types.borrow().iter().position(|existing| *existing == name);
        if let Some(position) = position {
            self.types.borrow_mut().remove(position);
            self.entries.for_each_live(cx.vm(), |set| {
                set.set_remove(cx.vm(), value);
            });
        }
        position.is_some()
    }

    fn set_clear(&self, cx: &BrandedCallContext<'_>) {
        self.types.borrow_mut().clear();
        self.entries.for_each_live(cx.vm(), |set| set.set_clear(cx.vm()));
    }
}

impl ViewTransitionTypeSet {
    pub(super) fn create(vm: &Vm) -> Ref<ViewTransitionTypeSet> {
        allocate(vm, |_| ViewTransitionTypeSet {
            types: RefCell::new(Vec::new()),
            entries: WorldEntries::default(),
        })
    }
}
