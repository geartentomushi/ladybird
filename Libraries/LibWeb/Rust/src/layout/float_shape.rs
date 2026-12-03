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
use crate::painting::display_list::recorder::ColorStops;
use crate::painting::record::paint::gradient_resolution::{ResolvedGradientPaint, resolve_gradient_paint};
use crate::painting::visual_context::basic_shapes::{
    basic_shape_device_path, basic_shape_kind, position_resolved, resolve_circle_radius, resolve_ellipse_radii,
    rounded_rect_path,
};
use crate::painting::visual_context::node_values::{border_radius_pair, border_radius_pair_of_value};
use libgfx_rust::WindingRule;
use libgfx_rust::image_frame::ImageFrameHandle;
use libgfx_rust::path::{Path, PathProjection};
use std::collections::{BTreeMap, HashMap};
use std::mem::size_of;
use std::sync::{Arc, Mutex, OnceLock, Weak};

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

impl Contour {
    fn buffer_bytes(&self) -> usize {
        match self {
            Self::Rounded { .. } => 0,
            Self::Path {
                projection,
                retry_boundaries_from_bounds,
                ..
            } => projection.heap_size() + retry_boundaries_from_bounds.capacity() * size_of::<CssPixels>(),
        }
    }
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
        shallow + contour.buffer_bytes()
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
    use crate::layout::writing_mode;

    #[test]
    fn raster_retry_boundaries_apply_margin_before_rounding() {
        let unit = CssPixels::from_raw(1);
        assert_eq!(
            raster_retry_boundaries(unit.to_double() / 2.0, unit.to_double()),
            [CssPixels::default(), CssPixels::default(), CssPixels::from_raw(2)]
        );
    }

    #[test]
    fn sub_layout_unit_source_rows_are_pooled_into_each_row_they_touch() {
        let mut pool = RasterRowPool::new(5, 2);
        let clip = [0.0, 10.0];
        pool.include(0, [1.0, 2.0], clip, 0.0);
        pool.include(2, [4.0, 5.0], clip, 0.0);
        pool.include(4, [7.0, 8.0], clip, 0.0);
        assert_eq!(pool.rows.len(), 2);
        assert_eq!(pool.rows[0].inside, Some([1.0, 5.0]));
        assert_eq!(pool.rows[1].inside, Some([4.0, 8.0]));
    }

    #[test]
    fn identical_raster_shapes_resolve_once_per_layout_pass() {
        let mut cache = RasterShapeCache::default();
        let inputs = RasterShapeInputs {
            image_id: 1,
            threshold: 0.0,
            content_size: [4096, 1024].map(CssPixels::from_raw),
            margin_box: CssPixelRect::new(
                CssPixels::default(),
                CssPixels::default(),
                CssPixels::from_raw(4096),
                CssPixels::from_raw(1024),
            ),
            shape_margin: CssPixels::default(),
            frame: geometry::Frame::PHYSICAL,
        };
        let resolutions = std::cell::Cell::new(0);
        let resolve = |_| {
            resolutions.set(resolutions.get() + 1);
            Shape {
                bounds: CssPixelRect::default(),
                contour: Some(Arc::new(Contour::Rounded {
                    rect_from_bounds: CssPixelRect::default(),
                    radii: BorderRadii::default(),
                })),
            }
        };
        let first = cache.resolve_with(inputs, resolve);
        for _ in 1..1000 {
            let shared = cache.resolve_with(inputs, resolve);
            assert!(Arc::ptr_eq(
                first.contour.as_ref().unwrap(),
                shared.contour.as_ref().unwrap()
            ));
        }
        assert_eq!(resolutions.get(), 1);
        for distinct in [
            RasterShapeInputs { image_id: 2, ..inputs },
            RasterShapeInputs {
                threshold: 0.5,
                ..inputs
            },
            RasterShapeInputs {
                content_size: [8192, 1024].map(CssPixels::from_raw),
                ..inputs
            },
            RasterShapeInputs {
                margin_box: inputs
                    .margin_box
                    .translated(CssPixels::from_raw(-64), CssPixels::default()),
                ..inputs
            },
            RasterShapeInputs {
                shape_margin: CssPixels::from_integer(1),
                ..inputs
            },
            RasterShapeInputs {
                frame: geometry::Frame::of(writing_mode::VERTICAL_LR),
                ..inputs
            },
        ] {
            let other = cache.resolve_with(distinct, resolve);
            assert!(!Arc::ptr_eq(
                first.contour.as_ref().unwrap(),
                other.contour.as_ref().unwrap()
            ));
        }
        cache.clear();
        let next_pass = cache.resolve_with(inputs, resolve);
        assert!(!Arc::ptr_eq(
            first.contour.as_ref().unwrap(),
            next_pass.contour.as_ref().unwrap()
        ));
        assert_eq!(resolutions.get(), 8);
    }

    #[test]
    fn raster_shape_cache_evicts_least_recently_used_contours() {
        let inputs = RasterShapeInputs {
            image_id: 1,
            threshold: 0.0,
            content_size: [CssPixels::from_integer(1); 2],
            margin_box: CssPixelRect::default(),
            shape_margin: CssPixels::default(),
            frame: geometry::Frame::PHYSICAL,
        };
        let make_shape = || {
            let mut path = Path::default();
            append_polygon(&mut path, &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
            let projection = PathProjection::new(&path, WindingRule::Nonzero, 0.0, 1.0).unwrap();
            Shape {
                bounds: CssPixelRect::default(),
                contour: Some(Arc::new(Contour::Path {
                    projection,
                    inline_clip_from_origin: [CssPixels::default(), CssPixels::from_integer(1)],
                    inline_origin_from_bounds: CssPixels::default(),
                    block_origin_from_bounds: CssPixels::default(),
                    retry_boundaries_from_bounds: Vec::with_capacity(128),
                })),
            }
        };
        let sample = make_shape();
        let entry_bytes = RASTER_SHAPE_ENTRY_BYTES + sample.heap_size(&mut HeapSizer::default());
        let cache = RasterShapeCache {
            budget: 2 * entry_bytes,
            ..RasterShapeCache::default()
        };
        let resolve = |image_id| cache.resolve_with(RasterShapeInputs { image_id, ..inputs }, |_| make_shape());
        resolve(1);
        let held = resolve(2);
        cache.resolve_with(inputs, |_| panic!("a retained contour must not be rebuilt"));
        resolve(3);
        let state = cache.state.lock().unwrap();
        assert_eq!(state.bytes, 2 * entry_bytes);
        assert_eq!(state.shapes.len(), 2);
        assert!(state.shapes.contains_key(&inputs.key()));
        assert!(
            !state
                .shapes
                .contains_key(&RasterShapeInputs { image_id: 2, ..inputs }.key())
        );
        drop(state);
        let shared = cache.resolve_with(RasterShapeInputs { image_id: 2, ..inputs }, |_| {
            panic!("a float still holds the evicted contour")
        });
        assert!(Arc::ptr_eq(
            held.contour.as_ref().unwrap(),
            shared.contour.as_ref().unwrap()
        ));
        drop((held, shared));
        let mut rebuilt = false;
        cache.resolve_with(RasterShapeInputs { image_id: 2, ..inputs }, |_| {
            rebuilt = true;
            make_shape()
        });
        assert!(rebuilt);

        let cache = RasterShapeCache {
            budget: entry_bytes - 1,
            ..RasterShapeCache::default()
        };
        let oversized = cache.resolve_with(inputs, |_| sample);
        assert!(cache.state.lock().unwrap().shapes.is_empty());
        let shared = cache.resolve_with(inputs, |_| panic!("a float still holds the oversized contour"));
        assert!(Arc::ptr_eq(
            oversized.contour.as_ref().unwrap(),
            shared.contour.as_ref().unwrap()
        ));
    }

    #[test]
    fn raster_row_extrema_match_projecting_each_run() {
        let runs = [[0.0, 2.0], [3.0, 4.0], [6.0, 7.0], [9.0, 10.0], [12.0, 14.0]];
        let mut original = Path::default();
        for [left, right] in runs {
            append_polygon(&mut original, &[[left, 0.0], [right, 0.0], [right, 1.0], [left, 1.0]]);
        }
        for clip in [[0.0, 14.0], [3.5, 9.5], [4.5, 5.5], [7.0, 7.0], [5.0, 11.0]] {
            for margin in [0.0, 0.5, 1.0, 3.0] {
                let mut row = RasterRow::default();
                for run in runs {
                    row.include(run, clip, margin);
                }
                let mut reduced = Path::default();
                row.append(&mut reduced, [0.0, 1.0]);
                let query = |path: &Path, start, end| {
                    PathProjection::with_margin(path, WindingRule::Nonzero, -4.0, 5.0, margin)
                        .and_then(|projection| projection.inline_edges(clip[0], clip[1], start, end))
                        .map(|(a, b)| [a, b].map(CssPixels::nearest_value_for))
                };
                for (start, end) in [(-2.0, -1.0), (-0.5, -0.25), (0.25, 0.75), (1.25, 1.5), (2.0, 3.0)] {
                    assert_eq!(
                        query(&original, start, end),
                        query(&reduced, start, end),
                        "{clip:?}, {margin}, {start}"
                    );
                }
            }
        }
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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RasterRow {
    inside: Option<[f64; 2]>,
    before: Option<f64>,
    after: Option<f64>,
}

impl RasterRow {
    fn include(&mut self, [left, right]: [f64; 2], [clip_left, clip_right]: [f64; 2], margin: f64) {
        if left <= clip_right && right >= clip_left {
            let [left, right] = [left.max(clip_left), right.min(clip_right)];
            self.inside = Some(self.inside.map_or([left, right], |[a, b]| [a.min(left), b.max(right)]));
        } else if right < clip_left && right + margin >= clip_left {
            self.before = Some(self.before.map_or(right, |previous| previous.max(right)));
        } else if left > clip_right && left - margin <= clip_right {
            self.after = Some(self.after.map_or(left, |previous| previous.min(left)));
        }
    }

    fn append(self, path: &mut Path, [top, bottom]: [f64; 2]) {
        if let Some([left, right]) = self.inside {
            append_polygon(path, &[[left, top], [right, top], [right, bottom], [left, bottom]]);
        }
        for x in [self.before, self.after].into_iter().flatten() {
            path.move_to(path_point([x, top]));
            path.line_to(path_point([x, bottom]));
        }
    }
}

struct RasterRowPool {
    rows: Vec<RasterRow>,
    source_rows: u64,
    source_row: usize,
    target_rows: std::ops::Range<usize>,
}

impl RasterRowPool {
    fn new(source_rows: usize, used_rows: usize) -> Self {
        debug_assert!(used_rows > 0 && used_rows < source_rows);
        Self {
            rows: vec![RasterRow::default(); used_rows],
            source_rows: source_rows as u64,
            source_row: usize::MAX,
            target_rows: 0..0,
        }
    }

    fn include(&mut self, source_row: usize, run: [f64; 2], clip: [f64; 2], margin: f64) {
        if self.source_row != source_row {
            let used_rows = self.rows.len() as u64;
            let top = source_row as u64 * used_rows / self.source_rows;
            let bottom = ((source_row as u64 + 1) * used_rows).div_ceil(self.source_rows);
            self.target_rows = top as usize..bottom as usize;
            self.source_row = source_row;
        }
        for row in &mut self.rows[self.target_rows.clone()] {
            row.include(run, clip, margin);
        }
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct RasterShapeKey {
    image_id: u64,
    threshold: u64,
    content_size: [i32; 2],
    margin_box: [i32; 4],
    shape_margin: i32,
    writing_mode: u8,
}

#[derive(Clone, Copy)]
struct RasterShapeInputs {
    image_id: u64,
    threshold: f64,
    content_size: [CssPixels; 2],
    margin_box: CssPixelRect,
    shape_margin: CssPixels,
    frame: geometry::Frame,
}

impl RasterShapeInputs {
    fn key(self) -> RasterShapeKey {
        let bounds = self.margin_box;
        RasterShapeKey {
            image_id: self.image_id,
            threshold: self.threshold.to_bits(),
            content_size: self.content_size.map(CssPixels::raw_value),
            margin_box: [bounds.x, bounds.y, bounds.width, bounds.height].map(CssPixels::raw_value),
            shape_margin: self.shape_margin.raw_value(),
            writing_mode: self.frame.writing_mode(),
        }
    }
}

#[derive(Default)]
struct RasterShapeCacheEntry {
    shape: Arc<OnceLock<Shape>>,
    retained: Option<(u64, usize)>,
}

const RASTER_SHAPE_CACHE_BUDGET: usize = 8 * 1024 * 1024;
const RASTER_SHAPE_ENTRY_BYTES: usize = size_of::<RasterShapeCacheEntry>()
    + size_of::<OnceLock<Shape>>()
    + 2 * size_of::<RasterShapeKey>()
    + size_of::<u64>();

#[derive(Default)]
struct RasterShapeCacheState {
    shapes: HashMap<RasterShapeKey, RasterShapeCacheEntry>,
    least_recent: BTreeMap<u64, RasterShapeKey>,
    live_shapes: HashMap<RasterShapeKey, (CssPixelRect, Weak<Contour>)>,
    live_shape_sweep_at: usize,
    next_use: u64,
    bytes: usize,
}

pub(super) struct RasterShapeCache {
    state: Mutex<RasterShapeCacheState>,
    budget: usize,
}

impl Default for RasterShapeCache {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            budget: RASTER_SHAPE_CACHE_BUDGET,
        }
    }
}

impl RasterShapeCacheState {
    fn find_live_shape(&mut self, key: RasterShapeKey) -> Option<Shape> {
        let (bounds, contour) = self.live_shapes.get(&key)?;
        if let Some(contour) = contour.upgrade() {
            return Some(Shape {
                bounds: *bounds,
                contour: Some(contour),
            });
        }
        self.live_shapes.remove(&key);
        None
    }

    fn evict(&mut self, key: RasterShapeKey) {
        let evicted = self.shapes.remove(&key).unwrap();
        if let Some((_, bytes)) = evicted.retained {
            self.bytes -= bytes;
        }
        let shape = evicted.shape.get().unwrap();
        if let Some(contour) = &shape.contour {
            self.live_shapes.insert(key, (shape.bounds, Arc::downgrade(contour)));
            if self.live_shapes.len() >= self.live_shape_sweep_at {
                self.live_shapes.retain(|_, (_, contour)| contour.strong_count() != 0);
                self.live_shape_sweep_at = self.live_shapes.len().saturating_mul(2).max(256);
            }
        }
    }

    fn mark_used(&mut self, key: RasterShapeKey, bytes: usize) {
        let order = self.next_use;
        self.next_use += 1;
        let entry = self.shapes.get_mut(&key).unwrap();
        if let Some((previous, _)) = entry.retained.replace((order, bytes)) {
            self.least_recent.remove(&previous);
        } else {
            self.bytes += bytes;
        }
        self.least_recent.insert(order, key);
    }

    fn retain(&mut self, key: RasterShapeKey, bytes: usize, budget: usize) {
        if bytes > budget {
            self.evict(key);
            return;
        }
        while self.bytes > budget - bytes {
            let (_, oldest) = self.least_recent.pop_first().unwrap();
            self.evict(oldest);
        }
        self.mark_used(key, bytes);
    }
}

impl RasterShapeCache {
    pub(super) fn clear(&mut self) {
        *self.state.get_mut().unwrap() = RasterShapeCacheState::default();
    }

    fn resolve_with(&self, inputs: RasterShapeInputs, resolve: impl FnOnce(RasterShapeInputs) -> Shape) -> Shape {
        let key = inputs.key();
        let shape = {
            let mut state = self.state.lock().unwrap();
            if let Some(live) = state.find_live_shape(key) {
                return live;
            }
            let entry = state.shapes.entry(key).or_default();
            if let Some((_, bytes)) = entry.retained {
                let shape = entry.shape.get().unwrap().clone();
                state.mark_used(key, bytes);
                return shape;
            }
            entry.shape.clone()
        };
        let resolved = shape.get_or_init(|| resolve(inputs));
        let mut state = self.state.lock().unwrap();
        // A waiter can finish after this entry was evicted and replaced.
        if let Some(entry) = state.shapes.get(&key)
            && Arc::ptr_eq(&entry.shape, &shape)
        {
            if let Some((_, bytes)) = entry.retained {
                state.mark_used(key, bytes);
            } else {
                let bytes = RASTER_SHAPE_ENTRY_BYTES
                    + resolved.contour.as_ref().map_or(0, |contour| {
                        size_of::<Contour>() + 2 * size_of::<usize>() + contour.buffer_bytes()
                    });
                state.retain(key, bytes, self.budget);
            }
        }
        resolved.clone()
    }

    pub(super) fn resolve(
        &self,
        image: &ImageFrameHandle,
        threshold: f64,
        shape_margin: CssPixels,
        metrics: &impl BoxMetricCells,
        margin_box: CssPixelRect,
        frame: geometry::Frame,
    ) -> Shape {
        let inputs = RasterShapeInputs {
            // EXIF orientation is applied to the decoded pixels and therefore part of their identity.
            image_id: image.id(),
            threshold,
            content_size: [metrics.content_inline_size(), metrics.content_block_size()],
            margin_box,
            shape_margin,
            frame,
        };
        self.resolve_with(inputs, |inputs| resolve_raster_shape(image, inputs))
    }
}

fn resolve_raster_shape(image: &ImageFrameHandle, inputs: RasterShapeInputs) -> Shape {
    let RasterShapeInputs {
        threshold,
        shape_margin,
        content_size,
        margin_box,
        frame,
        ..
    } = inputs;
    let mut path = Path::default();
    let mut retry_boundaries = Vec::new();
    let [inline, block] = content_size.map(CssPixels::to_double);
    if inline > 0.0 && block > 0.0 && margin_box.width >= CssPixels::default() {
        let transpose = frame.is_transposed();
        let [columns, rows] = if transpose {
            [image.height(), image.width()]
        } else {
            [image.width(), image.height()]
        };
        let axis_position = |index: usize, scale: f64, extent: f64, reversed: bool| {
            let position = (index as f64 * scale) as f32;
            f64::from(if transpose && reversed {
                extent as f32 - position
            } else {
                position
            })
        };
        let inline_position = |column| {
            axis_position(
                column,
                inline / f64::from(columns),
                inline,
                frame.horizontal_axis_is_reversed(),
            )
        };
        let source_rows = rows as usize;
        let used_rows = (content_size[1].raw_value() as usize).min(source_rows);
        let pool_rows = used_rows < source_rows;
        let source_block_position =
            |y| axis_position(y, block / f64::from(rows), block, frame.vertical_axis_is_reversed());
        let block_position = |y| {
            if pool_rows {
                let position = CssPixels::from_raw(y as i32).to_double();
                if transpose && frame.vertical_axis_is_reversed() {
                    block - position
                } else {
                    position
                }
            } else {
                source_block_position(y)
            }
        };
        let mut append_rows = |row: RasterRow, from: usize, to: usize| {
            let [a, b] = [from, to].map(block_position);
            row.append(&mut path, [a.min(b), a.max(b)]);
        };
        let clip = [margin_box.x.to_double(), margin_box.right().to_double()];
        let margin = shape_margin.to_double();
        let run_in_inline_space = |run: &std::ops::Range<usize>| {
            let [a, b] = [inline_position(run.start), inline_position(run.end)];
            [a.min(b), a.max(b)]
        };
        let mut current_runs = Vec::new();
        let mut previous_runs = Vec::new();
        let mut y = 0;
        let mut previous_boundaries = [None; 3];
        let mut add_boundary = |row| {
            for (previous, boundary) in previous_boundaries
                .iter_mut()
                .zip(raster_retry_boundaries(source_block_position(row), margin))
            {
                if *previous != Some(boundary) {
                    retry_boundaries.push(boundary);
                    *previous = Some(boundary);
                }
            }
        };
        let mut finish_runs = |current: &mut Vec<_>, y, next| {
            if *current != previous_runs {
                add_boundary(y);
                std::mem::swap(current, &mut previous_runs);
            }
            if next != y + 1 {
                add_boundary(y + 1);
                previous_runs.clear();
            }
            current.clear();
        };
        if pool_rows {
            // A sub-layout-unit source row contributes to each used row it touches.
            let mut pool = RasterRowPool::new(source_rows, used_rows);
            image.for_each_alpha_run(threshold, transpose, |next, run| {
                if next != y {
                    finish_runs(&mut current_runs, y, next);
                    y = next;
                }
                pool.include(y, run_in_inline_space(&run), clip, margin);
                current_runs.push(run);
            });
            let mut from = 0;
            while from < used_rows {
                let row = pool.rows[from];
                let length = pool.rows[from..].iter().take_while(|&&other| other == row).count();
                append_rows(row, from, from + length);
                from += length;
            }
        } else {
            let mut current = RasterRow::default();
            let mut previous = RasterRow::default();
            let mut start = 0;
            let mut finish = |current: RasterRow, y, next| {
                if current != previous {
                    append_rows(previous, start, y);
                    previous = current;
                    start = y;
                }
                if next != y + 1 {
                    append_rows(previous, start, y + 1);
                    previous = RasterRow::default();
                    start = next;
                }
            };
            image.for_each_alpha_run(threshold, transpose, |next, run| {
                if next != y {
                    finish(std::mem::take(&mut current), y, next);
                    finish_runs(&mut current_runs, y, next);
                    y = next;
                }
                // In a row, wrapping only needs the extrema inside the clip and the nearest edge outside each side.
                current.include(run_in_inline_space(&run), clip, margin);
                current_runs.push(run);
            });
            finish(current, y, y + 2);
        }
        finish_runs(&mut current_runs, y, y + 2);
    }
    resolve_path_contour_with_retry_boundaries(
        path,
        WindingRule::Nonzero,
        CssPixelRect::default(),
        margin_box,
        shape_margin,
        retry_boundaries,
    )
}

fn raster_retry_boundaries(position: f64, margin: f64) -> [CssPixels; 3] {
    [position - margin, position, position + margin].map(CssPixels::nearest_value_for)
}

pub(super) fn resolve_gradient_shape(
    image: &StyleValueData,
    style: super::StyleValues<'_>,
    shape_margin: CssPixels,
    metrics: &impl BoxMetricCells,
    margin_box: CssPixelRect,
    frame: geometry::Frame,
) -> Option<Shape> {
    let size = frame.size_to_physical(metrics.content_inline_size(), metrics.content_block_size());
    let [width, height] = [size.width.to_double(), size.height.to_double()];
    let mut path = Path::default();
    if width > 0.0 && height > 0.0 {
        if matches!(image, StyleValueData::LinearGradient(data) if data.repeating)
            || matches!(image, StyleValueData::ConicGradient(data) if data.repeating)
            || matches!(image, StyleValueData::RadialGradient(data) if data.repeating)
        {
            return None;
        }
        let corners = [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]];
        let threshold = style.misc_layout().shape_image_threshold;
        match resolve_gradient_paint(*style, image, size.into()) {
            ResolvedGradientPaint::Linear(gradient) => {
                let (sin, cos) = ak::math::sincos(f64::from(gradient.gradient_angle).to_radians());
                let length = width * sin.abs() + height * cos.abs();
                let coordinate =
                    |[x, y]: [f64; 2]| (x * sin - y * cos + height * cos.max(0.0) - width * sin.min(0.0)) / length;
                for [from, to] in opaque_gradient_bands(
                    &gradient.color_stops,
                    threshold,
                    f64::from(gradient.first_stop_position),
                    f64::from(gradient.repeat_length),
                    1.0,
                ) {
                    let polygon = clip_gradient_band(&corners, &coordinate, from, true);
                    let polygon = clip_gradient_band(&polygon, &coordinate, to, false);
                    append_polygon(&mut path, &polygon);
                }
            }
            ResolvedGradientPaint::Conic { data, position } => {
                let [cx, cy] = [position.x.to_double(), position.y.to_double()];
                let angle = f64::from(data.start_angle).to_radians();
                let half_plane = |turn: f64| {
                    let (sin, cos) = ak::math::sincos(angle + turn * std::f64::consts::TAU);
                    move |[x, y]: [f64; 2]| cos * (x - cx) + sin * (y - cy)
                };
                for [from, to] in opaque_gradient_bands(
                    &data.color_stops,
                    threshold,
                    f64::from(data.first_stop_position),
                    f64::from(data.repeat_length),
                    1.0,
                ) {
                    let middle = from.midpoint(to);
                    for (from, to) in [(from, middle), (middle, to)] {
                        let polygon = clip_gradient_band(&corners, &half_plane(from), 0.0, true);
                        let polygon = clip_gradient_band(&polygon, &half_plane(to), 0.0, false);
                        append_polygon(&mut path, &polygon);
                    }
                }
            }
            ResolvedGradientPaint::Radial { data, center, size } => {
                let [cx, cy] = [center.x.to_double(), center.y.to_double()];
                let [rx, ry] = [size.width.to_double(), size.height.to_double()];
                if rx <= 0.0 || ry <= 0.0 {
                    return None;
                }
                let extent = corners
                    .iter()
                    .map(|&[x, y]| ak::math::hypot((x - cx) / rx, (y - cy) / ry))
                    .fold(0.0, f64::max);
                for [from, to] in opaque_gradient_bands(&data.color_stops, threshold, 0.0, 1.0, extent) {
                    append_radial_band(&mut path, [cx, cy], [rx, ry], &corners, from, to);
                }
            }
        }
    }
    Some(resolve_path_contour(
        path_in_frame(
            path,
            CssPixelRect::new(
                CssPixels::default(),
                CssPixels::default(),
                metrics.content_inline_size(),
                metrics.content_block_size(),
            ),
            frame,
        ),
        WindingRule::Nonzero,
        CssPixelRect::default(),
        margin_box,
        shape_margin,
    ))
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

fn append_radial_band(path: &mut Path, center: [f64; 2], radii: [f64; 2], corners: &[[f64; 2]; 4], from: f64, to: f64) {
    append_clipped_ellipse(path, center, radii.map(|r| r * to), corners, false);
    if from > 0.0 {
        append_clipped_ellipse(path, center, radii.map(|r| r * from), corners, true);
    }
}

fn append_clipped_ellipse(
    path: &mut Path,
    [cx, cy]: [f64; 2],
    [rx, ry]: [f64; 2],
    corners: &[[f64; 2]; 4],
    reverse: bool,
) {
    let [width, height] = corners[2];
    let inside_box = |[x, y]: [f64; 2]| x >= 0.0 && x <= width && y >= 0.0 && y <= height;
    let angle = |[x, y]: [f64; 2]| ak::math::atan2((y - cy) / ry, (x - cx) / rx);
    let mut vertices = Vec::new();
    for &point @ [x, y] in corners {
        if ak::math::hypot((x - cx) / rx, (y - cy) / ry) <= 1.0 {
            vertices.push((angle(point), point, false));
        }
    }
    let mut on_ellipse = |point| {
        if inside_box(point) {
            vertices.push((angle(point), point, true));
        }
    };
    for x in [0.0, width] {
        let u = (x - cx) / rx;
        if u.abs() <= 1.0 {
            let d = ry * (1.0 - u * u).sqrt();
            on_ellipse([x, cy - d]);
            on_ellipse([x, cy + d]);
        }
    }
    for y in [0.0, height] {
        let v = (y - cy) / ry;
        if v.abs() <= 1.0 {
            let d = rx * (1.0 - v * v).sqrt();
            on_ellipse([cx - d, y]);
            on_ellipse([cx + d, y]);
        }
    }
    for point in [[cx + rx, cy], [cx, cy + ry], [cx - rx, cy], [cx, cy - ry]] {
        on_ellipse(point);
    }
    if vertices.len() < 2 {
        return;
    }
    let midpoint: [f64; 2] =
        std::array::from_fn(|i| vertices.iter().map(|(_, point, _)| point[i]).sum::<f64>() / vertices.len() as f64);
    let around_midpoint = |[x, y]: [f64; 2]| ak::math::atan2(y - midpoint[1], x - midpoint[0]);
    vertices.sort_by(|a, b| {
        around_midpoint(a.1)
            .total_cmp(&around_midpoint(b.1))
            .then_with(|| b.2.cmp(&a.2))
    });
    vertices.dedup_by(|a, b| a.1 == b.1);
    if reverse {
        vertices.reverse();
    }
    path.move_to(path_point(vertices[0].1));
    let radii = libgfx_rust::FloatSize {
        width: rx as f32,
        height: ry as f32,
    };
    for index in 0..vertices.len() {
        let (a, _, arc_start) = vertices[index];
        let (b, end, arc_end) = vertices[(index + 1) % vertices.len()];
        let delta = if reverse {
            -((a - b).rem_euclid(std::f64::consts::TAU))
        } else {
            (b - a).rem_euclid(std::f64::consts::TAU)
        };
        let (sin, cos) = ak::math::sincos(a + delta * 0.5);
        if arc_start && arc_end && inside_box([cx + rx * cos, cy + ry * sin]) {
            path.elliptical_arc_to(
                path_point(end),
                radii,
                0.0,
                delta.abs() > std::f64::consts::PI,
                !reverse,
            );
        } else {
            path.line_to(path_point(end));
        }
    }
    path.close();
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
    resolve_path_contour_with_retry_boundaries(path, fill_rule, reference_rect, margin_box, shape_margin, Vec::new())
}

fn resolve_path_contour_with_retry_boundaries(
    path: Path,
    fill_rule: WindingRule,
    reference_rect: CssPixelRect,
    margin_box: CssPixelRect,
    shape_margin: CssPixels,
    retry_boundaries: Vec<CssPixels>,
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
    if !retry_boundaries.is_empty() {
        retry_boundaries_from_bounds.extend(
            retry_boundaries
                .into_iter()
                .map(|boundary| boundary + block_origin_from_bounds)
                .filter(|offset| *offset > CssPixels::default() && *offset < bounds.height),
        );
        retry_boundaries_from_bounds.sort_unstable();
    }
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
