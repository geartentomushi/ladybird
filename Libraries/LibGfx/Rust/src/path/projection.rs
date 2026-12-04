/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::Path;
use super::curves::{Curve, Point};
use super::geometry::Segment;
use super::hit_test::{curve_point, for_each_filled_segment, parameter_at};
use super::offset_projection::project_offset;
use crate::paint_enums::WindingRule;
use std::collections::HashMap;
use std::mem::size_of;

fn directed_segment_key(segment: Segment) -> [u32; 10] {
    let mut key = [0; 10];
    key[0] = match segment {
        Segment::Line(_) => 0,
        Segment::Quad(_) => 1,
        Segment::Conic(_, weight) => {
            key[1] = weight.to_bits();
            2
        }
        Segment::Cubic(_) => 3,
    };
    for (i, point) in segment.points().iter().enumerate() {
        key[2 * i + 2] = (point.x + 0.0).to_bits();
        key[2 * i + 3] = (point.y + 0.0).to_bits();
    }
    key
}

fn block_curve_key(segment: Segment) -> [u32; 6] {
    let key = directed_segment_key(segment);
    [key[0], key[1], key[3], key[5], key[7], key[9]]
}

fn inline_control_order(a: Segment, b: Segment) -> std::cmp::Ordering {
    a.points()
        .iter()
        .map(|p| p.x)
        .zip(b.points().iter().map(|p| p.x))
        .map(|(a, b)| a.total_cmp(&b))
        .find(|ordering| !ordering.is_eq())
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn inline_controls_at_most(a: Segment, b: Segment) -> bool {
    a.points().iter().zip(b.points()).all(|(a, b)| a.x <= b.x)
}

#[derive(Debug, PartialEq, Clone, Copy)]
struct DiagonalBounds {
    difference: [f64; 2],
    sum: [f64; 2],
}

impl DiagonalBounds {
    fn for_curve(curve: &Curve) -> Self {
        if !convex_control_bounds(curve) {
            return Self {
                difference: [f64::NEG_INFINITY, f64::INFINITY],
                sum: [f64::NEG_INFINITY, f64::INFINITY],
            };
        }
        // Polynomial Béziers and nonnegative-weight conics stay within
        // the convex hull of their control points in every direction.
        let extent = |coordinate: fn(Point) -> f64| {
            let mut values = curve.control_points().iter().copied().map(coordinate);
            let first = values.next().unwrap();
            let (low, high) = values.fold((first, first), |(low, high), v| (low.min(v), high.max(v)));
            [low.next_down(), high.next_up()]
        };
        Self {
            difference: extent(|p| p.x - p.y),
            sum: extent(|p| p.x + p.y),
        }
    }

    fn include(&mut self, other: Self) {
        self.difference[0] = self.difference[0].min(other.difference[0]);
        self.difference[1] = self.difference[1].max(other.difference[1]);
        self.sum[0] = self.sum[0].min(other.sum[0]);
        self.sum[1] = self.sum[1].max(other.sum[1]);
    }

    fn inline_bounds(self, start: f64, end: f64, margin: f64) -> [f64; 2] {
        // A disk contributes at most r * sqrt(2) to either diagonal.
        // Intersect the expanded diagonal slabs with the line's block range.
        let reach = (margin * std::f64::consts::SQRT_2).next_up();
        [
            ((self.difference[0] + start).max(self.sum[0] - end).next_down() - reach).next_down(),
            ((self.difference[1] + end).min(self.sum[1] - start).next_up() + reach).next_up(),
        ]
    }
}

fn convex_control_bounds(curve: &Curve) -> bool {
    !matches!(curve, Curve::Conic(_, weight) if !weight.is_finite() || *weight < 0.0)
}

#[derive(Debug, PartialEq)]
struct Piece {
    curve: Curve,
    from: f64,
    to: f64,
    first: Point,
    last: Point,
    subtree_high: f64,
    subtree_inline: [f64; 2],
    diagonals: Option<(DiagonalBounds, DiagonalBounds)>,
    multiplicity: i64,
    margin_dominated: bool,
    subtree_margin_dominated: bool,
}

/// The signed outer edge of one monotone piece over a translating line band.
pub struct SlidingEdge<'a> {
    piece: &'a Piece,
    margin: f64,
    height: f64,
    clip: [f64; 2],
    block_clip: [f64; 2],
    right_edge: bool,
    extremum: f64,
}

impl SlidingEdge<'_> {
    pub fn inline_upper_bound(&self) -> f64 {
        let [a, b] = [self.piece.first.x, self.piece.last.x];
        if self.right_edge {
            (a.max(b) + self.margin).min(self.clip[1])
        } else {
            -(a.min(b) - self.margin).max(self.clip[0])
        }
    }

    pub fn events(&self) -> [f64; 4] {
        let (low, high) = self.piece.y_range();
        [
            (low - self.margin).max(self.block_clip[0]) - self.height,
            self.extremum - self.height,
            high + self.margin,
            self.block_clip[1],
        ]
    }

    pub fn increasing(&self, start: f64) -> bool {
        // A band moving toward the piece's outermost center can only gain
        // reach. Once it contains that center, the extent stays constant
        // until the band moves past it.
        (start + self.height).min(self.block_clip[1]) < self.extremum
    }

    pub fn at(&self, start: f64) -> Option<f64> {
        let end = (start + self.height).min(self.block_clip[1]);
        let start = start.max(self.block_clip[0]);
        let (low, high) = self.piece.y_range();
        if start >= end || low >= end + self.margin || high <= start - self.margin {
            return None;
        }
        let (left, right) = if self.margin == 0.0 {
            let a = self.piece.x_at(low.max(start));
            let b = self.piece.x_at(high.min(end));
            (a.min(b), a.max(b))
        } else {
            self.piece.offset_edges(start, end, self.margin)
        };
        Some(if self.right_edge {
            right.min(self.clip[1])
        } else {
            -left.max(self.clip[0])
        })
    }
}

fn disk_inline_reach(margin: f64, distance: f64) -> f64 {
    let distance = distance.min(margin);
    ((margin - distance) * (margin + distance)).sqrt()
}

impl Piece {
    fn winding(&self) -> i64 {
        if self.first.y < self.last.y {
            self.multiplicity
        } else {
            -self.multiplicity
        }
    }

    fn parameter_at_y(&self, y: f64) -> f64 {
        if self.first.y == self.last.y {
            return self.from;
        }
        parameter_at(&self.curve, self.from, self.to, self.first.y, self.last.y, y, |p| p.y)
    }

    fn offset_edges(&self, start: f64, end: f64, margin: f64) -> (f64, f64) {
        let (low, high) = self.y_range();
        let mut edges = (f64::INFINITY, f64::NEG_INFINITY);
        if low == high {
            let d = (low - low.clamp(start, end)).abs().min(margin);
            let reach = disk_inline_reach(margin, d);
            return (
                self.first.x.min(self.last.x) - reach,
                self.first.x.max(self.last.x) + reach,
            );
        }
        let parameters = |lo, hi| {
            let a = self.parameter_at_y(lo);
            let b = self.parameter_at_y(hi);
            (a.min(b), a.max(b))
        };
        if low <= end && high >= start {
            let a = self.x_at(low.max(start));
            let b = self.x_at(high.min(end));
            edges = (a.min(b) - margin, a.max(b) + margin);
        }
        for (lo, hi, line) in [
            (low.max(start - margin), high.min(start), start),
            (low.max(end), high.min(end + margin), end),
        ] {
            if lo < hi {
                let (from, to) = parameters(lo, hi);
                project_offset(&self.curve, from, to, line, margin, &mut edges);
            } else if lo == hi && (lo == low || lo == high) {
                let x = self.x_at(lo);
                let d = (lo - line).abs().min(margin);
                let reach = disk_inline_reach(margin, d);
                edges.0 = edges.0.min(x - reach);
                edges.1 = edges.1.max(x + reach);
            }
        }
        edges
    }

    fn x_at(&self, y: f64) -> f64 {
        if matches!(self.curve, Curve::Line(_)) {
            return self
                .first
                .lerp(self.last, (y - self.first.y) / (self.last.y - self.first.y))
                .x;
        }
        let t = parameter_at(&self.curve, self.from, self.to, self.first.y, self.last.y, y, |point| {
            point.y
        });
        curve_point(&self.curve, t).x
    }

    fn y_range(&self) -> (f64, f64) {
        (self.first.y.min(self.last.y), self.first.y.max(self.last.y))
    }
}

fn participates_in_sliding_edges(piece: &Piece, margin: f64) -> bool {
    !piece.margin_dominated && (margin != 0.0 || piece.first.y != piece.last.y)
}

fn can_sweep_sliding_edges(pieces: &[Piece], margin: f64) -> bool {
    const MAX_SLIDING_PIECES: usize = 32;
    if pieces.len() > MAX_SLIDING_PIECES {
        return false;
    }
    let spans = || {
        pieces
            .iter()
            .filter(|piece| participates_in_sliding_edges(piece, margin))
            .map(Piece::y_range)
    };
    let Some(span) = spans().find(|&(low, high)| low != high) else {
        return false;
    };
    spans().all(|(low, high)| (low, high) == span || low == high && (low == span.0 || low == span.1))
}

/// The projection of a path's fill and edges in a horizontal slice.
#[derive(Debug, PartialEq)]
pub struct PathProjection {
    pieces: Vec<Piece>,
    boundaries: Vec<f64>,
    bounds: [f64; 4],
    control_inline: [f64; 2],
    fill_rule: WindingRule,
    margin: f64,
    can_sweep_sliding_edges: bool,
}

impl PathProjection {
    pub fn heap_size(&self) -> usize {
        self.pieces.capacity() * size_of::<Piece>() + self.boundaries.capacity() * size_of::<f64>()
    }

    pub fn new(path: &Path, fill_rule: WindingRule, block_start: f64, block_end: f64) -> Option<Self> {
        Self::with_margin(path, fill_rule, block_start, block_end, 0.0)
    }

    pub fn with_margin(
        path: &Path,
        fill_rule: WindingRule,
        block_start: f64,
        block_end: f64,
        margin: f64,
    ) -> Option<Self> {
        if block_start >= block_end || !path.geometry.has_geometry() {
            return None;
        }
        let mut pieces = Vec::new();
        let mut boundaries = Vec::new();
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut control_inline = [f64::INFINITY, f64::NEG_INFINITY];
        let mut append_segment = |segment, multiplicity, margin_dominated| {
            let curve = Curve::from_segment(&segment);
            let diagonals = (margin > 0.0).then(|| {
                if convex_control_bounds(&curve) {
                    for point in curve.control_points() {
                        control_inline[0] = control_inline[0].min(point.x);
                        control_inline[1] = control_inline[1].max(point.x);
                    }
                } else {
                    control_inline = [f64::NEG_INFINITY, f64::INFINITY];
                }
                let bounds = DiagonalBounds::for_curve(&curve);
                (bounds, bounds)
            });
            let mut parameters = curve.turning_parameters(|point| point.y);
            parameters.extend(curve.turning_parameters(|point| point.x));
            parameters.push(0.0);
            parameters.push(1.0);
            parameters.sort_by(f64::total_cmp);
            parameters.dedup();
            for pair in parameters.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                let (first, last) = (curve_point(&curve, from), curve_point(&curve, to));
                if first.y.max(last.y) < block_start - margin || first.y.min(last.y) > block_end + margin {
                    continue;
                }
                boundaries.extend([first.y, last.y]);
                if margin > 0.0 {
                    boundaries.extend([first.y - margin, first.y + margin, last.y - margin, last.y + margin]);
                }
                left = left.min(first.x).min(last.x);
                right = right.max(first.x).max(last.x);
                pieces.push(Piece {
                    curve,
                    from,
                    to,
                    first,
                    last,
                    subtree_high: first.y.max(last.y),
                    subtree_inline: [first.x.min(last.x), first.x.max(last.x)],
                    diagonals,
                    multiplicity,
                    margin_dominated,
                    subtree_margin_dominated: margin_dominated,
                });
            }
        };
        if margin > 0.0 {
            let mut indices = HashMap::new();
            let mut segments = Vec::<(Segment, i64)>::new();
            for_each_filled_segment(&path.geometry, |segment| {
                let count = segments.len();
                let index = *indices.entry(directed_segment_key(segment)).or_insert(count);
                if index == count {
                    segments.push((segment, 1));
                } else {
                    segments[index].1 += 1;
                }
            });
            // Segments with identical block coordinates and weights share a
            // parameterization in y. Componentwise x bounds on their control
            // points hold at every parameter by nonnegative Bézier weights.
            let mut extrema = HashMap::new();
            for &(segment, _) in &segments {
                let (left, right) = extrema.entry(block_curve_key(segment)).or_insert((segment, segment));
                if inline_control_order(segment, *left).is_lt() {
                    *left = segment;
                }
                if inline_control_order(segment, *right).is_gt() {
                    *right = segment;
                }
            }
            for (segment, multiplicity) in segments {
                let (left, right) = extrema[&block_curve_key(segment)];
                let margin_dominated = convex_control_bounds(&Curve::from_segment(&segment))
                    && directed_segment_key(segment) != directed_segment_key(left)
                    && directed_segment_key(segment) != directed_segment_key(right)
                    && inline_controls_at_most(left, segment)
                    && inline_controls_at_most(segment, right);
                append_segment(segment, multiplicity, margin_dominated);
            }
        } else {
            for_each_filled_segment(&path.geometry, |segment| append_segment(segment, 1, false));
        }
        boundaries.sort_by(f64::total_cmp);
        boundaries.dedup();
        let bounds = [left - margin, *boundaries.first()?, right + margin, *boundaries.last()?];
        if bounds[1] == bounds[3] {
            return None;
        }
        // Each median stores its subtree's maximum block end, so expired pieces
        // can be pruned even when a long edge starts before the queried slice.
        pieces.sort_unstable_by(|a, b| a.y_range().0.total_cmp(&b.y_range().0));
        Self::index_piece_ranges(&mut pieces);
        // A common span bounds the number of sweep events, even with many overlapping pieces.
        let can_sweep_sliding_edges = can_sweep_sliding_edges(&pieces, margin);
        Some(Self {
            pieces,
            boundaries,
            bounds,
            control_inline,
            fill_rule,
            margin,
            can_sweep_sliding_edges,
        })
    }

    pub fn bounds(&self) -> [f64; 4] {
        self.bounds
    }

    pub fn block_boundaries(&self) -> &[f64] {
        &self.boundaries
    }

    pub fn allows_sliding_edges(&self, clip: [f64; 2]) -> bool {
        let [left, right] = if self.margin == 0.0 {
            [self.bounds[0], self.bounds[2]]
        } else {
            self.control_inline
        };
        self.can_sweep_sliding_edges && clip[0] <= left && right <= clip[1]
    }

    pub fn sliding_edges(
        &self,
        clip: [f64; 2],
        block_clip: [f64; 2],
        band: [f64; 2],
        height: f64,
        right_edge: bool,
    ) -> Option<Vec<SlidingEdge<'_>>> {
        if !self.allows_sliding_edges(clip) {
            return None;
        }
        let [start, end] = band;
        let mut edges = Vec::new();
        Self::for_each_overlapping_piece(
            &self.pieces,
            start.max(block_clip[0]) - self.margin,
            end.min(block_clip[1]) + self.margin,
            &mut |piece| {
                if !participates_in_sliding_edges(piece, self.margin) {
                    return;
                }
                let (low, high) = piece.y_range();
                let sign = if right_edge { 1.0 } else { -1.0 };
                let extremum = if (piece.last.x - piece.first.x) * sign * (piece.last.y - piece.first.y) > 0.0 {
                    high
                } else {
                    low
                };
                edges.push(SlidingEdge {
                    piece,
                    margin: self.margin,
                    height,
                    clip,
                    block_clip,
                    right_edge,
                    extremum,
                });
            },
        );
        if !edges.iter().any(|edge| edge.piece.first.y != edge.piece.last.y) {
            return None;
        }
        // The block index excludes non-overlapping pieces before ordering the remaining edges by reach.
        edges.sort_unstable_by(|a, b| b.inline_upper_bound().total_cmp(&a.inline_upper_bound()));
        Some(edges)
    }

    fn index_piece_ranges(pieces: &mut [Piece]) {
        let middle = pieces.len() / 2;
        let (lower, rest) = pieces.split_at_mut(middle);
        let Some((piece, upper)) = rest.split_first_mut() else {
            return;
        };
        for child in [lower, upper] {
            Self::index_piece_ranges(child);
            if let Some(child) = child.get(child.len() / 2) {
                piece.subtree_high = piece.subtree_high.max(child.subtree_high);
                piece.subtree_inline[0] = piece.subtree_inline[0].min(child.subtree_inline[0]);
                piece.subtree_inline[1] = piece.subtree_inline[1].max(child.subtree_inline[1]);
                if let (Some((_, bounds)), Some((_, child_bounds))) = (&mut piece.diagonals, child.diagonals) {
                    bounds.include(child_bounds);
                }
                piece.subtree_margin_dominated &= child.subtree_margin_dominated;
            }
        }
    }

    fn for_each_overlapping_piece<'a>(pieces: &'a [Piece], start: f64, end: f64, visit: &mut impl FnMut(&'a Piece)) {
        let (lower, rest) = pieces.split_at(pieces.len() / 2);
        let Some((piece, upper)) = rest.split_first() else {
            return;
        };
        if piece.subtree_high < start || pieces[0].y_range().0 > end {
            return;
        }
        Self::for_each_overlapping_piece(lower, start, end, visit);
        let (low, high) = piece.y_range();
        if high >= start && low <= end {
            visit(piece);
        }
        Self::for_each_overlapping_piece(upper, start, end, visit);
    }

    pub fn inline_edges(&self, clip_left: f64, clip_right: f64, start: f64, end: f64) -> Option<(f64, f64)> {
        let mut edges = (f64::INFINITY, f64::NEG_INFINITY);
        if self.margin > 0.0 {
            // With every edge center inside the clip, a pointwise extremal
            // curve also bounds each center's dilated contribution after
            // clipping. Filled intervals then cannot extend past the edges.
            let clip_contains_centers = clip_left <= self.control_inline[0] && self.control_inline[1] <= clip_right;
            Self::include_margin_edges(
                &self.pieces,
                [clip_left, clip_right],
                [start, end],
                self.margin,
                &mut edges,
                clip_contains_centers,
            );
            if clip_contains_centers || edges == (clip_left, clip_right) {
                return (edges.0 <= edges.1).then_some(edges);
            }
        }
        if let Some((left, right)) = self.fill_inline_edges(clip_left, clip_right, start, end) {
            edges = (edges.0.min(left), edges.1.max(right));
        }
        (edges.0 <= edges.1).then_some(edges)
    }

    fn include_margin_edges(
        pieces: &[Piece],
        [clip_left, clip_right]: [f64; 2],
        [start, end]: [f64; 2],
        margin: f64,
        edges: &mut (f64, f64),
        clip_contains_centers: bool,
    ) {
        let (lower, rest) = pieces.split_at(pieces.len() / 2);
        let Some((piece, upper)) = rest.split_first() else {
            return;
        };
        if clip_contains_centers && piece.subtree_margin_dominated {
            return;
        }
        let distance_from_band = |low: f64, high: f64| (start - high).max(low - end).max(0.0);
        // The nearest block distance gives an upper bound on every disk's inline reach in the subtree.
        let may_improve = |[left, right]: [f64; 2], diagonals: DiagonalBounds, distance, (best_left, best_right)| {
            if distance > margin {
                return false;
            }
            let reach = disk_inline_reach(margin, distance);
            let [diagonal_left, diagonal_right] = diagonals.inline_bounds(start, end, margin);
            let left = (left - reach).max(clip_left).max(diagonal_left);
            let right = (right + reach).min(clip_right).min(diagonal_right);
            left <= right && (left < best_left || right > best_right)
        };
        let (diagonals, subtree_diagonals) = piece.diagonals.unwrap();
        if !may_improve(
            piece.subtree_inline,
            subtree_diagonals,
            distance_from_band(pieces[0].y_range().0, piece.subtree_high),
            *edges,
        ) {
            return;
        }
        let (low, high) = piece.y_range();
        let (a, b) = (piece.first.x, piece.last.x);
        if !(clip_contains_centers && piece.margin_dominated)
            && (start == end || low != end + margin)
            && high != start - margin
            && may_improve([a.min(b), a.max(b)], diagonals, distance_from_band(low, high), *edges)
        {
            let (a, b) = piece.offset_edges(start, end, margin);
            let (a, b) = (a.max(clip_left), b.min(clip_right));
            if a <= b {
                *edges = (edges.0.min(a), edges.1.max(b));
            }
        }
        let band = [start, end];
        let clip = [clip_left, clip_right];
        let near = if low > start.midpoint(end) {
            [lower, upper]
        } else {
            [upper, lower]
        };
        for child in near {
            Self::include_margin_edges(child, clip, band, margin, edges, clip_contains_centers);
        }
    }

    fn fill_inline_edges(&self, clip_left: f64, clip_right: f64, start: f64, end: f64) -> Option<(f64, f64)> {
        if clip_left <= self.bounds[0] && self.bounds[2] <= clip_right {
            let left = Self::filled_inline_extreme(&self.pieces, start, end, 0, f64::INFINITY);
            let right = Self::filled_inline_extreme(&self.pieces, start, end, 1, f64::NEG_INFINITY);
            return (left <= right).then_some((left, right));
        }
        let mut left = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let (mut left_heights, mut right_heights) = (Vec::new(), Vec::new());
        Self::for_each_overlapping_piece(&self.pieces, start, end, &mut |piece| {
            let (low, high) = piece.y_range();
            if high < start || low > end || (low == end && start < end) {
                return;
            }
            if low == high {
                let min_x = piece.first.x.min(piece.last.x);
                let max_x = piece.first.x.max(piece.last.x);
                if min_x < clip_left && clip_left <= max_x && left_heights.last() != Some(&low) {
                    left_heights.push(low);
                }
                if min_x <= clip_right && clip_right < max_x && right_heights.last() != Some(&low) {
                    right_heights.push(low);
                }
                return;
            }
            if high == start {
                return;
            }
            let start_x = piece.x_at(low.max(start));
            let end_x = piece.x_at(high.min(end));
            let min_x = start_x.min(end_x).max(clip_left);
            let max_x = start_x.max(end_x).min(clip_right);
            if min_x <= max_x {
                left = left.min(min_x);
                right = right.max(max_x);
            }
        });

        if self.bounds[0] < clip_left && left > clip_left && self.fills_clip_side(clip_left, start, end, &left_heights)
        {
            left = clip_left;
            right = right.max(left);
        }
        if self.bounds[2] > clip_right
            && right < clip_right
            && self.fills_clip_side(clip_right, start, end, &right_heights)
        {
            right = clip_right;
            left = left.min(right);
        }
        (left <= right).then_some((left, right))
    }

    fn filled_inline_extreme(pieces: &[Piece], start: f64, end: f64, side: usize, mut best: f64) -> f64 {
        let (lower, rest) = pieces.split_at(pieces.len() / 2);
        let Some((piece, upper)) = rest.split_first() else {
            return best;
        };
        let improves = |a: f64, b: f64| if side == 0 { a < b } else { a > b };
        if piece.subtree_high <= start || pieces[0].y_range().0 > end || !improves(piece.subtree_inline[side], best) {
            return best;
        }
        let (low, high) = piece.y_range();
        if low != high && high > start && (low < end || low == end && start == end) {
            for x in [piece.x_at(low.max(start)), piece.x_at(high.min(end))] {
                if improves(x, best) {
                    best = x;
                }
            }
        }
        let bound = |child: &[Piece]| {
            child
                .get(child.len() / 2)
                .map_or(if side == 0 { f64::INFINITY } else { f64::NEG_INFINITY }, |p| {
                    p.subtree_inline[side]
                })
        };
        let (first, second) = if improves(bound(upper), bound(lower)) {
            (upper, lower)
        } else {
            (lower, upper)
        };
        best = Self::filled_inline_extreme(first, start, end, side, best);
        Self::filled_inline_extreme(second, start, end, side, best)
    }

    fn fills_clip_side(&self, x: f64, start: f64, end: f64, heights: &[f64]) -> bool {
        let middle = start.midpoint(end);
        if heights.is_empty() {
            let mut winding = 0;
            Self::for_each_overlapping_piece(&self.pieces, middle, middle, &mut |piece| {
                let (low, high) = piece.y_range();
                if low <= middle && middle < high && piece.x_at(middle) > x {
                    winding += piece.winding();
                }
            });
            return self.is_filled(winding);
        }
        let mut events = Vec::new();
        // A nonhorizontal edge crossing this side would already have included
        // it in the projection. Each remaining edge contributes to winding
        // either throughout its overlap or not at all.
        Self::for_each_overlapping_piece(&self.pieces, start, end, &mut |piece| {
            let (low, high) = piece.y_range();
            if low < high && high > start && (low < end || start == end) && piece.x_at(low.max(start)) > x {
                let winding = piece.winding();
                events.extend([(low, winding), (high, -winding)]);
            }
        });
        events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut events = events.into_iter().peekable();
        let mut winding = 0i64;
        let mut query = |y, include_before| {
            while events.peek().is_some_and(|&(at, _)| at < y) {
                winding += events.next().unwrap().1;
            }
            if include_before && y > start && self.is_filled(winding) {
                return true;
            }
            while events.peek().is_some_and(|&(at, _)| at == y) {
                winding += events.next().unwrap().1;
            }
            self.is_filled(winding)
        };
        let (lower, upper) = heights.split_at(heights.partition_point(|&height| height <= middle));
        lower.iter().any(|&y| query(y, true)) || query(middle, false) || upper.iter().any(|&y| query(y, true))
    }

    fn is_filled(&self, winding: i64) -> bool {
        match self.fill_rule {
            WindingRule::Nonzero => winding != 0,
            WindingRule::EvenOdd => winding % 2 != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::FloatPoint;

    #[test]
    fn staggered_projection_is_ineligible_even_if_only_one_span_overlaps() {
        let mut path = Path::new();
        for (x, y) in [(0.0, 0.0), (30.0, 10.0)] {
            path.move_to(FloatPoint { x, y });
            path.line_to(FloatPoint { x: x + 20.0, y });
            path.line_to(FloatPoint { x, y: 100.0 });
            path.close();
        }
        let clip = [0.0, 100.0];
        let projection = PathProjection::new(&path, WindingRule::Nonzero, 0.0, 100.0).unwrap();
        assert!(projection.sliding_edges(clip, clip, [0.0, 5.0], 1.0, true).is_none());
        assert!(projection.sliding_edges(clip, clip, [0.0, 100.0], 1.0, true).is_none());
    }

    #[test]
    fn common_span_projection_with_many_edges_is_ineligible() {
        let mut path = Path::new();
        for stripe in 0..9 {
            let x = (stripe * 2) as f32;
            path.move_to(FloatPoint { x, y: 0.0 });
            path.line_to(FloatPoint { x: x + 1.0, y: 0.0 });
            path.line_to(FloatPoint { x: x + 1.0, y: 100.0 });
            path.line_to(FloatPoint { x, y: 100.0 });
            path.close();
        }
        let clip = [0.0, 100.0];
        let projection = PathProjection::new(&path, WindingRule::Nonzero, 0.0, 100.0).unwrap();
        assert!(projection.sliding_edges(clip, clip, clip, 1.0, true).is_none());
        assert_eq!(projection.inline_edges(0.0, 100.0, 1.0, 2.0), Some((0.0, 17.0)));
    }

    #[test]
    fn sliding_piece_envelopes_match_path_projection_with_margin() {
        let mut path = Path::new();
        path.move_to(FloatPoint { x: 0.0, y: 0.0 });
        path.line_to(FloatPoint { x: 140.0, y: 0.0 });
        path.quadratic_bezier_curve_to(FloatPoint { x: 60.0, y: 50.0 }, FloatPoint { x: 60.0, y: 100.0 });
        path.line_to(FloatPoint { x: 0.0, y: 100.0 });
        path.close();
        let clip = [0.0, 160.0];
        for margin in [0.0, 1.0 / 64.0, 8.0] {
            let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, 0.0, 140.0, margin).unwrap();
            for block_clip in [[0.0, 140.0], [20.0, 75.0]] {
                let edges = projection
                    .sliding_edges(clip, block_clip, [0.0, 140.0], 1.0, true)
                    .unwrap();
                for i in 0..(140 * 64) {
                    let start = f64::from(i) / 64.0;
                    let outer = edges.iter().filter_map(|edge| edge.at(start)).max_by(f64::total_cmp);
                    let clipped_start = start.max(block_clip[0]);
                    let clipped_end = (start + 1.0).min(block_clip[1]);
                    let expected = (clipped_start < clipped_end)
                        .then(|| projection.inline_edges(clip[0], clip[1], clipped_start, clipped_end))
                        .flatten()
                        .map(|(_, right)| right);
                    assert_eq!(
                        outer, expected,
                        "start={start}, margin={margin}, block_clip={block_clip:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn inline_projection_finds_the_extremes_of_full_height_stripes() {
        let mut path = Path::new();
        for stripe in 0..1_000 {
            let left = (stripe * 2) as f32;
            let right = left + 1.0;
            path.move_to(FloatPoint { x: left, y: 10.0 });
            path.line_to(FloatPoint { x: right, y: 10.0 });
            path.line_to(FloatPoint { x: right, y: 80000.0 });
            path.line_to(FloatPoint { x: left, y: 80000.0 });
            path.close();
        }
        let projection = PathProjection::new(&path, WindingRule::Nonzero, 0.0, 80010.0).unwrap();
        assert_eq!(projection.inline_edges(0.0, 2000.0, 20.0, 36.0), Some((0.0, 1999.0)));
        assert_eq!(projection.inline_edges(0.0, 2000.0, 10.0, 10.0), Some((0.0, 1999.0)));
        assert_eq!(projection.inline_edges(0.0, 2000.0, 0.0, 10.0), None);
        assert_eq!(projection.inline_edges(0.0, 2000.0, 80000.0, 80001.0), None);
        assert_eq!(projection.inline_edges(0.0, 2000.0, 80000.0, 80000.0), None);
    }

    #[test]
    fn inline_projection_matches_exhaustive_scan_of_curved_subpaths() {
        let point = |x, y| FloatPoint { x, y };
        let mut path = Path::new();
        for (x, y) in [(100.0, 0.0), (30.0, 40.0), (65.0, 44.0), (190.0, 80.0)] {
            path.move_to(point(x, y));
            path.cubic_bezier_curve_to(point(x + 24.0, y - 4.0), point(x + 38.0, y + 22.0), point(x, y + 20.0));
            path.quadratic_bezier_curve_to(point(x - 25.0, y + 8.0), point(x, y));
            path.close();
        }
        let projection = PathProjection::new(&path, WindingRule::Nonzero, -10.0, 110.0).unwrap();
        let check_slice = |start, end| {
            let mut edges = (f64::INFINITY, f64::NEG_INFINITY);
            for piece in &projection.pieces {
                let (low, high) = piece.y_range();
                if low == high || high <= start || low > end || (low == end && start < end) {
                    continue;
                }
                for x in [piece.x_at(low.max(start)), piece.x_at(high.min(end))] {
                    edges = (edges.0.min(x), edges.1.max(x));
                }
            }
            let expected = (edges.0 <= edges.1).then_some(edges);
            assert_eq!(
                projection.inline_edges(0.0, 240.0, start, end),
                expected,
                "slice {start}..{end}"
            );
        };
        // Both global inline extremes lie outside this slice.
        check_slice(5.0, 15.0);
        let mut seed = 1_u32;
        let mut sample = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / f64::from(1 << 24)
        };
        for _ in 0..1024 {
            let start = sample() * 125.0 - 12.0;
            check_slice(start, start + sample() * 25.0);
            check_slice(start, start);
        }
    }

    #[test]
    fn margin_reaches_the_clip_from_pieces_whose_centers_are_outside_it() {
        let mut path = Path::new();
        path.move_to(FloatPoint { x: 20.0, y: -8.0 });
        path.line_to(FloatPoint { x: 40.0, y: -8.0 });
        let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, 0.0, 50.0, 10.0).unwrap();
        assert_eq!(projection.inline_edges(0.0, 43.0, 0.0, 1.0), Some((14.0, 43.0)));
        assert_eq!(projection.inline_edges(0.0, 43.0, 3.0, 4.0), None);
    }

    #[test]
    fn margin_point_queries_and_tangent_bands_agree_with_exhaustive_projection() {
        let point = |x, y| FloatPoint { x, y };
        let mut path = Path::new();
        path.move_to(point(20.0, 10.0));
        path.quadratic_bezier_curve_to(point(25.0, 15.0), point(30.0, 20.0));
        path.line_to(point(20.0, 20.0));
        path.close();
        let margin = 5.0;
        let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, 0.0, 30.0, margin).unwrap();
        // Block ranges include their start but not their end. A point at the
        // leading tangent hits the contour; a band ending there does not.
        for (start, end, expected) in [
            (4.0, 5.0, None),
            (5.0, 5.0, Some((20.0, 20.0))),
            (5.0, 6.0, projection.inline_edges(0.0, 40.0, 5.0, 6.0)),
            (25.0, 25.0, None),
            (25.0, 26.0, None),
        ] {
            let mut exhaustive = (f64::INFINITY, f64::NEG_INFINITY);
            for piece in &projection.pieces {
                let (low, high) = piece.y_range();
                if low > end + margin || (low == end + margin && start < end) || high <= start - margin {
                    continue;
                }
                let (left, right) = piece.offset_edges(start, end, margin);
                exhaustive.0 = exhaustive.0.min(left);
                exhaustive.1 = exhaustive.1.max(right);
            }
            let exhaustive = (exhaustive.0 <= exhaustive.1).then_some(exhaustive);
            assert_eq!(exhaustive, expected);
            assert_eq!(projection.inline_edges(0.0, 40.0, start, end), exhaustive);
        }
        assert_eq!(projection.inline_edges(15.0, 15.0, 20.0, 20.0), Some((15.0, 15.0)));
    }

    #[test]
    fn diagonal_bound_keeps_the_inline_extent_correlated_with_block_distance() {
        let curve = Curve::Quad([Point::new(10.0, 0.0), Point::new(15.0, 5.0), Point::new(30.0, 20.0)]);
        let bounds = DiagonalBounds::for_curve(&curve).inline_bounds(10.0, 10.0, 5.0);
        let reach = 5.0 * std::f64::consts::SQRT_2;
        assert!(bounds[0] <= 20.0 - reach && bounds[0] > 20.0 - reach - 1e-12);
        assert!(bounds[1] >= 20.0 + reach && bounds[1] < 20.0 + reach + 1e-12);
    }

    #[test]
    fn repeated_margin_segments_share_geometry_but_keep_their_winding() {
        let mut path = Path::new();
        for _ in 0..2 {
            path.move_to(FloatPoint { x: -10.0, y: 0.0 });
            path.line_to(FloatPoint { x: 110.0, y: 0.0 });
            path.line_to(FloatPoint { x: 110.0, y: 100.0 });
            path.line_to(FloatPoint { x: -10.0, y: 100.0 });
            path.close();
        }
        for (rule, expected) in [(WindingRule::EvenOdd, None), (WindingRule::Nonzero, Some((0.0, 100.0)))] {
            let projection = PathProjection::with_margin(&path, rule, 0.0, 100.0, 5.0).unwrap();
            assert_eq!(projection.pieces.len(), 4);
            assert_eq!(projection.inline_edges(0.0, 100.0, 50.0, 51.0), expected);
            assert_eq!(projection.inline_edges(0.0, 100.0, 1.0, 2.0), Some((0.0, 100.0)));
        }
    }

    #[test]
    fn aligned_margin_curves_can_only_be_skipped_when_the_clip_contains_the_centers() {
        let point = |x, y| FloatPoint { x, y };
        let mut path = Path::new();
        for x in [10.0, 20.0, 30.0] {
            path.move_to(point(x, 0.0));
            path.quadratic_bezier_curve_to(point(x + 2.0, 10.0), point(x, 20.0));
            path.close();
        }
        let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, 0.0, 20.0, 2.0).unwrap();
        assert!(projection.pieces.iter().any(|piece| piece.margin_dominated));
        assert_eq!(projection.inline_edges(0.0, 40.0, 10.0, 11.0), Some((8.0, 33.0)));
        assert_eq!(projection.inline_edges(19.0, 21.5, 10.0, 11.0), Some((19.0, 21.5)));
    }

    #[test]
    fn margin_subtree_pruning_agrees_with_projecting_every_piece() {
        let point = |x, y| FloatPoint { x, y };
        let mut path = Path::new();
        path.move_to(point(-10.0, 0.0));
        path.cubic_bezier_curve_to(point(55.0, 10.0), point(30.0, 40.0), point(5.0, 20.0));
        path.quadratic_bezier_curve_to(point(15.0, 10.0), point(0.0, 30.0));
        path.line_to(point(-5.0, 35.0));
        path.close();
        let margin = 7.0;
        let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, -10.0, 45.0, margin).unwrap();
        for (left, right) in [(-30.0, 70.0), (0.0, 20.0), (35.0, 55.0)] {
            for line in -10..45 {
                let start = f64::from(line) + 0.125;
                let end = start + 2.5;
                let mut expected = projection
                    .fill_inline_edges(left, right, start, end)
                    .unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
                for piece in &projection.pieces {
                    let (low, high) = piece.y_range();
                    if low >= end + margin || high <= start - margin {
                        continue;
                    }
                    let (a, b) = piece.offset_edges(start, end, margin);
                    let (a, b) = (a.max(left), b.min(right));
                    if a <= b {
                        expected = (expected.0.min(a), expected.1.max(b));
                    }
                }
                assert_eq!(
                    projection.inline_edges(left, right, start, end),
                    (expected.0 <= expected.1).then_some(expected)
                );
            }
        }
    }

    #[test]
    fn margin_curve_offset_extrema_agree_with_sampled_disks() {
        let point = |x, y| FloatPoint { x, y };
        for (controls, weight) in [
            (vec![point(0.0, 0.0), point(45.0, 21.0), point(4.0, 52.0)], 1.0),
            (vec![point(0.0, 0.0), point(-45.0, 21.0), point(4.0, 52.0)], 0.6),
            (
                vec![point(0.0, 0.0), point(58.0, 4.0), point(-38.0, 40.0), point(4.0, 52.0)],
                1.0,
            ),
        ] {
            let mut path = Path::new();
            path.move_to(controls[0]);
            match *controls {
                [_, p1, p2] if weight == 1.0 => path.quadratic_bezier_curve_to(p1, p2),
                [_, p1, p2] => path.geometry.contour_conic_to(p1, p2, weight),
                [_, p1, p2, p3] => path.cubic_bezier_curve_to(p1, p2, p3),
                _ => unreachable!(),
            }
            path.close();
            let sample = |t: f64| {
                let u = 1.0 - t;
                let weights = if controls.len() == 3 {
                    [u * u, 2.0 * f64::from(weight) * u * t, t * t, 0.0]
                } else {
                    [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t]
                };
                let total = weights.iter().sum::<f64>();
                let coordinate = |get: fn(FloatPoint) -> f32| {
                    controls
                        .iter()
                        .zip(weights)
                        .map(|(&p, w)| f64::from(get(p)) * w)
                        .sum::<f64>()
                        / total
                };
                (coordinate(|p| p.x), coordinate(|p| p.y))
            };
            let margin = 12.0f64;
            let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, -12.0, 64.0, margin).unwrap();
            for (start, end) in [(5.25, 5.25), (12.25, 13.5), (26.0, 29.0), (41.0, 42.25), (48.5, 48.5)] {
                let mut expected = (f64::INFINITY, f64::NEG_INFINITY);
                let mut include = |(x, y): (f64, f64)| {
                    let distance = y - y.clamp(start, end);
                    let reach_squared = margin.powi(2) - distance.powi(2);
                    if reach_squared >= 0.0 {
                        let reach = reach_squared.sqrt();
                        expected.0 = expected.0.min(x - reach);
                        expected.1 = expected.1.max(x + reach);
                    }
                };
                for step in 0..=65536 {
                    let t = f64::from(step) / 65536.0;
                    include(sample(t));
                    include((4.0 * t, 52.0 * t));
                }
                let (left, right) = projection.inline_edges(-100.0, 100.0, start, end).unwrap();
                assert!(
                    (expected.0 - left).abs() < 0.001 && (right - expected.1).abs() < 0.001,
                    "{controls:?}, band {start}..{end}: ({left}, {right}) vs sampled {expected:?}"
                );
                assert!(left <= expected.0 + 1e-9 && right >= expected.1 - 1e-9);
            }
        }
    }

    #[test]
    fn distinct_horizontal_crossings_preserve_fill_between_crossings() {
        let mut path = Path::new();
        for (top, bottom) in [(1.0, 2.0), (1.0, 2.0), (3.0, 4.0), (4.0, 5.0), (4.0, 5.0)] {
            path.move_to(FloatPoint { x: -10.0, y: top });
            path.line_to(FloatPoint { x: 10.0, y: top });
            path.line_to(FloatPoint { x: 10.0, y: bottom });
            path.line_to(FloatPoint { x: -10.0, y: bottom });
            path.close();
        }
        let projection = PathProjection::new(&path, WindingRule::EvenOdd, 0.0, 10.0).unwrap();
        assert_eq!(projection.inline_edges(-5.0, 5.0, 0.0, 10.0), Some((-5.0, 5.0)));
        assert_eq!(projection.inline_edges(-5.0, 5.0, 0.0, 3.0), None);
        assert_eq!(projection.inline_edges(-5.0, 5.0, 4.0, 10.0), None);
    }

    #[test]
    fn coincident_horizontal_crossings_follow_the_fill_rule() {
        let mut path = Path::new();
        for extent in [10.0, 20.0] {
            path.move_to(FloatPoint { x: -extent, y: 0.0 });
            path.line_to(FloatPoint { x: extent, y: 0.0 });
            path.line_to(FloatPoint { x: extent, y: 20.0 });
            path.line_to(FloatPoint { x: -extent, y: 20.0 });
            path.close();
        }
        for (rule, expected) in [(WindingRule::EvenOdd, None), (WindingRule::Nonzero, Some((-5.0, 5.0)))] {
            let projection = PathProjection::new(&path, rule, 0.0, 20.0).unwrap();
            assert_eq!(projection.inline_edges(-5.0, 5.0, 0.0, 10.0), expected);
        }
    }

    #[test]
    fn indexed_slice_keeps_long_edges_and_skips_disjoint_ranges() {
        let mut path = Path::new();
        path.move_to(FloatPoint { x: 0.0, y: 0.0 });
        for y in 0..1000 {
            path.line_to(FloatPoint {
                x: 100.0 - (y % 2) as f32,
                y: y as f32,
            });
        }
        path.line_to(FloatPoint { x: 0.0, y: 999.0 });
        path.close();
        let projection = PathProjection::new(&path, WindingRule::Nonzero, 0.0, 999.0).unwrap();
        let mut candidates = 0;
        PathProjection::for_each_overlapping_piece(&projection.pieces, 500.25, 500.75, &mut |_| candidates += 1);
        assert_eq!(candidates, 2);
        assert_eq!(projection.inline_edges(0.0, 100.0, 500.25, 500.75), Some((0.0, 99.75)));
        assert_eq!(projection.inline_edges(10.0, 90.0, 500.25, 500.75), Some((10.0, 90.0)));

        let clipped = PathProjection::new(&path, WindingRule::Nonzero, 500.25, 500.75).unwrap();
        assert_eq!(clipped.pieces.len(), 2);
        assert_eq!(clipped.inline_edges(10.0, 90.0, 500.25, 500.75), Some((10.0, 90.0)));
        assert!(PathProjection::new(&path, WindingRule::Nonzero, 1000.0, 1001.0).is_none());
    }
}
