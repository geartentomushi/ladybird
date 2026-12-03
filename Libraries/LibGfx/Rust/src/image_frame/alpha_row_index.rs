/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use std::ops::Range;

#[derive(Debug)]
pub struct AlphaRowIndex {
    dimensions: [usize; 2],
    bands: Vec<usize>,
    extrema: Vec<[u32; 2]>,
    coverage: Vec<Coverage>,
    coverage_bytes: usize,
    occupied_rows: [usize; 2],
}

const EMPTY: [u32; 2] = [u32::MAX, 0];

fn merge_runs(left: &[[u32; 2]], right: &[[u32; 2]]) -> Vec<[u32; 2]> {
    let mut left = left.iter().copied().peekable();
    let mut right = right.iter().copied().peekable();
    let mut merged = Vec::<[u32; 2]>::new();
    loop {
        let next = match (left.peek(), right.peek()) {
            (None, None) => break,
            (Some(_), None) => left.next(),
            (None, Some(_)) => right.next(),
            (Some(a), Some(b)) if a[0] <= b[0] => left.next(),
            (Some(_), Some(_)) => right.next(),
        };
        let [start, end] = next.unwrap();
        if let Some(last) = merged.last_mut()
            && start <= last[1]
        {
            last[1] = last[1].max(end);
        } else {
            merged.push([start, end]);
        }
    }
    merged
}

#[derive(Debug, PartialEq)]
enum Coverage {
    Runs(Box<[[u32; 2]]>),
    Bits(Box<[CoverageWord]>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct CoverageWord {
    bits: u64,
    previous: u32,
    next: u32,
}

impl Coverage {
    fn from_runs(runs: &[[u32; 2]], columns: u32) -> Self {
        let words = (columns as usize).div_ceil(64);
        if size_of_val(runs) <= words * size_of::<CoverageWord>() {
            return Self::Runs(runs.into());
        }
        let mut bits = vec![CoverageWord::default(); words];
        Self::add_runs(&mut bits, runs);
        Self::summarize(bits)
    }

    fn add_runs(bits: &mut [CoverageWord], runs: &[[u32; 2]]) {
        for &[start, end] in runs {
            let (first, last) = (start as usize / 64, (end as usize - 1) / 64);
            let first_mask = u64::MAX << (start % 64);
            let last_mask = u64::MAX >> (63 - (end - 1) % 64);
            if first == last {
                bits[first].bits |= first_mask & last_mask;
            } else {
                bits[first].bits |= first_mask;
                for word in &mut bits[first + 1..last] {
                    word.bits = u64::MAX;
                }
                bits[last].bits |= last_mask;
            }
        }
    }

    fn summarize(mut bits: Vec<CoverageWord>) -> Self {
        let mut previous = u32::MAX;
        for (index, word) in bits.iter_mut().enumerate() {
            word.previous = previous;
            if word.bits != 0 {
                previous = index as u32;
            }
        }
        let mut next = u32::MAX;
        for (index, word) in bits.iter_mut().enumerate().rev() {
            word.next = next;
            if word.bits != 0 {
                next = index as u32;
            }
        }
        Self::Bits(bits.into_boxed_slice())
    }

    fn union(&self, other: &Self, columns: u32) -> Self {
        if let (Self::Runs(left), Self::Runs(right)) = (self, other) {
            return Self::from_runs(&merge_runs(left, right), columns);
        }
        let mut result = vec![CoverageWord::default(); (columns as usize).div_ceil(64)];
        for coverage in [self, other] {
            match coverage {
                Self::Runs(runs) => Self::add_runs(&mut result, runs),
                Self::Bits(bits) => {
                    for (out, input) in result.iter_mut().zip(bits) {
                        out.bits |= input.bits;
                    }
                }
            }
        }
        Self::compact_union(result, columns)
    }

    fn compact_union(bits: Vec<CoverageWord>, columns: u32) -> Self {
        let mut carry = 0;
        let run_count = bits
            .iter()
            .map(|word| {
                let preceding_bits = (word.bits << 1) | carry;
                carry = word.bits >> 63;
                (word.bits & !preceding_bits).count_ones() as usize
            })
            .sum::<usize>();
        if run_count * size_of::<[u32; 2]>() > size_of_val(bits.as_slice()) {
            return Self::summarize(bits);
        }

        let mut runs = Vec::with_capacity(run_count);
        let mut start = None;
        carry = 0;
        for (index, word) in bits.iter().enumerate() {
            let mut transitions = word.bits ^ ((word.bits << 1) | carry);
            carry = word.bits >> 63;
            while transitions != 0 {
                let column = index as u32 * 64 + transitions.trailing_zeros();
                if let Some(start) = start.take() {
                    runs.push([start, column]);
                } else {
                    start = Some(column);
                }
                transitions &= transitions - 1;
            }
        }
        if let Some(start) = start {
            runs.push([start, columns]);
        }
        Self::Runs(runs.into_boxed_slice())
    }

    fn heap_size(&self) -> usize {
        match self {
            Self::Runs(runs) => size_of_val(runs.as_ref()),
            Self::Bits(bits) => size_of_val(bits.as_ref()),
        }
    }

    fn clipped(&self, columns: u32, scale: impl Fn(u32) -> f64, clip: [f64; 2], reach: f64) -> Option<[u32; 2]> {
        let before = |end| scale(end) + reach < clip[0];
        let through = |start| scale(start) - reach <= clip[1];
        match self {
            Self::Runs(runs) => {
                let first = runs.partition_point(|run| before(run[1]));
                let last = runs.partition_point(|run| through(run[0]));
                (first < last).then(|| [runs[first][0], runs[last - 1][1]])
            }
            Self::Bits(bits) => {
                let first = partition_columns(columns, |pixel| before(pixel + 1));
                let end = partition_columns(columns, through);
                if first >= end {
                    return None;
                }
                let last = end - 1;
                let (mut first_word, mut last_word) = (first as usize / 64, last as usize / 64);
                let bits_in_clip = |index: usize| {
                    let low = if index == first as usize / 64 { first % 64 } else { 0 };
                    let high = if index == last as usize / 64 { last % 64 } else { 63 };
                    bits[index].bits & (u64::MAX << low) & (u64::MAX >> (63 - high))
                };
                if bits_in_clip(first_word) == 0 {
                    first_word = bits[first_word].next as usize;
                }
                if bits_in_clip(last_word) == 0 {
                    last_word = bits[last_word].previous as usize;
                    if last_word == u32::MAX as usize {
                        return None;
                    }
                }
                if first_word > last_word {
                    return None;
                }
                let left = bits_in_clip(first_word);
                let right = bits_in_clip(last_word);
                (left != 0 && right != 0).then(|| {
                    [
                        first_word as u32 * 64 + left.trailing_zeros(),
                        last_word as u32 * 64 + 64 - right.leading_zeros(),
                    ]
                })
            }
        }
    }
}

fn partition_columns(columns: u32, before: impl Fn(u32) -> bool) -> u32 {
    let (mut first, mut end) = (0, columns);
    while first < end {
        let middle = first + (end - first) / 2;
        if before(middle) {
            first = middle + 1;
        } else {
            end = middle;
        }
    }
    first
}

fn tree_storage_bytes(bands_capacity: usize, leaves: usize) -> usize {
    bands_capacity * size_of::<usize>() + 2 * leaves * (size_of::<[u32; 2]>() + size_of::<Coverage>())
}

impl AlphaRowIndex {
    #[cfg(test)]
    pub(crate) fn new(rows: usize, columns: u32, scan: impl FnOnce(&mut dyn FnMut(usize, Range<usize>))) -> Self {
        Self::new_bounded(rows, columns, usize::MAX, |visit| {
            scan(&mut |row, run| assert!(visit(row, run)));
        })
        .unwrap()
    }

    pub(crate) fn new_bounded(
        rows: usize,
        columns: u32,
        budget: usize,
        scan: impl FnOnce(&mut dyn FnMut(usize, Range<usize>) -> bool),
    ) -> Option<Self> {
        let mut bands = Vec::new();
        let mut row_coverage = Vec::new();
        let mut row_extrema = Vec::new();
        let mut pending = Vec::new();
        let mut coverage_bytes = 0_usize;
        let mut exhausted = false;
        let mut append = |end, row: &[[u32; 2]]| {
            if exhausted {
                return false;
            }
            let coverage = Coverage::from_runs(row, columns);
            if row_coverage.last() == Some(&coverage) {
                *bands.last_mut().unwrap() = end;
            } else {
                bands.push(end);
                row_coverage.push(coverage);
                row_extrema.push(row.first().zip(row.last()).map_or(EMPTY, |(a, b)| [a[0], b[1]]));
                coverage_bytes = coverage_bytes.saturating_add(row_coverage.last().unwrap().heap_size());
                exhausted = tree_storage_bytes(bands.capacity(), bands.len().next_power_of_two())
                    .saturating_add(coverage_bytes)
                    > budget;
            }
            !exhausted
        };
        let mut y = 0;
        scan(&mut |row, run| {
            if row != y {
                if !append(y + 1, &pending) {
                    return false;
                }
                pending.clear();
                if row > y + 1 && !append(row, &[]) {
                    return false;
                }
                y = row;
            }
            pending.push([run.start as u32, run.end as u32]);
            true
        });
        if rows > 0 {
            let fits = append(y + 1, &pending);
            if fits && y + 1 < rows {
                append(rows, &[]);
            }
        }
        let leaves = bands.len().next_power_of_two();
        let tree_bytes = tree_storage_bytes(bands.capacity(), leaves);
        if exhausted || tree_bytes.saturating_add(coverage_bytes) > budget {
            return None;
        }
        let mut extrema = vec![EMPTY; 2 * leaves];
        extrema[leaves..leaves + bands.len()].copy_from_slice(&row_extrema);
        let occupied_rows = row_extrema
            .iter()
            .position(|&range| range != EMPTY)
            .map_or([0; 2], |first| {
                [
                    first.checked_sub(1).map_or(0, |previous| bands[previous]),
                    bands[row_extrema.iter().rposition(|&range| range != EMPTY).unwrap()],
                ]
            });
        let mut coverage = Vec::with_capacity(2 * leaves);
        coverage.resize_with(leaves, || Coverage::Runs(Box::default()));
        coverage.append(&mut row_coverage);
        coverage.resize_with(2 * leaves, || Coverage::Runs(Box::default()));
        for node in (1..leaves).rev() {
            let [a, b] = extrema[node * 2];
            let [c, d] = extrema[node * 2 + 1];
            extrema[node] = [a.min(c), b.max(d)];
            coverage[node] = coverage[node * 2].union(&coverage[node * 2 + 1], columns);
            coverage_bytes = coverage_bytes.saturating_add(coverage[node].heap_size());
            if tree_bytes.saturating_add(coverage_bytes) > budget {
                return None;
            }
        }
        Some(Self {
            dimensions: [columns as usize, rows],
            bands,
            extrema,
            coverage,
            coverage_bytes,
            occupied_rows,
        })
    }

    pub fn heap_size(&self) -> usize {
        self.bands.capacity() * size_of::<usize>()
            + self.extrema.capacity() * size_of::<[u32; 2]>()
            + self.coverage.capacity() * size_of::<Coverage>()
            + self.coverage_bytes
    }

    pub fn dimensions(&self) -> [usize; 2] {
        self.dimensions
    }

    pub fn bounds(&self) -> Option<([u32; 2], [usize; 2])> {
        let extrema = self.extrema[1];
        (extrema != EMPTY).then_some((extrema, self.occupied_rows))
    }

    pub fn boundary_count(&self) -> usize {
        self.bands.len() + 1
    }

    pub fn boundary(&self, index: usize) -> usize {
        self.block_start(index)
    }

    fn block_start(&self, band: usize) -> usize {
        band.checked_sub(1).map_or(0, |previous| self.bands[previous])
    }

    pub fn block_edge(&self, row: usize, block_extent: f64) -> f64 {
        row as f64 * block_extent / self.dimensions[1] as f64
    }

    pub fn inline_edges(
        &self,
        size: [f64; 2],
        clip: [f64; 2],
        band: [f64; 2],
        margin: f64,
        reversed: bool,
    ) -> Option<[f64; 2]> {
        let mut edges = [f64::INFINITY, f64::NEG_INFINITY];
        self.query(
            1,
            0..self.extrema.len() / 2,
            &Query {
                inline_scale: size[0] / self.dimensions[0] as f64,
                block_extent: size[1],
                clip,
                band,
                margin,
                reversed,
                #[cfg(test)]
                visited: std::cell::Cell::new(0),
            },
            &mut edges,
        );
        (edges[0] <= edges[1]).then_some(edges)
    }

    fn query(&self, node: usize, rows: Range<usize>, query: &Query, edges: &mut [f64; 2]) {
        #[cfg(test)]
        query.visited.set(query.visited.get() + 1);
        let [left, right] = self.extrema[node];
        if left > right {
            return;
        }
        let top = self.block_edge(self.block_start(rows.start), query.block_extent);
        let bottom = self.block_edge(self.block_start(rows.end.min(self.bands.len())), query.block_extent);
        let [start, end] = query.band;
        let distance = (start - bottom).max(top - end).max(0.0);
        let point = start == end;
        if distance > query.margin
            || (bottom == start - query.margin && (!point || !query.reversed))
            || (top == end + query.margin && (!point || query.reversed))
        {
            return;
        }
        let reach = ((query.margin - distance) * (query.margin + distance)).sqrt();
        let [clip_left, clip_right] = query.clip;
        let scale = |x| f64::from(x) * query.inline_scale;
        let [left, right] = [scale(left), scale(right)];
        let lo = (left - reach).max(clip_left);
        let hi = (right + reach).min(clip_right);
        if lo > hi || (lo >= edges[0] && hi <= edges[1]) {
            return;
        }
        let Some([first, last]) = self.coverage[node].clipped(self.dimensions[0] as u32, scale, query.clip, reach)
        else {
            return;
        };
        let lo = (scale(first) - reach).max(clip_left);
        let hi = (scale(last) + reach).min(clip_right);
        if lo >= edges[0] && hi <= edges[1] {
            return;
        }
        if (start <= top && bottom <= end) || rows.len() == 1 {
            edges[0] = edges[0].min(lo);
            edges[1] = edges[1].max(hi);
        } else {
            // Rounded shoulders can visit every row within the margin band because reach varies by row.
            let mid = rows.start + rows.len() / 2;
            let boundary = self.block_edge(self.block_start(mid.min(self.bands.len())), query.block_extent);
            let children = [(node * 2, rows.start..mid), (node * 2 + 1, mid..rows.end)];
            let order = usize::from(start.midpoint(end) >= boundary);
            for index in [order, 1 - order] {
                let (node, rows) = &children[index];
                self.query(*node, rows.clone(), query, edges);
            }
        }
    }
}

struct Query {
    inline_scale: f64,
    block_extent: f64,
    clip: [f64; 2],
    band: [f64; 2],
    margin: f64,
    reversed: bool,
    #[cfg(test)]
    visited: std::cell::Cell<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_range_visits_grow_logarithmically_for_unclipped_bands() {
        for rows in [2048_usize, 16384] {
            let index = AlphaRowIndex::new(rows, 2048, |visit| {
                for row in 0..rows {
                    visit(row, row % 2..1000 + row % 2);
                }
            });
            for band in [[127.25, (rows - 131) as f64 + 0.5], [127.25, 128.5]] {
                let query = Query {
                    inline_scale: 1.0,
                    block_extent: rows as f64,
                    clip: [0.0, 2048.0],
                    band,
                    margin: 0.0,
                    reversed: false,
                    visited: std::cell::Cell::new(0),
                };
                let mut edges = [f64::INFINITY, f64::NEG_INFINITY];
                index.query(1, 0..rows, &query, &mut edges);
                assert_eq!(edges, [0.0, 1001.0]);
                assert!(query.visited.get() <= 4 * rows.ilog2() as usize + 1);
                println!("{rows} rows, band {band:?}: {} nodes visited", query.visited.get());
            }
        }
    }

    #[test]
    fn clipped_transparent_gap_skips_all_rows() {
        for rows in [2048, 16384] {
            let index = AlphaRowIndex::new(rows, 8, |visit| {
                for row in 0..rows {
                    visit(row, row % 2..2);
                    visit(row, 6..8);
                }
            });
            let query = Query {
                inline_scale: 1.0,
                block_extent: rows as f64,
                clip: [3.0, 5.0],
                band: [0.0, rows as f64],
                margin: 0.0,
                reversed: false,
                visited: std::cell::Cell::new(0),
            };
            let mut edges = [f64::INFINITY, f64::NEG_INFINITY];
            index.query(1, 0..rows, &query, &mut edges);
            assert_eq!(edges, [f64::INFINITY, f64::NEG_INFINITY]);
            assert_eq!(query.visited.get(), 1);
        }
    }

    #[test]
    fn stripe_changes_keep_index_smaller_than_the_alpha_plane() {
        const SIZE: usize = 4096;
        let index = AlphaRowIndex::new(SIZE, SIZE as u32, |visit| {
            for row in 0..SIZE {
                for column in (0..SIZE).step_by(2) {
                    if column != (row % (SIZE / 2)) * 2 {
                        visit(row, column..column + 1);
                    }
                }
            }
        });
        assert!(matches!(index.coverage[1], Coverage::Bits(_)));
        let bytes = index.heap_size();
        assert!(bytes < SIZE * SIZE, "{bytes} index bytes");
        println!("{SIZE}² stripe image: {bytes} index bytes");

        let alternating = AlphaRowIndex::new(SIZE, SIZE as u32, |visit| {
            for row in 0..SIZE {
                for column in (row % 2..SIZE).step_by(2) {
                    visit(row, column..column + 1);
                }
            }
        });
        assert!(matches!(alternating.coverage[SIZE], Coverage::Bits(_)));
        for coverage in &alternating.coverage[1..SIZE] {
            assert!(matches!(coverage, Coverage::Runs(runs) if runs.as_ref() == [[0, SIZE as u32]]));
        }
        let bytes = alternating.heap_size();
        assert!(bytes < SIZE * SIZE / 3, "{bytes} index bytes");
        println!("{SIZE}² alternating stripe image: {bytes} index bytes");
    }

    #[test]
    fn packed_coverage_matches_sparse_clipping_across_empty_words() {
        let runs = (0..64)
            .chain(192..257)
            .step_by(2)
            .map(|x| [x, x + 1])
            .collect::<Vec<_>>();
        let sparse = Coverage::Runs(runs.clone().into_boxed_slice());
        let packed = Coverage::from_runs(&runs, 257);
        assert!(matches!(packed, Coverage::Bits(_)));
        for reach in [0.0, 2.0, 20.0] {
            for left in (-3..265).map(|x| f64::from(x) + 0.25) {
                for width in [0.0, 0.5, 2.0, 30.0, 130.0, 260.0] {
                    let clip = [left, left + width];
                    let scale = |x| f64::from(x) * 1.25;
                    let edges = |coverage: &Coverage| {
                        coverage
                            .clipped(257, scale, clip, reach)
                            .map(|[lo, hi]| [(scale(lo) - reach).max(clip[0]), (scale(hi) + reach).min(clip[1])])
                    };
                    assert_eq!(edges(&packed), edges(&sparse), "{clip:?} + {reach}");
                }
            }
        }
    }

    #[test]
    fn compacted_union_preserves_transparent_gaps() {
        const WIDTH: u32 = 259;
        let ranges = [0..70, 129..201, 252..WIDTH];
        let stripes = |parity| {
            ranges
                .iter()
                .flat_map(|range| range.clone())
                .filter(|column| column % 2 == parity)
                .map(|column| [column, column + 1])
                .collect::<Vec<_>>()
        };
        let [even, odd] = [0, 1].map(stripes);
        let left = Coverage::from_runs(&even, WIDTH);
        let right = Coverage::from_runs(&odd, WIDTH);
        assert!(matches!((&left, &right), (Coverage::Bits(_), Coverage::Bits(_))));
        let compacted = left.union(&right, WIDTH);
        assert!(matches!(&compacted, Coverage::Runs(runs) if runs.as_ref() == [[0, 70], [129, 201], [252, WIDTH]]));

        let mut words = vec![CoverageWord::default(); (WIDTH as usize).div_ceil(64)];
        Coverage::add_runs(&mut words, &even);
        Coverage::add_runs(&mut words, &odd);
        let packed = Coverage::summarize(words);
        for clip in [[75.0, 120.0], [205.0, 250.0], [64.25, 132.5], [133.0, 258.75]] {
            for reach in [0.0, 2.0, 10.0] {
                let query = |coverage: &Coverage| {
                    coverage.clipped(WIDTH, f64::from, clip, reach).map(|[lo, hi]| {
                        [
                            (f64::from(lo) - reach).max(clip[0]),
                            (f64::from(hi) + reach).min(clip[1]),
                        ]
                    })
                };
                assert_eq!(query(&compacted), query(&packed), "{clip:?} + {reach}");
            }
        }
        assert_eq!(compacted.clipped(WIDTH, f64::from, [75.0, 120.0], 0.0), None);
    }

    #[test]
    fn touching_a_scaled_band_does_not_overlap_it() {
        let index = AlphaRowIndex::new(14, 1, |visit| visit(6, 0..1));
        let size = [1.0, 58.0 / 64.0];
        let start = 29.0 / 64.0;
        assert!((size[1] / 14.0) * 7.0 > start);
        assert_eq!(
            index.inline_edges(size, [0.0, 1.0], [start, start + 1.0], 0.0, false),
            None
        );
        assert!(
            index
                .inline_edges(size, [0.0, 1.0], [start - 1.0 / 64.0, start], 0.0, false)
                .is_some()
        );
    }

    #[test]
    fn indexed_edges_match_independent_source_rectangles() {
        let rectangles = [
            [1, 4, 0],
            [7, 8, 0],
            [0, 2, 2],
            [5, 6, 2],
            [0, 2, 3],
            [5, 6, 3],
            [3, 5, 7],
        ];
        let index = AlphaRowIndex::new(9, 8, |visit| {
            for [left, right, row] in rectangles {
                visit(row, left..right);
            }
        });
        assert_eq!(
            (0..index.boundary_count())
                .map(|i| index.boundary(i))
                .collect::<Vec<_>>(),
            [0, 1, 2, 4, 7, 8, 9]
        );
        for clip in [[0.0, 8.0], [2.0, 6.0], [4.25, 4.75], [2.0, 2.0]] {
            for margin in [0.0_f64, 0.2, 1.5, 3.0] {
                for step in -10..50 {
                    let start = f64::from(step) / 47.0;
                    let end = start + 0.071;
                    let mut expected = [f64::INFINITY, f64::NEG_INFINITY];
                    for [left, right, row] in rectangles {
                        let (top, bottom) = (row as f64 / 17.0, (row + 1) as f64 / 17.0);
                        let distance = (start - bottom).max(top - end).max(0.0);
                        if bottom <= start - margin || top >= end + margin {
                            continue;
                        }
                        let extension = (margin * margin - distance * distance).sqrt();
                        let left = (left as f64 - extension).max(clip[0]);
                        let right = (right as f64 + extension).min(clip[1]);
                        if left <= right {
                            expected[0] = expected[0].min(left);
                            expected[1] = expected[1].max(right);
                        }
                    }
                    let actual = index.inline_edges([8.0, 9.0 / 17.0], clip, [start, end], margin, false);
                    if expected[0] <= expected[1] {
                        let actual = actual.unwrap();
                        assert!((actual[0] - expected[0]).abs() < 1e-10 && (actual[1] - expected[1]).abs() < 1e-10);
                    } else {
                        assert_eq!(actual, None);
                    }
                }
            }
        }
    }
}
