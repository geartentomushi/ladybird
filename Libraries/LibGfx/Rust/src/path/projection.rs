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

fn uncanceled_segments(path: &Path, fill_rule: WindingRule) -> Vec<Segment> {
    let mut segments = Vec::new();
    for_each_filled_segment(&path.geometry, |segment| {
        let kind = match segment {
            Segment::Line(_) => 0,
            Segment::Quad(_) => 1,
            Segment::Conic(_, weight) => 2 | (u64::from(weight.to_bits()) << 2),
            Segment::Cubic(_) => 3,
        };
        let key_for = |points: &[crate::geometry::FloatPoint], reverse: bool| {
            let mut key = [0; 9];
            key[0] = kind;
            for (i, point) in points.iter().enumerate() {
                let i = if reverse { points.len() - i - 1 } else { i };
                key[2 * i + 1] = u64::from((point.x + 0.0).to_bits());
                key[2 * i + 2] = u64::from((point.y + 0.0).to_bits());
            }
            key
        };
        let forward = key_for(segment.points(), false);
        let reverse = key_for(segment.points(), true);
        if forward != reverse {
            segments.push((forward.min(reverse), forward < reverse, segment));
        }
    });
    segments.sort_unstable_by_key(|&(key, forward, _)| (key, forward));
    let mut kept = Vec::new();
    for group in segments.chunk_by(|a, b| a.0 == b.0) {
        if matches!(fill_rule, WindingRule::EvenOdd) {
            if group.len() % 2 != 0 {
                kept.push(group[0].2);
            }
        } else {
            let reverse = group.partition_point(|&(_, forward, _)| !forward);
            let forward = group.len() - reverse;
            let uncanceled = if reverse > forward {
                &group[forward..reverse]
            } else {
                &group[2 * reverse..]
            };
            kept.extend(uncanceled.iter().map(|entry| entry.2));
        }
    }
    kept
}
use crate::paint_enums::WindingRule;
use std::mem::size_of;

#[derive(Debug, PartialEq)]
struct Piece {
    curve: Curve,
    from: f64,
    to: f64,
    first: Point,
    last: Point,
    subtree_high: f64,
    subtree_inline: [f64; 2],
}

fn disk_inline_reach(margin: f64, distance: f64) -> f64 {
    let distance = distance.min(margin);
    ((margin - distance) * (margin + distance)).sqrt()
}

impl Piece {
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

/// The projection of a path's fill and edges in a horizontal slice.
#[derive(Debug, PartialEq)]
pub struct PathProjection {
    pieces: Vec<Piece>,
    boundaries: Vec<f64>,
    bounds: [f64; 4],
    fill_rule: WindingRule,
    margin: f64,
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
        let append_segment = |segment| {
            let curve = Curve::from_segment(&segment);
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
                });
            }
        };
        if margin > 0.0 {
            uncanceled_segments(path, fill_rule)
                .into_iter()
                .for_each(append_segment);
        } else {
            for_each_filled_segment(&path.geometry, append_segment);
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
        Some(Self {
            pieces,
            boundaries,
            bounds,
            fill_rule,
            margin,
        })
    }

    pub fn bounds(&self) -> [f64; 4] {
        self.bounds
    }

    pub fn block_boundaries(&self) -> &[f64] {
        &self.boundaries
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
            }
        }
    }

    fn for_each_overlapping_piece(pieces: &[Piece], start: f64, end: f64, visit: &mut impl FnMut(&Piece)) {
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
            Self::include_margin_edges(
                &self.pieces,
                [clip_left, clip_right],
                [start, end],
                self.margin,
                &mut edges,
            );
            if edges == (clip_left, clip_right) {
                return Some(edges);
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
    ) {
        let (lower, rest) = pieces.split_at(pieces.len() / 2);
        let Some((piece, upper)) = rest.split_first() else {
            return;
        };
        let distance_from_band = |low: f64, high: f64| (start - high).max(low - end).max(0.0);
        // The nearest block distance gives an upper bound on every disk's inline reach in the subtree.
        let may_improve = |[left, right]: [f64; 2], distance, (best_left, best_right)| {
            if distance > margin {
                return false;
            }
            let reach = disk_inline_reach(margin, distance);
            let left = (left - reach).max(clip_left);
            let right = (right + reach).min(clip_right);
            left <= right && (left < best_left || right > best_right)
        };
        if !may_improve(
            piece.subtree_inline,
            distance_from_band(pieces[0].y_range().0, piece.subtree_high),
            *edges,
        ) {
            return;
        }
        let (low, high) = piece.y_range();
        let (a, b) = (piece.first.x, piece.last.x);
        if ((start == end || low != end + margin) && high != start - margin)
            && may_improve([a.min(b), a.max(b)], distance_from_band(low, high), *edges)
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
            Self::include_margin_edges(child, clip, band, margin, edges);
        }
    }

    fn fill_inline_edges(&self, clip_left: f64, clip_right: f64, start: f64, end: f64) -> Option<(f64, f64)> {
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

    fn fills_clip_side(&self, x: f64, start: f64, end: f64, heights: &[f64]) -> bool {
        let middle = start.midpoint(end);
        if heights.is_empty() {
            let mut winding = 0;
            Self::for_each_overlapping_piece(&self.pieces, middle, middle, &mut |piece| {
                let (low, high) = piece.y_range();
                if low <= middle && middle < high && piece.x_at(middle) > x {
                    winding += if piece.first.y < piece.last.y { 1 } else { -1 };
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
                let winding = if piece.first.y < piece.last.y { 1 } else { -1 };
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
    fn margin_reaches_the_clip_from_pieces_whose_centers_are_outside_it() {
        let mut path = Path::new();
        path.move_to(FloatPoint { x: 20.0, y: -8.0 });
        path.line_to(FloatPoint { x: 40.0, y: -8.0 });
        path.line_to(FloatPoint { x: 40.0, y: -9.0 });
        path.line_to(FloatPoint { x: 20.0, y: -9.0 });
        path.close();
        let projection = PathProjection::with_margin(&path, WindingRule::Nonzero, 0.0, 50.0, 10.0).unwrap();
        assert_eq!(projection.inline_edges(0.0, 43.0, 0.0, 1.0), Some((14.0, 43.0)));
        assert_eq!(projection.inline_edges(0.0, 43.0, 3.0, 4.0), None);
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
