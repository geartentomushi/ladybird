/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::{
    CssPixelRect, CssPixels, FfiCssPixelSize, LengthPercentageRef, geometry, keyword, used_values::BoxMetricCells,
};
use crate::css::computed_value_types::BorderValues;
use crate::css::style_value::{BasicShapeData, RetainedStyleValueData, StyleValueData};
use crate::painting::border_radii::{BorderRadii, normalize_border_radii_data};
use crate::painting::visual_context::basic_shapes::{
    basic_shape_device_path, basic_shape_kind, position_resolved, resolve_circle_radius, resolve_ellipse_radii,
    rounded_rect_path,
};
use crate::painting::visual_context::node_values::{border_radius_pair, border_radius_pair_of_value};
use libgfx_rust::WindingRule;
use libgfx_rust::path::{Path, PathProjection};
use std::mem::size_of;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    pub(super) bounds: CssPixelRect,
    contour: Option<Arc<Contour>>,
}

#[derive(Debug, PartialEq)]
enum Contour {
    Rounded {
        rect_from_bounds: CssPixelRect,
        radii: BorderRadii,
    },
    Path {
        projection: PathProjection,
        inline_clip_from_origin: [CssPixels; 2],
        inline_origin_from_bounds: CssPixels,
        block_origin_from_bounds: CssPixels,
        retry_boundaries_from_bounds: Vec<CssPixels>,
    },
}

impl Shape {
    pub(super) fn translated(&self, x: CssPixels, y: CssPixels) -> Self {
        Self {
            bounds: self.bounds.translated(x, y),
            contour: self.contour.clone(),
        }
    }

    pub(super) fn has_contour(&self) -> bool {
        self.contour.is_some()
    }

    pub(super) fn heap_size(&self, sizer: &mut crate::heap_size::HeapSizer) -> usize {
        let Some(contour) = self.contour.as_ref() else {
            return 0;
        };
        let shallow = sizer.arc_shallow(contour);
        if shallow == 0 {
            return 0;
        }
        shallow
            + match contour.as_ref() {
                Contour::Rounded { .. } => 0,
                Contour::Path {
                    projection,
                    retry_boundaries_from_bounds,
                    ..
                } => projection.heap_size() + retry_boundaries_from_bounds.capacity() * size_of::<CssPixels>(),
            }
    }

    pub(super) fn contour_inline_edges(
        &self,
        block_start: CssPixels,
        block_end: CssPixels,
    ) -> Option<(CssPixels, CssPixels)> {
        let contour = self.contour.as_deref()?;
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
        let Contour::Rounded {
            rect_from_bounds: rect,
            radii,
        } = contour
        else {
            let Contour::Path {
                projection,
                inline_clip_from_origin: [clip_left, clip_right],
                inline_origin_from_bounds,
                block_origin_from_bounds,
                ..
            } = contour
            else {
                unreachable!();
            };
            let (left, right) = projection.inline_edges(
                clip_left.to_double(),
                clip_right.to_double(),
                (start - *block_origin_from_bounds).to_double(),
                (end - *block_origin_from_bounds).to_double(),
            )?;
            let origin = bounds.x + *inline_origin_from_bounds;
            return Some((
                origin + CssPixels::nearest_value_for(left),
                origin + CssPixels::nearest_value_for(right),
            ));
        };
        let [tl_h, tl_v, tr_h, tr_v, br_h, br_v, bl_h, bl_v] = radii.values;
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

    pub(super) fn rounded_retry_boundaries(&self) -> Option<[CssPixels; 6]> {
        let Contour::Rounded {
            rect_from_bounds: rect,
            radii,
        } = self.contour.as_deref()?
        else {
            return None;
        };
        let [_, tl, _, tr, _, br, _, bl] = radii.values;
        let clamp = |at| (self.bounds.y + at).clamp(self.bounds.y, self.bounds.bottom());
        Some([
            self.bounds.y,
            clamp(rect.y + tl),
            clamp(rect.y + tr),
            clamp(rect.bottom() - bl),
            clamp(rect.bottom() - br),
            self.bounds.bottom(),
        ])
    }

    pub(super) fn next_path_boundary_after(&self, block_offset: CssPixels) -> Option<CssPixels> {
        let Contour::Path {
            retry_boundaries_from_bounds: boundaries,
            ..
        } = self.contour.as_deref()?
        else {
            return None;
        };
        let offset = block_offset - self.bounds.y;
        boundaries
            .get(boundaries.partition_point(|&boundary| boundary <= offset))
            .map(|&boundary| self.bounds.y + boundary)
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
            contour: Some(Arc::new(Contour::Rounded {
                rect_from_bounds: CssPixelRect::default(),
                radii: BorderRadii::default(),
            })),
        };
        let translated = shape.translated(CssPixels::from_integer(10), CssPixels::default());
        let mut sizer = HeapSizer::default();
        assert_eq!(
            shape.heap_size(&mut sizer),
            size_of::<Contour>() + 2 * size_of::<usize>()
        );
        assert_eq!(translated.heap_size(&mut sizer), 0);
    }

    #[test]
    fn counts_retained_path_buffers_once() {
        let mut path = Path::default();
        path.move_to(libgfx_rust::FloatPoint { x: 0.0, y: 0.0 });
        path.line_to(libgfx_rust::FloatPoint { x: 10.0, y: 0.0 });
        path.line_to(libgfx_rust::FloatPoint { x: 10.0, y: 10.0 });
        path.close();
        let projection = PathProjection::new(&path, WindingRule::Nonzero, 0.0, 10.0).unwrap();
        let retry_boundaries_from_bounds = vec![CssPixels::default(), CssPixels::from_integer(10)];
        let expected_buffers =
            projection.heap_size() + retry_boundaries_from_bounds.capacity() * size_of::<CssPixels>();
        let shape = Shape {
            bounds: CssPixelRect::default(),
            contour: Some(Arc::new(Contour::Path {
                projection,
                inline_clip_from_origin: [CssPixels::default(), CssPixels::from_integer(10)],
                inline_origin_from_bounds: CssPixels::default(),
                block_origin_from_bounds: CssPixels::default(),
                retry_boundaries_from_bounds,
            })),
        };
        assert!(expected_buffers > 2 * size_of::<CssPixels>());
        let mut sizer = HeapSizer::default();
        assert_eq!(
            shape.heap_size(&mut sizer),
            size_of::<Contour>() + 2 * size_of::<usize>() + expected_buffers
        );
        assert_eq!(shape.clone().heap_size(&mut sizer), 0);
    }
}

pub(super) fn resolve_shape(
    shape_outside: &StyleValueData,
    shape_margin: CssPixels,
    border: &BorderValues,
    has_border_shape: bool,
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

    let rect_for_edges = |[top, right, bottom, left]: [CssPixels; 4]| {
        CssPixelRect::new(
            -left,
            -top,
            left + metrics.content_inline_size() + right,
            top + metrics.content_block_size() + bottom,
        )
    };
    let border_box_edges = || {
        [
            metrics.border_box_top(false),
            metrics.border_box_right(false),
            metrics.border_box_bottom(false),
            metrics.border_box_left(false),
        ]
    };
    let mut radii = BorderRadii::default();
    let mut rect = match reference_box {
        keyword::MARGIN_BOX => margin_box,
        keyword::BORDER_BOX => rect_for_edges(border_box_edges()),
        keyword::PADDING_BOX => rect_for_edges([
            metrics.padding_top(),
            metrics.padding_right(),
            metrics.padding_bottom(),
            metrics.padding_left(),
        ]),
        keyword::CONTENT_BOX => rect_for_edges([CssPixels::default(); 4]),
        keyword::HALF_BORDER_BOX => {
            // https://drafts.csswg.org/css-shapes-1/#valdef-shape-box-half-border-box
            let [top, right, bottom, left] = [
                metrics.border_top(),
                metrics.border_right(),
                metrics.border_bottom(),
                metrics.border_left(),
            ]
            .map(|width| width.scaled(0.5));
            let edges = border_box_edges();
            if shape.is_none() && !has_border_shape {
                let border_rect = rect_for_edges(edges);
                let (width, height) = if frame.is_transposed() {
                    (border_rect.height, border_rect.width)
                } else {
                    (border_rect.width, border_rect.height)
                };
                let physical_border = CssPixelRect::new(CssPixels::default(), CssPixels::default(), width, height);
                radii = radii_in_frame(
                    normalize_border_radii_data(
                        physical_border,
                        physical_border,
                        [
                            border_radius_pair(&border.border_top_left_radius),
                            border_radius_pair(&border.border_top_right_radius),
                            border_radius_pair(&border.border_bottom_right_radius),
                            border_radius_pair(&border.border_bottom_left_radius),
                        ],
                    ),
                    frame,
                )
                .shrunken(top, right, bottom, left);
            }
            rect_for_edges([edges[0] - top, edges[1] - right, edges[2] - bottom, edges[3] - left])
        }
        _ => return None,
    };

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
            basic_shape_kind::POLYGON | basic_shape_kind::PATH | basic_shape_kind::SHAPE => {
                let (path, fill_rule) = basic_shape_device_path(shape, physical_reference, 1.0);
                let path = path_in_frame(path, rect, frame);
                return Some(resolve_path_contour(path, fill_rule, rect, margin_box, shape_margin));
            }
            _ => return None,
        };
        rect = frame
            .rect_from_physical(physical_rect, physical_size)
            .translated(rect.x, rect.y);
        radii = radii_in_frame(radii, frame);
    }

    if shape_margin > zero && rect.width >= zero && rect.height >= zero {
        let degenerate_rect = rect.width == zero || rect.height == zero;
        if (degenerate_rect || (radial && radii.values[0] == radii.values[1]))
            && i64::from(rect.width.max(rect.height).raw_value()) + 2 * i64::from(shape_margin.raw_value())
                <= i64::from(i32::MAX)
        {
            rect = CssPixelRect::new(
                rect.x - shape_margin,
                rect.y - shape_margin,
                rect.width + shape_margin + shape_margin,
                rect.height + shape_margin + shape_margin,
            );
            if degenerate_rect {
                radii.values.fill(shape_margin);
            } else {
                radii.values.iter_mut().for_each(|radius| *radius += shape_margin);
            }
        } else {
            for corner in radii.values.as_chunks_mut::<2>().0 {
                if corner.contains(&zero) {
                    corner.fill(zero);
                }
            }
            let path = rounded_rect_path(0.0, rect.width.to_float(), rect.height.to_float(), 0.0, radii);
            return Some(resolve_path_contour(
                path,
                WindingRule::Nonzero,
                rect,
                margin_box,
                shape_margin,
            ));
        }
    }
    let bounds = clip_to_margin_box(rect, margin_box);
    let contour = (radial || radii.has_any_radius()).then(|| {
        Arc::new(Contour::Rounded {
            rect_from_bounds: rect.translated(-bounds.x, -bounds.y),
            radii,
        })
    });
    Some(Shape { bounds, contour })
}

fn path_in_frame(path: Path, reference_rect: CssPixelRect, frame: geometry::Frame) -> Path {
    if frame.is_transposed() {
        let inline_scale = if frame.horizontal_axis_is_reversed() { -1.0 } else { 1.0 };
        let block_scale = if frame.vertical_axis_is_reversed() { -1.0 } else { 1.0 };
        path.copy_transformed([
            0.0,
            block_scale,
            inline_scale,
            0.0,
            if inline_scale < 0.0 {
                reference_rect.width.to_float()
            } else {
                0.0
            },
            if block_scale < 0.0 {
                reference_rect.height.to_float()
            } else {
                0.0
            },
        ])
    } else {
        path
    }
}

fn resolve_path_contour(
    path: Path,
    fill_rule: WindingRule,
    reference_rect: CssPixelRect,
    margin_box: CssPixelRect,
    shape_margin: CssPixels,
) -> Shape {
    let Some(projection) = PathProjection::with_margin(
        &path,
        fill_rule,
        (margin_box.y - reference_rect.y).to_double(),
        (margin_box.bottom() - reference_rect.y).to_double(),
        shape_margin.to_double(),
    ) else {
        return Shape {
            bounds: CssPixelRect::default(),
            contour: None,
        };
    };
    let [left, top, right, bottom] = projection.bounds();
    let left = CssPixels::nearest_value_for(left + reference_rect.x.to_double()).max(margin_box.x);
    let top = CssPixels::nearest_value_for(top + reference_rect.y.to_double()).max(margin_box.y);
    let right = CssPixels::nearest_value_for(right + reference_rect.x.to_double()).min(margin_box.right());
    let bottom = CssPixels::nearest_value_for(bottom + reference_rect.y.to_double()).min(margin_box.bottom());
    let bounds = CssPixelRect::new(left, top, right - left, bottom - top);
    if bounds.width < CssPixels::default() || bounds.height <= CssPixels::default() {
        return Shape { bounds, contour: None };
    }
    let inline_origin_from_bounds = reference_rect.x - bounds.x;
    let block_origin_from_bounds = reference_rect.y - bounds.y;
    let mut retry_boundaries_from_bounds = Vec::new();
    retry_boundaries_from_bounds.push(CssPixels::default());
    retry_boundaries_from_bounds.extend(projection.block_boundaries().iter().filter_map(|&boundary| {
        let offset = CssPixels::nearest_value_for(boundary) + block_origin_from_bounds;
        (offset > CssPixels::default() && offset < bounds.height).then_some(offset)
    }));
    retry_boundaries_from_bounds.push(bounds.height);
    retry_boundaries_from_bounds.dedup();
    Shape {
        bounds,
        contour: Some(Arc::new(Contour::Path {
            projection,
            inline_clip_from_origin: [margin_box.x - reference_rect.x, margin_box.right() - reference_rect.x],
            inline_origin_from_bounds,
            block_origin_from_bounds,
            retry_boundaries_from_bounds,
        })),
    }
}

fn clip_to_margin_box(rect: CssPixelRect, margin_box: CssPixelRect) -> CssPixelRect {
    // https://drafts.csswg.org/css-shapes-1/#shape-outside-property
    // A vertical edge still excludes inline content, unlike an empty or purely horizontal shape.
    let left = rect.x.max(margin_box.x);
    let right = rect.right().min(margin_box.right());
    let top = rect.y.max(margin_box.y);
    let bottom = rect.bottom().min(margin_box.bottom());
    CssPixelRect::new(left, top, right - left, bottom - top)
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
