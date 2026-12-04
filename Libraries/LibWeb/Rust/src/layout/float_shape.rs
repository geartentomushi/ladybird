/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::{
    CssPixelRect, CssPixels, FfiCssPixelSize, LengthPercentageRef, geometry, keyword, used_values::BoxMetricCells,
};
use crate::css::computed_value_types::BorderValues;
use crate::css::style::pointer_key::{PointerKey, PointerLookup};
use crate::css::style_value::{BasicShapeData, RetainedStyleValueData, StyleValueData};
use crate::painting::border_radii::{BorderRadii, normalize_border_radii_data};
use crate::painting::display_list::recorder::ColorStops;
use crate::painting::record::paint::gradient_resolution::{ResolvedGradientPaint, resolve_gradient_shape_stops};
use crate::painting::visual_context::basic_shapes::{
    basic_shape_device_path, basic_shape_kind, position_resolved, resolve_circle_radius, resolve_ellipse_radii,
    rounded_rect_path,
};
use crate::painting::visual_context::node_values::{border_radius_pair, border_radius_pair_of_value};
use libgfx_rust::WindingRule;
use libgfx_rust::color::Color;
use libgfx_rust::image_frame::{AlphaRowIndex, ImageFrameHandle};
use libgfx_rust::path::{Path, PathProjection, SlidingEdge};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    pub(super) bounds: CssPixelRect,
    contour: Option<Arc<Contour>>,
}

type ProjectionQuery = PointerKey<Arc<TrackedGradientProjection>, [i32; 4]>;

#[derive(Default)]
pub(super) struct GradientLineEdges(super::HashMap<ProjectionQuery, Option<(CssPixels, CssPixels)>>);

pub(super) struct SlidingFloatEdges<'a> {
    edges: Vec<SlidingEdge<'a>>,
    inline_shift: CssPixels,
    block_origin: CssPixels,
}

impl SlidingFloatEdges<'_> {
    pub(super) fn collect_events(&self, first: CssPixels, last: CssPixels, events: &mut Vec<i32>) {
        let scale = 1.0 / CssPixels::from_raw(1).to_double();
        let origin = f64::from(self.block_origin.raw_value());
        for event in self.edges.iter().flat_map(SlidingEdge::events) {
            let at = (event * scale + origin).floor() as i32;
            // Include the event itself and the first layout unit strictly after it.
            for start in [at, at.saturating_add(1)] {
                if start > first.raw_value() && start <= last.raw_value() && !events.contains(&start) {
                    events.push(start);
                }
            }
        }
    }

    pub(super) fn include_edges(&self, first: CssPixels, at: CssPixels, [decreasing, increasing]: &mut [CssPixels; 2]) {
        let first = (first - self.block_origin).to_double();
        let at = (at - self.block_origin).to_double();
        for edge in &self.edges {
            let upper = CssPixels::nearest_value_for(edge.inline_upper_bound()) + self.inline_shift;
            if upper < (*decreasing).min(*increasing) {
                break;
            }
            let target = if edge.increasing(first) {
                &mut *increasing
            } else {
                &mut *decreasing
            };
            if upper >= *target
                && let Some(value) = edge.at(at)
            {
                let intrusion = CssPixels::nearest_value_for(value) + self.inline_shift;
                *target = (*target).max(intrusion);
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Contour {
    Raster(RasterContour),
    Rounded {
        rect_from_bounds: CssPixelRect,
        radii: BorderRadii,
    },
    Path {
        projection: ContourProjection,
        inline_clip_from_origin: [CssPixels; 2],
        inline_origin_from_bounds: CssPixels,
        block_origin_from_bounds: CssPixels,
    },
}

#[derive(Debug)]
enum ContourProjection {
    Path(Arc<PathProjection>),
    Gradient {
        key: Arc<GradientContourKey>,
        active: Option<Arc<TrackedGradientProjection>>,
    },
}

impl PartialEq for ContourProjection {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Path(a), Self::Path(b)) => a == b,
            (Self::Gradient { key: a, .. }, Self::Gradient { key: b, .. }) => a == b,
            _ => false,
        }
    }
}

impl ContourProjection {
    fn active(&self) -> &PathProjection {
        match self {
            Self::Path(projection) => projection,
            Self::Gradient { active, .. } => &active.as_ref().expect("only active floats query their projection").path,
        }
    }
}

impl Contour {
    fn heap_size(&self, sizer: &mut crate::heap_size::HeapSizer) -> usize {
        match self {
            Self::Raster(raster) => {
                let bytes = sizer.arc_shallow(&raster.index);
                if bytes == 0 {
                    0
                } else {
                    bytes + raster.index.heap_size()
                }
            }
            Self::Rounded { .. } => 0,
            Self::Path { projection, .. } => match projection {
                ContourProjection::Path(projection) => {
                    let shallow = sizer.arc_shallow(projection);
                    shallow + if shallow == 0 { 0 } else { projection.heap_size() }
                }
                ContourProjection::Gradient { key, active } => {
                    let shallow = sizer.arc_shallow(key);
                    shallow
                        + if shallow == 0 {
                            0
                        } else {
                            size_of_val(key.stops.as_ref())
                        }
                        + active.as_ref().map_or(0, |projection| {
                            let shallow = sizer.arc_shallow(projection);
                            shallow + if shallow == 0 { 0 } else { projection.path.heap_size() }
                        })
                }
            },
        }
    }
}

impl Shape {
    pub(super) fn empty() -> Self {
        Self {
            bounds: CssPixelRect::default(),
            contour: None,
        }
    }

    pub(super) fn translated(&self, x: CssPixels, y: CssPixels) -> Self {
        Self {
            bounds: self.bounds.translated(x, y),
            contour: self.contour.clone(),
        }
    }

    pub(super) fn has_contour(&self) -> bool {
        self.contour.is_some()
    }

    pub(super) fn without_active_projection(&self) -> Self {
        self.with_gradient_projection(|_| None, true)
    }

    pub(super) fn with_active_projection(&self, pass: super::LayoutPass<'_>) -> Self {
        self.with_gradient_projection(
            |key| {
                Some(
                    key.projection(pass)
                        .ok()
                        .flatten()
                        .expect("a successful contour can be rebuilt"),
                )
            },
            false,
        )
    }

    pub(super) fn remember_active_projection(&self, pass: super::LayoutPass<'_>) {
        if let Some(Contour::Path {
            projection:
                ContourProjection::Gradient {
                    active: Some(projection),
                    ..
                },
            ..
        }) = self.contour.as_deref()
        {
            pass.gradient_contours().remember(projection);
        }
    }

    fn with_gradient_projection(
        &self,
        active: impl FnOnce(&Arc<GradientContourKey>) -> Option<Arc<TrackedGradientProjection>>,
        was_active: bool,
    ) -> Self {
        let Some(Contour::Path {
            projection: ContourProjection::Gradient { key, active: current },
            inline_clip_from_origin,
            inline_origin_from_bounds,
            block_origin_from_bounds,
        }) = self.contour.as_deref()
        else {
            return self.clone();
        };
        if current.is_some() != was_active {
            return self.clone();
        }
        Self {
            bounds: self.bounds,
            contour: Some(Arc::new(Contour::Path {
                projection: ContourProjection::Gradient {
                    key: key.clone(),
                    active: active(key),
                },
                inline_clip_from_origin: *inline_clip_from_origin,
                inline_origin_from_bounds: *inline_origin_from_bounds,
                block_origin_from_bounds: *block_origin_from_bounds,
            })),
        }
    }

    pub(super) fn has_gradient_projection(&self) -> bool {
        matches!(
            self.contour.as_deref(),
            Some(Contour::Path {
                projection: ContourProjection::Gradient { .. },
                ..
            })
        )
    }

    pub(super) fn reaches_line(&self, start: CssPixels, end: CssPixels) -> bool {
        self.bounds.width >= CssPixels::default()
            && self.bounds.height > CssPixels::default()
            && start < self.bounds.bottom()
            && (end > self.bounds.y || (start >= end && end == self.bounds.y))
    }

    pub(super) fn heap_size(&self, sizer: &mut crate::heap_size::HeapSizer) -> usize {
        let Some(contour) = self.contour.as_ref() else {
            return 0;
        };
        let shallow = sizer.arc_shallow(contour);
        if shallow == 0 {
            return 0;
        }
        shallow + contour.heap_size(sizer)
    }

    #[cfg(test)]
    fn contour_inline_edges(&self, block_start: CssPixels, block_end: CssPixels) -> Option<(CssPixels, CssPixels)> {
        self.contour_inline_edges_with_cache(block_start, block_end, &mut GradientLineEdges::default())
    }

    pub(super) fn contour_inline_edges_with_cache(
        &self,
        block_start: CssPixels,
        block_end: CssPixels,
        cache: &mut GradientLineEdges,
    ) -> Option<(CssPixels, CssPixels)> {
        let contour = self.contour.as_deref()?;
        let bounds = self.bounds;
        if !self.reaches_line(block_start, block_end) {
            return None;
        }
        let start = block_start.max(bounds.y) - bounds.y;
        let end = block_end.max(block_start).min(bounds.bottom()) - bounds.y;
        if let Contour::Raster(raster) = contour {
            return raster
                .inline_edges(start, end)
                .map(|[left, right]| (bounds.x + left, bounds.x + right));
        }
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
            let query = [
                *clip_left,
                *clip_right,
                start - *block_origin_from_bounds,
                end - *block_origin_from_bounds,
            ];
            let project = || {
                let [left, right, start, end] = query.map(|value| value.to_double());
                projection
                    .active()
                    .inline_edges(left, right, start, end)
                    .map(|(left, right)| (CssPixels::nearest_value_for(left), CssPixels::nearest_value_for(right)))
            };
            let (left, right) = if let ContourProjection::Gradient {
                active: Some(active), ..
            } = projection
            {
                let query = query.map(|value| value.raw_value());
                let lookup = PointerLookup::new(active, query);
                if let Some(edges) = cache.0.get(&lookup) {
                    *edges
                } else {
                    let edges = project();
                    cache.0.insert(PointerKey::new(active, query), edges);
                    edges
                }
            } else {
                project()
            }?;
            let origin = bounds.x + *inline_origin_from_bounds;
            return Some((origin + left, origin + right));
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

    pub(super) fn allows_sliding_edges(&self) -> bool {
        let Some(Contour::Path {
            projection: ContourProjection::Path(projection),
            inline_clip_from_origin,
            ..
        }) = self.contour.as_deref()
        else {
            return false;
        };
        projection.allows_sliding_edges(inline_clip_from_origin.map(CssPixels::to_double))
    }

    pub(super) fn sliding_edges(
        &self,
        inline_edge: CssPixels,
        band: [CssPixels; 2],
        height: CssPixels,
        right_edge: bool,
    ) -> Option<SlidingFloatEdges<'_>> {
        let Some(Contour::Path {
            projection: ContourProjection::Path(projection),
            inline_clip_from_origin,
            inline_origin_from_bounds,
            block_origin_from_bounds,
        }) = self.contour.as_deref()
        else {
            return None;
        };
        let block_origin = self.bounds.y + *block_origin_from_bounds;
        let inline_origin = self.bounds.x + *inline_origin_from_bounds;
        let edges = projection.sliding_edges(
            inline_clip_from_origin.map(CssPixels::to_double),
            [self.bounds.y, self.bounds.bottom()].map(|value| (value - block_origin).to_double()),
            band.map(|value| (value - block_origin).to_double()),
            height.to_double(),
            right_edge,
        )?;
        let inline_shift = if right_edge {
            inline_origin - inline_edge
        } else {
            inline_edge - inline_origin
        };
        Some(SlidingFloatEdges {
            edges,
            inline_shift,
            block_origin,
        })
    }

    pub(super) fn next_path_boundary_after(&self, block_offset: CssPixels) -> Option<CssPixels> {
        let offset = block_offset - self.bounds.y;
        if let Contour::Raster(raster) = self.contour.as_deref()? {
            if offset < CssPixels::default() {
                return Some(self.bounds.y);
            }
            return (offset < self.bounds.height).then(|| {
                self.bounds.y
                    + raster
                        .next_boundary_after(offset)
                        .unwrap_or(self.bounds.height)
                        .min(self.bounds.height)
            });
        }
        let Contour::Path {
            projection,
            block_origin_from_bounds,
            ..
        } = self.contour.as_deref()?
        else {
            return None;
        };
        if offset < CssPixels::default() {
            return Some(self.bounds.y);
        }
        if offset >= self.bounds.height {
            return None;
        }
        let boundary_offset = |boundary| CssPixels::nearest_value_for(boundary) + *block_origin_from_bounds;
        let boundaries = projection.active().block_boundaries();
        let next = boundaries.get(boundaries.partition_point(|&boundary| boundary_offset(boundary) <= offset));
        Some(
            self.bounds.y
                + next.map_or(self.bounds.height, |&boundary| {
                    boundary_offset(boundary).min(self.bounds.height)
                }),
        )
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
    fn identical_gradient_contents_share_projection_only_within_the_same_memo_scope() {
        let key = |color| GradientContourKey {
            geometry: GradientGeometryKey::Linear([90.0_f32, 0.0, 0.1].map(f32::to_bits)),
            repeating: true,
            stops: GradientContourKey::alpha_stops(&ColorStops {
                colors: vec![color, Color::TRANSPARENT],
                positions: vec![0.0, 1.0],
                repeating: true,
            }),
            size: [6400, 6400],
            threshold: 0.0_f64.to_bits(),
            margin: 0,
            writing_mode: 0,
            is_left_float: true,
        };
        let build = || {
            let mut path = Path::default();
            append_polygon(&mut path, &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
            Ok(PathProjection::new(&path, WindingRule::Nonzero, 0.0, 1.0))
        };

        let arena = super::super::layout_node_arena::LayoutNodeArena::new();
        let scratch = super::super::run_state::LayoutScratch::default();
        let host_findings = super::super::run_state::HostFindingsSink::default();
        let pass = super::super::LayoutPass::for_test(&arena, &scratch, &host_findings);
        let first = pass
            .gradient_contours()
            .projection(Arc::new(key(Color::from_rgb(0, 0, 0))), build)
            .ok()
            .flatten()
            .unwrap();
        let identical = pass
            .gradient_contours()
            .projection(Arc::new(key(Color::from_rgb(255, 0, 0))), || {
                panic!("identical alpha should not build again")
            })
            .ok()
            .flatten()
            .unwrap();
        assert!(Arc::ptr_eq(&first, &identical));

        let mut changed = key(Color::from_rgb(0, 0, 0));
        changed.size[0] += 64;
        let changed = pass
            .gradient_contours()
            .projection(Arc::new(changed), build)
            .ok()
            .flatten()
            .unwrap();
        assert!(!Arc::ptr_eq(&first, &changed));

        pass.lay_out_discarded_run(|discarded| {
            let cold = discarded
                .gradient_contours()
                .projection(Arc::new(key(Color::from_rgb(0, 0, 0))), build)
                .ok()
                .flatten()
                .unwrap();
            assert!(!Arc::ptr_eq(&first, &cold));
        });
        let weak = Arc::downgrade(&first);
        drop(first);
        drop(identical);
        pass.gradient_contours().recent.lock().unwrap().clear();
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn stored_float_shape_rebuilds_its_projection_without_retaining_it() {
        let key = Arc::new(GradientContourKey {
            geometry: GradientGeometryKey::Linear([90.0_f32, 0.0, 0.5].map(f32::to_bits)),
            repeating: true,
            stops: Box::new([
                (0.0_f32.to_bits(), 255),
                (0.5_f32.to_bits(), 255),
                (0.5_f32.to_bits(), 0),
                (1.0_f32.to_bits(), 0),
            ]),
            size: [6400, 6400],
            threshold: 0.0_f64.to_bits(),
            margin: 0,
            writing_mode: 0,
            is_left_float: true,
        });
        let arena = super::super::layout_node_arena::LayoutNodeArena::new();
        let scratch = super::super::run_state::LayoutScratch::default();
        let host_findings = super::super::run_state::HostFindingsSink::default();
        let pass = super::super::LayoutPass::for_test(&arena, &scratch, &host_findings);
        let projection = key.projection(pass).ok().flatten().unwrap();
        let weak = Arc::downgrade(&projection);
        let size = CssPixels::from_integer(100);
        let shape = shape_from_projection(
            ContourProjection::Gradient {
                key,
                active: Some(projection),
            },
            CssPixelRect::default(),
            CssPixelRect::new(CssPixels::default(), CssPixels::default(), size, size),
        );
        let edges = shape.contour_inline_edges(CssPixels::default(), size);
        assert!(edges.is_some());
        let stored = shape.without_active_projection();
        assert_eq!(shape, stored);
        drop(shape);
        pass.gradient_contours().recent.lock().unwrap().clear();
        assert!(weak.upgrade().is_none());
        let restored = stored.with_active_projection(pass);
        assert_eq!(restored.contour_inline_edges(CssPixels::default(), size), edges);
    }

    #[test]
    fn raster_retry_boundaries_apply_margin_before_rounding() {
        let unit = CssPixels::from_raw(1);
        assert_eq!(
            raster_retry_boundaries(unit.to_double() / 2.0, unit.to_double()),
            [CssPixels::default(), unit, CssPixels::from_raw(2)]
        );
    }

    #[test]
    fn raster_retry_boundaries_do_not_probe_before_the_edge() {
        let unit = CssPixels::from_raw(1).to_double();
        let boundaries = raster_retry_boundaries(5.25 * unit, 2.0 * unit);
        assert_eq!(boundaries.map(CssPixels::raw_value), [4, 6, 8]);
    }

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
        let projection = Arc::new(PathProjection::new(&path, WindingRule::Nonzero, 0.0, 10.0).unwrap());
        let expected_buffers = size_of::<PathProjection>() + 2 * size_of::<usize>() + projection.heap_size();
        let shape = Shape {
            bounds: CssPixelRect::default(),
            contour: Some(Arc::new(Contour::Path {
                projection: ContourProjection::Path(projection),
                inline_clip_from_origin: [CssPixels::default(), CssPixels::from_integer(10)],
                inline_origin_from_bounds: CssPixels::default(),
                block_origin_from_bounds: CssPixels::default(),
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

#[derive(Debug)]
struct RasterContour {
    index: Arc<AlphaRowIndex>,
    size: [f64; 2],
    reversed: [bool; 2],
    clip: [f64; 2],
    margin: CssPixels,
    origin_from_bounds: [CssPixels; 2],
}

impl PartialEq for RasterContour {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.index, &other.index)
            && self.size == other.size
            && self.reversed == other.reversed
            && self.clip == other.clip
            && self.margin == other.margin
            && self.origin_from_bounds == other.origin_from_bounds
    }
}

impl RasterContour {
    fn inline_edges(&self, start: CssPixels, end: CssPixels) -> Option<[CssPixels; 2]> {
        let band = [start, end].map(|value| (value - self.origin_from_bounds[1]).to_double());
        let reverse = |range: [f64; 2], axis| [self.size[axis] - range[1], self.size[axis] - range[0]];
        let clip = if self.reversed[0] {
            reverse(self.clip, 0)
        } else {
            self.clip
        };
        let band = if self.reversed[1] { reverse(band, 1) } else { band };
        let edges = self
            .index
            .inline_edges(self.size, clip, band, self.margin.to_double(), self.reversed[1])?;
        let edges = if self.reversed[0] { reverse(edges, 0) } else { edges };
        Some(edges.map(|edge| CssPixels::nearest_value_for(edge) + self.origin_from_bounds[0]))
    }

    fn next_boundary_after(&self, offset: CssPixels) -> Option<CssPixels> {
        let count = self.index.boundary_count();
        let boundary_at = |index, shift| {
            let source = if self.reversed[1] { count - 1 - index } else { index };
            let position = self.block_edge(self.index.boundary(source));
            raster_retry_boundaries(position, self.margin.to_double())[shift] + self.origin_from_bounds[1]
        };
        (0..3)
            .filter_map(|shift| {
                let (mut first, mut end) = (0, count);
                while first < end {
                    let mid = first + (end - first) / 2;
                    if boundary_at(mid, shift) <= offset {
                        first = mid + 1;
                    } else {
                        end = mid;
                    }
                }
                (first < count).then(|| boundary_at(first, shift))
            })
            .min()
    }

    fn block_edge(&self, source: usize) -> f64 {
        let row = if self.reversed[1] {
            self.index.dimensions()[1] - source
        } else {
            source
        };
        self.index.block_edge(row, self.size[1])
    }
}

pub(super) fn resolve_raster_shape(
    image: &ImageFrameHandle,
    threshold: f64,
    shape_margin: CssPixels,
    metrics: &impl BoxMetricCells,
    margin_box: CssPixelRect,
    frame: geometry::Frame,
) -> Option<Shape> {
    let size = [metrics.content_inline_size(), metrics.content_block_size()].map(CssPixels::to_double);
    if size.iter().any(|&extent| extent <= 0.0)
        || margin_box.width < CssPixels::default()
        || image.width() <= 0
        || image.height() <= 0
    {
        return Some(Shape::empty());
    }
    // When the shared index budget is full, wrap around the float's box as for an unavailable image.
    let index = image.alpha_row_index(threshold, frame.is_transposed())?;
    Some(resolve_indexed_shape(index, shape_margin, metrics, margin_box, frame))
}

pub(super) fn resolve_indexed_shape(
    index: Arc<AlphaRowIndex>,
    shape_margin: CssPixels,
    metrics: &impl BoxMetricCells,
    margin_box: CssPixelRect,
    frame: geometry::Frame,
) -> Shape {
    let size = [metrics.content_inline_size(), metrics.content_block_size()].map(CssPixels::to_double);
    if size.iter().any(|&extent| extent <= 0.0) || margin_box.width < CssPixels::default() {
        return Shape::empty();
    }
    let transpose = frame.is_transposed();
    let reversed = [
        transpose && frame.horizontal_axis_is_reversed(),
        transpose && frame.vertical_axis_is_reversed(),
    ];
    let clip = [margin_box.x, margin_box.right()].map(CssPixels::to_double);
    let mut raster = RasterContour {
        index,
        size,
        reversed,
        clip,
        margin: shape_margin,
        origin_from_bounds: [CssPixels::default(); 2],
    };
    let bounds = raster
        .index
        .bounds()
        .and_then(|(_, block)| {
            let [top, bottom] = if reversed[1] { [block[1], block[0]] } else { block };
            let [top, bottom] = [top, bottom].map(|row| raster.block_edge(row));
            let unit = CssPixels::from_raw(1).to_double();
            let top = ((top - shape_margin.to_double()) / unit).floor() * unit;
            let bottom = ((bottom + shape_margin.to_double()) / unit).ceil() * unit;
            let top = CssPixels::nearest_value_for(top).max(margin_box.y);
            let bottom = CssPixels::nearest_value_for(bottom).min(margin_box.bottom());
            if top >= bottom {
                return None;
            }
            let [left, right] = raster.inline_edges(margin_box.y, margin_box.bottom())?;
            Some(CssPixelRect::new(left, top, right - left, bottom - top))
        })
        .unwrap_or_default();
    raster.origin_from_bounds = [-bounds.x, -bounds.y];
    Shape {
        bounds,
        contour: Some(Arc::new(Contour::Raster(raster))),
    }
}

fn raster_retry_boundaries(position: f64, margin: f64) -> [CssPixels; 3] {
    let unit = CssPixels::from_raw(1).to_double();
    [position - margin, position, position + margin]
        .map(|edge| CssPixels::nearest_value_for((edge / unit).ceil() * unit))
}

#[derive(Debug, Eq, Hash, PartialEq)]
struct GradientContourKey {
    geometry: GradientGeometryKey,
    repeating: bool,
    stops: Box<[(u32, u8)]>,
    size: [i32; 2],
    threshold: u64,
    margin: i32,
    writing_mode: u8,
    is_left_float: bool,
}

#[derive(Debug, Eq, Hash, PartialEq)]
enum GradientGeometryKey {
    Linear([u32; 3]),
    Conic([u32; 3], [i32; 2]),
    Radial([i32; 4]),
}

impl GradientContourKey {
    fn alpha_stops(stops: &ColorStops) -> Box<[(u32, u8)]> {
        stops
            .positions
            .iter()
            .zip(&stops.colors)
            .map(|(position, color)| (position.to_bits(), color.alpha()))
            .collect()
    }

    fn projection(self: &Arc<Self>, pass: super::LayoutPass<'_>) -> GradientProjection {
        pass.gradient_contours().projection(self.clone(), || {
            let (positions, colors) = self
                .stops
                .iter()
                .map(|&(bits, alpha)| (f32::from_bits(bits), Color::from_rgba(0, 0, 0, alpha)))
                .unzip();
            let stops = ColorStops {
                positions,
                colors,
                repeating: self.repeating,
            };
            let [inline, block] = self.size.map(CssPixels::from_raw);
            let frame = geometry::Frame::of(self.writing_mode);
            let size = frame.size_to_physical(inline, block);
            let margin = CssPixels::from_raw(self.margin);
            let remaining_work = MAX_GRADIENT_WORK
                .checked_sub((stops.positions.len() as u64).saturating_mul(GRADIENT_STOP_WORK))
                .ok_or(OverBudget)?;
            let path = gradient_path(
                &self.geometry,
                &stops,
                f64::from_bits(self.threshold),
                margin,
                size,
                remaining_work,
            )
            .ok_or(OverBudget)?;
            let reference = CssPixelRect::new(CssPixels::default(), CssPixels::default(), inline, block);
            Ok(PathProjection::with_margin(
                &path_in_frame(path, reference, frame),
                WindingRule::Nonzero,
                f64::NEG_INFINITY,
                f64::INFINITY,
                margin.to_double(),
            ))
        })
    }
}

fn gradient_parameters(gradient: &ResolvedGradientPaint) -> (GradientGeometryKey, &ColorStops) {
    match gradient {
        ResolvedGradientPaint::Linear(data) => (
            GradientGeometryKey::Linear(
                [data.gradient_angle, data.first_stop_position, data.repeat_length].map(f32::to_bits),
            ),
            &data.color_stops,
        ),
        ResolvedGradientPaint::Conic { data, position } => (
            GradientGeometryKey::Conic(
                [data.start_angle, data.first_stop_position, data.repeat_length].map(f32::to_bits),
                [position.x.raw_value(), position.y.raw_value()],
            ),
            &data.color_stops,
        ),
        ResolvedGradientPaint::Radial { data, center, size } => (
            GradientGeometryKey::Radial([
                center.x.raw_value(),
                center.y.raw_value(),
                size.width.raw_value(),
                size.height.raw_value(),
            ]),
            &data.color_stops,
        ),
    }
}

#[derive(Debug, Default)]
struct GradientProjectionCounts {
    live: AtomicUsize,
    peak: AtomicUsize,
    builds: AtomicUsize,
}

#[derive(Debug)]
struct TrackedGradientProjection {
    path: PathProjection,
    counts: Arc<GradientProjectionCounts>,
}

impl Drop for TrackedGradientProjection {
    fn drop(&mut self) {
        self.counts.live.fetch_sub(1, Relaxed);
    }
}

type GradientProjection = Result<Option<Arc<TrackedGradientProjection>>, OverBudget>;
type GradientContour = Arc<Mutex<Weak<TrackedGradientProjection>>>;

#[derive(Default)]
pub(super) struct GradientContours {
    entries: Mutex<HashMap<Arc<GradientContourKey>, GradientContour>>,
    counts: Arc<GradientProjectionCounts>,
    recent: Mutex<VecDeque<Arc<TrackedGradientProjection>>>,
}

impl GradientContours {
    fn projection(
        &self,
        key: Arc<GradientContourKey>,
        build: impl FnOnce() -> Result<Option<PathProjection>, OverBudget>,
    ) -> GradientProjection {
        let entry = {
            let mut entries = self.entries.lock().unwrap();
            if entries.len() == entries.capacity() {
                entries.retain(|_, entry| Arc::strong_count(entry) > 1 || entry.lock().unwrap().strong_count() > 0);
                if entries.len() > entries.capacity() / 2 {
                    let additional = entries.len();
                    entries.reserve(additional);
                }
            }
            entries.entry(key).or_default().clone()
        };
        let mut cached = entry.lock().unwrap();
        if let Some(projection) = cached.upgrade() {
            self.remember(&projection);
            return Ok(Some(projection));
        }
        self.counts.builds.fetch_add(1, Relaxed);
        let result = build()?.map(|path| {
            let live = self.counts.live.fetch_add(1, Relaxed) + 1;
            self.counts.peak.fetch_max(live, Relaxed);
            Arc::new(TrackedGradientProjection {
                path,
                counts: self.counts.clone(),
            })
        });
        if let Some(projection) = &result {
            *cached = Arc::downgrade(projection);
            self.remember(projection);
        }
        Ok(result)
    }

    fn remember(&self, projection: &Arc<TrackedGradientProjection>) {
        let mut recent = self.recent.lock().unwrap();
        if let Some(index) = recent.iter().position(|entry| Arc::ptr_eq(entry, projection)) {
            recent.remove(index);
        } else if recent.len() == 8 {
            recent.pop_front();
        }
        recent.push_back(projection.clone());
    }

    pub(super) fn clear_and_count(&mut self) -> (usize, usize, usize) {
        self.recent.get_mut().unwrap().clear();
        let live = self.counts.live.load(Relaxed);
        let peak = self.counts.peak.swap(live, Relaxed);
        self.entries.get_mut().unwrap().clear();
        (live, peak, self.counts.builds.swap(0, Relaxed))
    }
}

#[derive(Clone, Copy)]
struct OverBudget;

pub(super) fn resolve_gradient_shape(
    image: &StyleValueData,
    is_left_float: bool,
    style: super::StyleValues<'_>,
    shape_margin: CssPixels,
    metrics: &impl BoxMetricCells,
    margin_box: CssPixelRect,
    pass: super::LayoutPass<'_>,
) -> Option<Shape> {
    let frame = pass.frame;
    let inline = metrics.content_inline_size();
    let block = metrics.content_block_size();
    if inline <= CssPixels::default() || block <= CssPixels::default() {
        return Some(Shape::empty());
    }
    let size = frame.size_to_physical(inline, block);
    let reference = CssPixelRect::new(CssPixels::default(), CssPixels::default(), inline, block);
    let repeating_stops = match image {
        StyleValueData::LinearGradient(data) if data.repeating => data.color_stop_list.as_slice(),
        StyleValueData::RadialGradient(data) if data.repeating => data.color_stop_list.as_slice(),
        StyleValueData::ConicGradient(data) if data.repeating => data.color_stop_list.as_slice(),
        _ => &[],
    };
    MAX_GRADIENT_WORK.checked_sub((repeating_stops.len() as u64).saturating_mul(GRADIENT_STOP_WORK))?;
    let threshold = style.misc_layout().shape_image_threshold;
    let gradient = resolve_gradient_shape_stops(*style, image, size.into());
    let (geometry, stops) = gradient_parameters(&gradient);
    if repeating_stops.is_empty() {
        return Some(resolve_path_contour(
            path_in_frame(
                gradient_path(&geometry, stops, threshold, shape_margin, size, MAX_GRADIENT_WORK)?,
                reference,
                frame,
            ),
            WindingRule::Nonzero,
            CssPixelRect::default(),
            margin_box,
            shape_margin,
        ));
    }
    let key = Arc::new(GradientContourKey {
        geometry,
        repeating: stops.repeating,
        stops: GradientContourKey::alpha_stops(stops),
        size: [inline.raw_value(), block.raw_value()],
        threshold: threshold.to_bits(),
        margin: shape_margin.raw_value(),
        writing_mode: frame.writing_mode(),
        is_left_float,
    });
    let projection = key.projection(pass).ok()?;
    let Some(projection) = projection else {
        return Some(Shape::empty());
    };
    Some(shape_from_projection(
        ContourProjection::Gradient {
            key,
            active: Some(projection),
        },
        CssPixelRect::default(),
        margin_box,
    ))
}

fn gradient_path(
    geometry: &GradientGeometryKey,
    stops: &ColorStops,
    threshold: f64,
    shape_margin: CssPixels,
    size: FfiCssPixelSize,
    remaining_work: u64,
) -> Option<Path> {
    let [width, height] = [size.width.to_double(), size.height.to_double()];
    let mut path = Path::default();
    if width > 0.0 && height > 0.0 {
        let corners = [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]];
        let margin = shape_margin.to_double();
        match *geometry {
            GradientGeometryKey::Linear(parameters) => {
                let [angle, first, scale] = parameters.map(|bits| f64::from(f32::from_bits(bits)));
                let (sin, cos) = ak::math::sincos(angle.to_radians());
                let length = width * sin.abs() + height * cos.abs();
                let coordinate =
                    |[x, y]: [f64; 2]| (x * sin - y * cos + height * cos.max(0.0) - width * sin.min(0.0)) / length;
                let padding = margin / length;
                for_each_opaque_gradient_band(
                    stops,
                    threshold,
                    first,
                    scale,
                    false,
                    [0.0, 1.0],
                    [-padding, 1.0 + padding],
                    remaining_work,
                    |[from, to]| {
                        let polygon = clip_gradient_band(&corners, &coordinate, from, true);
                        let polygon = clip_gradient_band(&polygon, &coordinate, to, false);
                        append_polygon(&mut path, &polygon);
                    },
                )?;
            }
            GradientGeometryKey::Conic(parameters, center) => {
                let [angle, first, scale] = parameters.map(|bits| f64::from(f32::from_bits(bits)));
                let [cx, cy] = center.map(|raw| CssPixels::from_raw(raw).to_double());
                let half_plane = |turn: f64| {
                    let angle = (angle + turn * 360.0).rem_euclid(360.0);
                    let (sin, cos) = match angle {
                        0.0 => (0.0, 1.0),
                        90.0 => (1.0, 0.0),
                        180.0 => (0.0, -1.0),
                        270.0 => (-1.0, 0.0),
                        _ => ak::math::sincos(angle.to_radians()),
                    };
                    move |[x, y]: [f64; 2]| cos * (x - cx) + sin * (y - cy)
                };
                for_each_opaque_gradient_band(
                    stops,
                    threshold,
                    first,
                    scale,
                    false,
                    [0.0, 1.0],
                    [0.0, 1.0],
                    remaining_work,
                    |[from, to]| {
                        let middle = from.midpoint(to);
                        for (from, to) in [(from, middle), (middle, to)] {
                            let polygon = clip_gradient_band(&corners, &half_plane(from), 0.0, true);
                            let polygon = clip_gradient_band(&polygon, &half_plane(to), 0.0, false);
                            if polygon_has_area(&polygon) {
                                append_polygon(&mut path, &polygon);
                            }
                        }
                    },
                )?;
            }
            GradientGeometryKey::Radial(parameters) => {
                let [cx, cy, rx, ry] = parameters.map(|raw| CssPixels::from_raw(raw).to_double());
                if rx <= 0.0 || ry <= 0.0 {
                    return None;
                }
                let extent = corners
                    .iter()
                    .map(|&[x, y]| ak::math::hypot((x - cx) / rx, (y - cy) / ry))
                    .fold(0.0, f64::max);
                let first = f64::from(*stops.positions.first().unwrap());
                let scale = if stops.repeating {
                    f64::from(*stops.positions.last().unwrap()) - first
                } else {
                    1.0
                };
                let nearest = ak::math::hypot((cx.clamp(0.0, width) - cx) / rx, (cy.clamp(0.0, height) - cy) / ry);
                let padding = margin / rx.min(ry);
                for_each_opaque_gradient_band(
                    stops,
                    threshold,
                    if stops.repeating { first } else { 0.0 },
                    scale,
                    true,
                    [if stops.repeating { nearest } else { 0.0 }, extent],
                    [(nearest - padding).max(0.0), extent + padding],
                    remaining_work,
                    |[from, to]| append_radial_band(&mut path, [cx, cy], [rx, ry], [width, height], from, to),
                )?;
            }
        }
    }
    Some(path)
}

// A clipped path and its projection cost more than a single raster pixel.
const GRADIENT_STOP_WORK: u64 = 64;
const GRADIENT_BAND_WORK: u64 = 4096;
const MAX_GRADIENT_WORK: u64 = 16 * 1024 * 1024;

#[allow(clippy::too_many_arguments)]
fn for_each_opaque_gradient_band(
    stops: &ColorStops,
    threshold: f64,
    first: f64,
    scale: f64,
    absolute_stops: bool,
    [min, max]: [f64; 2],
    [work_min, work_max]: [f64; 2],
    remaining_work: u64,
    mut visit: impl FnMut([f64; 2]),
) -> Option<()> {
    if !stops.repeating {
        opaque_gradient_bands(stops, threshold, first, scale, max)
            .into_iter()
            .for_each(visit);
        return Some(());
    }

    let bands = if absolute_stops {
        opaque_gradient_bands(stops, threshold, -first, 1.0, scale)
    } else {
        opaque_gradient_bands(stops, threshold, 0.0, scale, scale)
    };
    if bands.is_empty() {
        return Some(());
    }
    if bands.as_slice() == [[0.0, scale]] {
        visit([min, max]);
        return Some(());
    }
    let period_start = |min: f64| {
        let phase = (min - first).rem_euclid(scale);
        min - phase
    };
    let periods = ((work_max - period_start(work_min)) / scale).ceil() as u64;
    remaining_work.checked_sub(
        periods
            .saturating_mul(1 + bands.len() as u64)
            .saturating_mul(GRADIENT_BAND_WORK),
    )?;
    // The gradient itself ends at the reference box; shape-margin expands the clipped path.
    let start = period_start(min);
    let visible_periods = ((max - start) / scale).ceil() as u64;
    for period in 0..visible_periods.min(periods) {
        let offset = start + period as f64 * scale;
        for &[from, to] in &bands {
            let (from, to) = ((offset + from).max(min), (offset + to).min(max));
            // A rounded stop period can put a sliver of the next band just inside the box.
            if from < to && (from != min || to as f32 != min as f32) && (to != max || from as f32 != max as f32) {
                visit([from, to]);
            }
        }
    }
    Some(())
}

fn opaque_gradient_bands(stops: &ColorStops, threshold: f64, first: f64, scale: f64, extent: f64) -> Vec<[f64; 2]> {
    let mut bands: Vec<[f64; 2]> = Vec::new();
    let mut include = |from: f64, to: f64| {
        let (from, to) = (from.max(0.0), to.min(extent));
        if from < to {
            if let Some(last) = bands.last_mut()
                && last[1] == from
            {
                last[1] = to;
            } else {
                bands.push([from, to]);
            }
        }
    };
    let mut previous = None;
    for (&stop, color) in stops.positions.iter().zip(&stops.colors) {
        let end = first + f64::from(stop) * scale;
        let b = f64::from(color.alpha()) / 255.0;
        if let Some((start, a)) = previous {
            match (a > threshold, b > threshold) {
                (true, true) => include(start, end),
                (false, false) => {}
                (left, _) => {
                    let crossing = start + (end - start) * ((threshold - a) / (b - a));
                    if left {
                        include(start, crossing);
                    } else {
                        include(crossing, end);
                    }
                }
            }
        } else if b > threshold {
            include(0.0, end);
        }
        previous = Some((end, b));
    }
    if let Some((start, a)) = previous
        && a > threshold
    {
        include(start, extent);
    }
    bands
}

fn polygon_has_area(polygon: &[[f64; 2]]) -> bool {
    let Some((&first, rest)) = polygon.split_first() else {
        return false;
    };
    let first = path_point(first);
    let relative = |point| {
        let point = path_point(point);
        [
            f64::from(point.x) - f64::from(first.x),
            f64::from(point.y) - f64::from(first.y),
        ]
    };
    rest.windows(2).any(|pair| {
        let [ax, ay] = relative(pair[0]);
        let [bx, by] = relative(pair[1]);
        ax * by != ay * bx
    })
}

fn append_polygon(path: &mut Path, polygon: &[[f64; 2]]) {
    if let [first, rest @ ..] = polygon
        && rest.len() >= 2
    {
        path.move_to(path_point(*first));
        for &point in rest {
            path.line_to(path_point(point));
        }
        path.close();
    }
}

fn path_point([x, y]: [f64; 2]) -> libgfx_rust::FloatPoint {
    libgfx_rust::FloatPoint {
        x: x as f32,
        y: y as f32,
    }
}

#[derive(Clone, Copy)]
enum RadialCellEdge {
    BoxSide(f64),
    Ellipse { radii: [f64; 2], right: bool },
}

impl RadialCellEdge {
    fn x(self, [cx, cy]: [f64; 2], y: f64) -> f64 {
        match self {
            Self::BoxSide(x) => x,
            Self::Ellipse { radii: [rx, ry], right } => {
                let v = (y - cy) / ry;
                let dx = rx * (1.0 - v * v).max(0.0).sqrt();
                if right { cx + dx } else { cx - dx }
            }
        }
    }

    fn append(self, path: &mut Path, center: [f64; 2], width: f64, y: f64, down: bool) {
        let point = path_point([self.x(center, y).clamp(0.0, width), y]);
        match self {
            Self::BoxSide(_) => path.line_to(point),
            Self::Ellipse { radii: [rx, ry], right } => path.elliptical_arc_to(
                point,
                libgfx_rust::FloatSize {
                    width: rx as f32,
                    height: ry as f32,
                },
                0.0,
                false,
                down == right,
            ),
        }
    }
}

fn append_radial_band(
    path: &mut Path,
    center: [f64; 2],
    radii: [f64; 2],
    [width, height]: [f64; 2],
    from: f64,
    to: f64,
) {
    let [cx, cy] = center;
    let outer = radii.map(|r| r * to);
    let inner = (from > 0.0).then(|| radii.map(|r| r * from));

    // Between consecutive rows, the same box sides and ellipse arcs bound each
    // opaque interval. Emit each such cell independently of its neighbors.
    let mut rows = vec![0.0, height, cy.clamp(0.0, height)];
    for [rx, ry] in [Some(outer), inner].into_iter().flatten() {
        rows.extend([(cy - ry).clamp(0.0, height), (cy + ry).clamp(0.0, height)]);
        for x in [0.0, width] {
            let u = (x - cx) / rx;
            if u.abs() < 1.0 {
                let dy = ry * (1.0 - u * u).sqrt();
                rows.extend([(cy - dy).clamp(0.0, height), (cy + dy).clamp(0.0, height)]);
            }
        }
    }
    rows.sort_by(f64::total_cmp);
    rows.dedup();

    let ellipse_edge = |radii, right| RadialCellEdge::Ellipse { radii, right };
    for row in rows.windows(2) {
        let [top, bottom] = [row[0], row[1]];
        let y = top.midpoint(bottom);
        if (y - cy).abs() >= outer[1] || top as f32 == bottom as f32 {
            continue;
        }
        let outer_left = ellipse_edge(outer, false);
        let outer_right = ellipse_edge(outer, true);
        let mut cell = |mut left: RadialCellEdge, mut right: RadialCellEdge| {
            let x1 = left.x(center, y);
            let x2 = right.x(center, y);
            if x1.max(0.0) >= x2.min(width) {
                return;
            }
            if x1 <= 0.0 {
                left = RadialCellEdge::BoxSide(0.0);
            }
            if x2 >= width {
                right = RadialCellEdge::BoxSide(width);
            }
            let [left_top, right_top, left_bottom] = [
                path_point([left.x(center, top).clamp(0.0, width), top]),
                path_point([right.x(center, top).clamp(0.0, width), top]),
                path_point([left.x(center, bottom).clamp(0.0, width), bottom]),
            ];
            path.move_to(left_top);
            path.line_to(right_top);
            right.append(path, center, width, bottom, true);
            path.line_to(left_bottom);
            left.append(path, center, width, top, false);
            path.close();
        };
        if let Some(inner) = inner
            && (y - cy).abs() < inner[1]
        {
            cell(outer_left, ellipse_edge(inner, false));
            cell(ellipse_edge(inner, true), outer_right);
        } else {
            cell(outer_left, outer_right);
        }
    }
}

fn clip_gradient_band(
    polygon: &[[f64; 2]],
    coordinate: &impl Fn([f64; 2]) -> f64,
    edge: f64,
    keep_above: bool,
) -> Vec<[f64; 2]> {
    let mut result = Vec::new();
    let Some(&last) = polygon.last() else {
        return result;
    };
    let inside = |coordinate| {
        if keep_above {
            coordinate >= edge
        } else {
            coordinate <= edge
        }
    };
    let mut previous = last;
    let mut previous_coordinate = coordinate(last);
    for &point in polygon {
        let next_coordinate = coordinate(point);
        if inside(previous_coordinate) != inside(next_coordinate) {
            let t = (edge - previous_coordinate) / (next_coordinate - previous_coordinate);
            result.push(std::array::from_fn(|axis| {
                previous[axis] + t * (point[axis] - previous[axis])
            }));
        }
        if inside(next_coordinate) {
            result.push(point);
        }
        previous = point;
        previous_coordinate = next_coordinate;
    }
    result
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
        if radial
            && radii.values[0] == radii.values[1]
            && i64::from(rect.width.raw_value()) + 2 * i64::from(shape_margin.raw_value()) <= i64::from(i32::MAX)
        {
            rect = CssPixelRect::new(
                rect.x - shape_margin,
                rect.y - shape_margin,
                rect.width + shape_margin + shape_margin,
                rect.height + shape_margin + shape_margin,
            );
            radii.values.iter_mut().for_each(|radius| *radius += shape_margin);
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
    let projection = PathProjection::with_margin(
        &path,
        fill_rule,
        (margin_box.y - reference_rect.y).to_double(),
        (margin_box.bottom() - reference_rect.y).to_double(),
        shape_margin.to_double(),
    )
    .map(Arc::new);
    projection.map_or_else(Shape::empty, |projection| {
        shape_from_projection(ContourProjection::Path(projection), reference_rect, margin_box)
    })
}

fn shape_from_projection(
    projection: ContourProjection,
    reference_rect: CssPixelRect,
    margin_box: CssPixelRect,
) -> Shape {
    let [left, top, right, bottom] = projection.active().bounds();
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
    Shape {
        bounds,
        contour: Some(Arc::new(Contour::Path {
            projection,
            inline_clip_from_origin: [margin_box.x - reference_rect.x, margin_box.right() - reference_rect.x],
            inline_origin_from_bounds,
            block_origin_from_bounds,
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
