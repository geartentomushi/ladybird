/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

//! CSSViewTransitionRule, https://drafts.csswg.org/css-view-transitions-2/#cssviewtransitionrule

use super::css_rule::{CSSRule, RuleText, impl_rule_wrappable};
use crate::bindings::WebIdlResult;
use crate::bindings::interface::{Inherits, Ref, allocate};
use crate::bindings::world::BrandedCallContext;
use ak::Utf16String;
use libjs_rust::api::{Trace, Vm};
use libweb_rust::NativeRule;
use std::rc::Rc;

#[derive(Trace)]
pub(crate) struct CSSViewTransitionRule {
    rule: CSSRule,
}

impl_rule_wrappable!(CSSViewTransitionRule);

impl Inherits<CSSRule> for CSSViewTransitionRule {
    fn parent(&self) -> &CSSRule {
        &self.rule
    }
}

impl CSSViewTransitionRule {
    pub(crate) fn create(vm: &Vm, native_rule: Rc<NativeRule>) -> Ref<Self> {
        allocate(vm, |_| Self {
            rule: CSSRule::new(native_rule),
        })
    }

    pub(crate) fn rule(&self) -> &CSSRule {
        &self.rule
    }

    pub(crate) fn navigation(&self, _: &BrandedCallContext<'_>) -> WebIdlResult<Utf16String> {
        Ok(self.rule.native_rule().view_transition_navigation())
    }

    pub(crate) fn types(&self, _: &BrandedCallContext<'_>) -> WebIdlResult<Vec<Utf16String>> {
        Ok(self.rule.native_rule().view_transition_types())
    }

    pub(crate) fn serialized(&self, _: &Vm) -> Utf16String {
        let rule = self.rule.native_rule();
        let mut text = RuleText::new("@view-transition { ");
        let descriptors = rule.view_transition_descriptor_text();
        if !descriptors.is_empty() {
            text.push(&descriptors);
            text.push_str(" ");
        }
        text.push_str("}");
        text.finish()
    }
}
