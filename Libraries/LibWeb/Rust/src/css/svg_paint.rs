/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::computed_value_types::{
    ComputedSvgPaint, InheritedSVGValues, SVG_PAINT_COLOR, SVG_PAINT_CONTEXT_FILL, SVG_PAINT_CONTEXT_STROKE,
    SVG_PAINT_NONE,
};

fn is_context_paint(kind: u8) -> bool {
    matches!(kind, SVG_PAINT_CONTEXT_FILL | SVG_PAINT_CONTEXT_STROKE)
}

pub(crate) fn resolve_svg_use_paint<'a>(
    mut paint: &'a ComputedSvgPaint,
    mut next_context: impl FnMut() -> Option<&'a InheritedSVGValues>,
) -> Option<&'a ComputedSvgPaint> {
    while is_context_paint(paint.kind) {
        let context = next_context()?;
        paint = if paint.kind == SVG_PAINT_CONTEXT_FILL {
            &context.fill
        } else {
            &context.stroke
        };
    }
    Some(paint)
}

/// The color `paint` paints with, with `currentcolor` resolved to `current_color`.
pub(crate) fn svg_paint_color(paint: &ComputedSvgPaint, current_color: u32) -> Option<u32> {
    match paint.kind {
        SVG_PAINT_NONE => None,
        SVG_PAINT_COLOR => Some(paint.color.resolve(current_color)),
        _ => paint.has_color.then(|| paint.color.resolve(current_color)),
    }
}
