/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

//! CSSFontPaletteValuesRule, https://drafts.csswg.org/css-fonts-4/#om-fontpalettevalues

use super::css_rule::{CSSRule, RuleText, impl_rule_wrappable};
use crate::bindings::interface::{Inherits, Ref, allocate};
use crate::bindings::{CallContext, WebIdlResult};
use ak::Utf16String;
use libjs_rust::api::{Trace, Vm};
use libweb_rust::NativeRule;
use libweb_rust::cssom::serialize_identifier;
use std::rc::Rc;

#[derive(Trace)]
pub(crate) struct CSSFontPaletteValuesRule {
    rule: CSSRule,
}

impl_rule_wrappable!(CSSFontPaletteValuesRule);

impl Inherits<CSSRule> for CSSFontPaletteValuesRule {
    fn parent(&self) -> &CSSRule {
        &self.rule
    }
}

impl CSSFontPaletteValuesRule {
    pub(crate) fn create(vm: &Vm, native_rule: Rc<NativeRule>) -> Ref<Self> {
        allocate(vm, |_| Self {
            rule: CSSRule::new(native_rule),
        })
    }

    pub(crate) fn rule(&self) -> &CSSRule {
        &self.rule
    }

    pub(crate) fn name(&self, _: &mut CallContext) -> WebIdlResult<Utf16String> {
        Ok(self.rule.native_rule().at_rule_name())
    }

    fn descriptor(&self, name: &str) -> Utf16String {
        self.rule
            .native_rule()
            .font_palette_values_descriptor_text(name)
            .unwrap_or_default()
    }

    pub(crate) fn font_family(&self, _: &mut CallContext) -> WebIdlResult<Utf16String> {
        Ok(self.descriptor("font-family"))
    }

    pub(crate) fn base_palette(&self, _: &mut CallContext) -> WebIdlResult<Utf16String> {
        Ok(self.descriptor("base-palette"))
    }

    pub(crate) fn override_colors(&self, _: &mut CallContext) -> WebIdlResult<Utf16String> {
        Ok(self.descriptor("override-colors"))
    }

    pub(crate) fn serialized(&self, _: &Vm) -> Utf16String {
        let rule = self.rule.native_rule();
        let mut text = RuleText::new("@font-palette-values ");
        text.push(&serialize_identifier(&rule.at_rule_name()));
        text.push_str(" { ");
        for name in ["font-family", "base-palette", "override-colors"] {
            if let Some(value) = rule.font_palette_values_descriptor_text(name) {
                text.push_str(name);
                text.push_str(": ");
                text.push(&value);
                text.push_str("; ");
            }
        }
        text.push_str("}");
        text.finish()
    }
}
