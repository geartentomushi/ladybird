/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::{CssPixelRect, CssPixels, LengthPercentageRef, geometry, keyword, used_values::BoxMetricCells};
use crate::css::style_value::{BasicShapeData, RetainedStyleValueData, StyleValueData};

const INSET: u8 = 0;

pub(super) fn rectangle(
    shape_outside: &StyleValueData,
    metrics: &impl BoxMetricCells,
    margin_box: CssPixelRect,
    frame: geometry::Frame,
) -> Option<CssPixelRect> {
    let (shape, reference_box) = match shape_outside {
        StyleValueData::Keyword { keyword } => (None, *keyword),
        StyleValueData::BasicShape { .. } => (shape_outside.basic_shape(), keyword::MARGIN_BOX),
        StyleValueData::ValueList { values, .. } => {
            let [shape, reference_box] = values.as_slice() else {
                return None;
            };
            let StyleValueData::Keyword { keyword } = reference_box.data() else {
                return None;
            };
            (Some(shape.data().basic_shape()?), *keyword)
        }
        _ => return None,
    };

    let mut rect = match reference_box {
        keyword::MARGIN_BOX => margin_box,
        keyword::BORDER_BOX | keyword::PADDING_BOX | keyword::CONTENT_BOX => {
            let [top, right, bottom, left] = match reference_box {
                keyword::BORDER_BOX => [
                    metrics.border_box_top(false),
                    metrics.border_box_right(false),
                    metrics.border_box_bottom(false),
                    metrics.border_box_left(false),
                ],
                keyword::PADDING_BOX => [
                    metrics.padding_top(),
                    metrics.padding_right(),
                    metrics.padding_bottom(),
                    metrics.padding_left(),
                ],
                _ => [CssPixels::default(); 4],
            };
            CssPixelRect::new(
                -left,
                -top,
                left + metrics.content_inline_size() + right,
                top + metrics.content_block_size() + bottom,
            )
        }
        _ => return None,
    };

    if let Some(shape) = shape {
        if shape.kind != INSET {
            return None;
        }
        let [top, right, bottom, left] =
            geometry::Frame::PHYSICAL.sides_in([&shape.v0, &shape.v1, &shape.v2, &shape.v3], frame);
        let (left, right) = opposing_insets(resolve(left, rect.width), resolve(right, rect.width), rect.width);
        let (top, bottom) = opposing_insets(resolve(top, rect.height), resolve(bottom, rect.height), rect.height);
        rect = CssPixelRect::new(
            rect.x + left,
            rect.y + top,
            rect.width - left - right,
            rect.height - top - bottom,
        );
        if has_rounded_corner(shape, rect) {
            return None;
        }
    }

    // https://drafts.csswg.org/css-shapes-1/#shape-outside-property
    // A vertical edge still excludes inline content, unlike an empty or purely horizontal shape.
    let left = rect.x.max(margin_box.x);
    let right = rect.right().min(margin_box.right());
    let top = rect.y.max(margin_box.y);
    let bottom = rect.bottom().min(margin_box.bottom());
    Some(CssPixelRect::new(left, top, right - left, bottom - top))
}

fn resolve(value: &RetainedStyleValueData, basis: CssPixels) -> CssPixels {
    LengthPercentageRef::over(value.data()).to_px(basis)
}

fn has_rounded_corner(shape: &BasicShapeData, rect: CssPixelRect) -> bool {
    let StyleValueData::BorderRadiusRect(corners) = shape.v4.data() else {
        unreachable!("computed inset has a border-radius rect");
    };
    [
        &corners.top_left,
        &corners.top_right,
        &corners.bottom_right,
        &corners.bottom_left,
    ]
    .into_iter()
    .any(|corner| {
        let StyleValueData::BorderRadius(radius) = corner.data() else {
            unreachable!("computed inset corner has a border radius");
        };
        resolve(&radius.horizontal_radius, rect.width) > CssPixels::default()
            && resolve(&radius.vertical_radius, rect.height) > CssPixels::default()
    })
}

fn opposing_insets(start: CssPixels, end: CssPixels, size: CssPixels) -> (CssPixels, CssPixels) {
    let sum = start + end;
    if sum > size && sum > CssPixels::default() {
        let start = CssPixels::nearest_value_for(size.to_double() * start.to_double() / sum.to_double());
        (start, size - start)
    } else {
        (start, end)
    }
}
