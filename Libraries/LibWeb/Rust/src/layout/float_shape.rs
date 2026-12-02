/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::{
    CssPixelRect, CssPixels, FfiCssPixelSize, LengthPercentageRef, geometry, keyword, used_values::BoxMetricCells,
};
use crate::css::style_value::{BasicShapeData, RetainedStyleValueData, StyleValueData};
use crate::painting::border_radii::{BorderRadii, normalize_border_radii_data};
use crate::painting::visual_context::basic_shapes::{
    basic_shape_kind, position_resolved, resolve_circle_radius, resolve_ellipse_radii,
};
use crate::painting::visual_context::node_values::border_radius_pair_of_value;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub(super) bounds: CssPixelRect,
    curve: Option<Arc<Curve>>,
}

#[derive(Debug, PartialEq, Eq)]
struct Curve {
    rect_from_bounds: CssPixelRect,
    radii: BorderRadii,
}

impl Shape {
    pub(super) fn translated(&self, x: CssPixels, y: CssPixels) -> Self {
        Self {
            bounds: self.bounds.translated(x, y),
            curve: self.curve.clone(),
        }
    }

    pub(super) fn is_curved(&self) -> bool {
        self.curve.is_some()
    }

    pub(super) fn heap_size(&self, sizer: &mut crate::heap_size::HeapSizer) -> usize {
        self.curve.as_ref().map_or(0, |curve| sizer.arc_shallow(curve))
    }

    pub(super) fn curved_inline_edges(
        &self,
        block_start: CssPixels,
        block_end: CssPixels,
    ) -> Option<(CssPixels, CssPixels)> {
        let curve = self.curve.as_ref()?;
        let bounds = self.bounds;
        if bounds.width < CssPixels::default()
            || bounds.height <= CssPixels::default()
            || block_end < bounds.y
            || (block_end == bounds.y && block_end > block_start)
            || block_start >= bounds.bottom()
        {
            return None;
        }
        let start = block_start.max(bounds.y) - bounds.y;
        let end = block_end.max(block_start).min(bounds.bottom()) - bounds.y;
        let rect = curve.rect_from_bounds;
        let [tl_h, tl_v, tr_h, tr_v, br_h, br_v, bl_h, bl_v] = curve.radii.values;
        let inset = |top_h: CssPixels, top_v: CssPixels, bottom_h: CssPixels, bottom_v: CssPixels| {
            let top_shoulder = rect.y + top_v;
            let bottom_shoulder = rect.bottom() - bottom_v;
            if end < top_shoulder {
                arc_inset(top_h, top_v, top_shoulder - end)
            } else if start > bottom_shoulder {
                arc_inset(bottom_h, bottom_v, start - bottom_shoulder)
            } else {
                CssPixels::default()
            }
        };
        let left = (bounds.x + rect.x + inset(tl_h, tl_v, bl_h, bl_v)).max(bounds.x);
        let right = (bounds.x + rect.right() - inset(tr_h, tr_v, br_h, br_v)).min(bounds.right());
        (left <= right).then_some((left, right))
    }

    pub(super) fn retry_boundaries(&self) -> [CssPixels; 6] {
        let curve = self.curve.as_ref().unwrap();
        let rect = curve.rect_from_bounds;
        let [_, tl, _, tr, _, br, _, bl] = curve.radii.values;
        let clamp = |at| (self.bounds.y + at).clamp(self.bounds.y, self.bounds.bottom());
        [
            self.bounds.y,
            clamp(rect.y + tl),
            clamp(rect.y + tr),
            clamp(rect.bottom() - bl),
            clamp(rect.bottom() - br),
            self.bounds.bottom(),
        ]
    }
}

fn arc_inset(horizontal: CssPixels, vertical: CssPixels, distance: CssPixels) -> CssPixels {
    if vertical <= CssPixels::default() {
        return CssPixels::default();
    }
    let ratio = (distance.to_double() / vertical.to_double()).clamp(0.0, 1.0);
    CssPixels::nearest_value_for(horizontal.to_double() * (1.0 - (1.0 - ratio * ratio).sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap_size::HeapSizer;

    #[test]
    fn translated_shapes_share_the_retained_curve_allocation() {
        let shape = Shape {
            bounds: CssPixelRect::default(),
            curve: Some(Arc::new(Curve {
                rect_from_bounds: CssPixelRect::default(),
                radii: BorderRadii::default(),
            })),
        };
        let translated = shape.translated(CssPixels::from_integer(10), CssPixels::default());
        let mut sizer = HeapSizer::default();
        assert_eq!(shape.heap_size(&mut sizer), size_of::<Curve>() + 2 * size_of::<usize>());
        assert_eq!(translated.heap_size(&mut sizer), 0);
    }
}

pub(super) fn resolve_shape(
    shape_outside: &StyleValueData,
    metrics: &impl BoxMetricCells,
    margin_box: CssPixelRect,
    frame: geometry::Frame,
) -> Option<Shape> {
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

    let mut radii = BorderRadii::default();
    let frame_size = FfiCssPixelSize {
        width: rect.width,
        height: rect.height,
    };
    let physical_size = if frame.is_transposed() {
        FfiCssPixelSize {
            width: frame_size.height,
            height: frame_size.width,
        }
    } else {
        frame_size
    };
    let zero = CssPixels::default();
    let physical_reference = CssPixelRect::new(zero, zero, physical_size.width, physical_size.height);
    let mut radial = false;
    if let Some(shape) = shape {
        let physical_rect = match shape.kind {
            basic_shape_kind::INSET => {
                let (left, right) = opposing_insets(
                    resolve(&shape.v3, physical_size.width),
                    resolve(&shape.v1, physical_size.width),
                    physical_size.width,
                );
                let (top, bottom) = opposing_insets(
                    resolve(&shape.v0, physical_size.height),
                    resolve(&shape.v2, physical_size.height),
                    physical_size.height,
                );
                let inset = CssPixelRect::new(
                    left,
                    top,
                    physical_size.width - left - right,
                    physical_size.height - top - bottom,
                );
                radii = inset_radii(shape, physical_reference, inset);
                inset
            }
            basic_shape_kind::CIRCLE | basic_shape_kind::ELLIPSE => {
                radial = true;
                let center = position_resolved(shape.v1.optional_data(), physical_reference);
                let (rx, ry) = if shape.kind == basic_shape_kind::CIRCLE {
                    let radius = resolve_circle_radius(shape.v0.data(), center, physical_reference);
                    (radius, radius)
                } else {
                    let radii = resolve_ellipse_radii(shape.v0.data(), center, physical_reference);
                    (radii.width.max(zero), radii.height.max(zero))
                };
                radii.values = [rx, ry, rx, ry, rx, ry, rx, ry];
                CssPixelRect::new(center.x - rx, center.y - ry, rx + rx, ry + ry)
            }
            _ => return None,
        };
        rect = frame
            .rect_from_physical(physical_rect, physical_size)
            .translated(rect.x, rect.y);
        radii = radii_in_frame(radii, frame);
    }

    // https://drafts.csswg.org/css-shapes-1/#shape-outside-property
    // A vertical edge still excludes inline content, unlike an empty or purely horizontal shape.
    let left = rect.x.max(margin_box.x);
    let right = rect.right().min(margin_box.right());
    let top = rect.y.max(margin_box.y);
    let bottom = rect.bottom().min(margin_box.bottom());
    let bounds = CssPixelRect::new(left, top, right - left, bottom - top);
    let curve = (radial || radii.has_any_radius()).then(|| {
        Arc::new(Curve {
            rect_from_bounds: rect.translated(-bounds.x, -bounds.y),
            radii,
        })
    });
    Some(Shape { bounds, curve })
}

fn resolve(value: &RetainedStyleValueData, basis: CssPixels) -> CssPixels {
    LengthPercentageRef::over(value.data()).to_px(basis)
}

fn inset_radii(shape: &BasicShapeData, reference_box: CssPixelRect, rect: CssPixelRect) -> BorderRadii {
    let StyleValueData::BorderRadiusRect(corners) = shape.v4.data() else {
        unreachable!("computed inset has a border-radius rect");
    };
    let corners = [
        &corners.top_left,
        &corners.top_right,
        &corners.bottom_right,
        &corners.bottom_left,
    ];
    let mut radii = normalize_border_radii_data(
        rect,
        reference_box,
        corners.map(|corner| border_radius_pair_of_value(corner.data())),
    );
    for corner in radii.values.as_chunks_mut::<2>().0 {
        if corner.contains(&CssPixels::default()) {
            corner.fill(CssPixels::default());
        }
    }
    radii
}

fn radii_in_frame(radii: BorderRadii, frame: geometry::Frame) -> BorderRadii {
    use geometry::Side;
    if frame.is_physical() {
        return radii;
    }
    let corners = [
        (Side::Top, Side::Left),
        (Side::Top, Side::Right),
        (Side::Bottom, Side::Right),
        (Side::Bottom, Side::Left),
    ];
    let mut values = [CssPixels::default(); 8];
    for (index, (a, b)) in corners.into_iter().enumerate() {
        let a = frame.physical_side(a);
        let b = frame.physical_side(b);
        let right = a == Side::Right || b == Side::Right;
        let bottom = a == Side::Bottom || b == Side::Bottom;
        let physical_index = match (right, bottom) {
            (false, false) => 0,
            (true, false) => 1,
            (true, true) => 2,
            (false, true) => 3,
        };
        values[index * 2] = radii.values[physical_index * 2 + 1];
        values[index * 2 + 1] = radii.values[physical_index * 2];
    }
    BorderRadii { values }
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
