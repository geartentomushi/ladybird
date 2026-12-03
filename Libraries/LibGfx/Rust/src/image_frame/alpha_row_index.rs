/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
struct RowBand {
    end: usize,
    run_end: usize,
}

#[derive(Debug, PartialEq)]
pub struct AlphaRowIndex {
    dimensions: [usize; 2],
    bands: Vec<RowBand>,
    runs: Vec<[u32; 2]>,
    extrema: Vec<[u32; 2]>,
}

const EMPTY: [u32; 2] = [u32::MAX, 0];

impl AlphaRowIndex {
    pub(crate) fn new(rows: usize, columns: u32, scan: impl FnOnce(&mut dyn FnMut(usize, Range<usize>))) -> Self {
        let mut bands = Vec::<RowBand>::new();
        let mut runs = Vec::new();
        let mut pending = Vec::new();
        let mut append = |end, row: &[[u32; 2]]| {
            let Some(previous) = bands.last() else {
                runs.extend_from_slice(row);
                bands.push(RowBand {
                    end,
                    run_end: runs.len(),
                });
                return;
            };
            let previous_start = bands.get(bands.len().wrapping_sub(2)).map_or(0, |band| band.run_end);
            if row == &runs[previous_start..previous.run_end] {
                bands.last_mut().unwrap().end = end;
            } else {
                runs.extend_from_slice(row);
                bands.push(RowBand {
                    end,
                    run_end: runs.len(),
                });
            }
        };
        let mut y = 0;
        scan(&mut |row, run| {
            if row != y {
                append(y + 1, &pending);
                pending.clear();
                if row > y + 1 {
                    append(row, &[]);
                }
                y = row;
            }
            pending.push([run.start as u32, run.end as u32]);
        });
        if rows > 0 {
            append(y + 1, &pending);
            if y + 1 < rows {
                append(rows, &[]);
            }
        }
        let leaves = bands.len().next_power_of_two();
        let mut extrema = vec![EMPTY; 2 * leaves];
        let mut start = 0;
        for (band, range) in bands.iter().zip(&mut extrema[leaves..]) {
            if start != band.run_end {
                *range = [runs[start][0], runs[band.run_end - 1][1]];
            }
            start = band.run_end;
        }
        for node in (1..leaves).rev() {
            let [a, b] = extrema[node * 2];
            let [c, d] = extrema[node * 2 + 1];
            extrema[node] = [a.min(c), b.max(d)];
        }
        Self {
            dimensions: [columns as usize, rows],
            bands,
            runs,
            extrema,
        }
    }

    pub fn heap_size(&self) -> usize {
        self.bands.capacity() * size_of::<RowBand>()
            + self.runs.capacity() * size_of::<[u32; 2]>()
            + self.extrema.capacity() * size_of::<[u32; 2]>()
    }

    pub fn dimensions(&self) -> [usize; 2] {
        self.dimensions
    }

    pub fn bounds(&self) -> Option<([u32; 2], [usize; 2])> {
        let extrema = self.extrema[1];
        if extrema == EMPTY {
            return None;
        }
        let first = self.bands.partition_point(|band| band.run_end == 0);
        let last = self.bands.partition_point(|band| band.run_end < self.runs.len());
        Some((extrema, [self.block_start(first), self.bands[last].end]))
    }

    pub fn boundary_count(&self) -> usize {
        self.bands.len() + 1
    }

    pub fn boundary(&self, index: usize) -> usize {
        self.block_start(index)
    }

    fn block_start(&self, band: usize) -> usize {
        band.checked_sub(1).map_or(0, |previous| self.bands[previous].end)
    }

    pub fn inline_edges(
        &self,
        scale: [f64; 2],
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
                scale,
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
        let top = self.block_start(rows.start) as f64 * query.scale[1];
        let bottom = self.block_start(rows.end.min(self.bands.len())) as f64 * query.scale[1];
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
        let scale = |x| f64::from(x) * query.scale[0];
        let [left, right] = [scale(left), scale(right)];
        let lo = (left - reach).max(clip_left);
        let hi = (right + reach).min(clip_right);
        if lo > hi || (lo >= edges[0] && hi <= edges[1]) {
            return;
        }
        if start <= top
            && bottom <= end
            && ((clip_left <= left && right <= clip_right) || right <= clip_left || left >= clip_right)
        {
            edges[0] = edges[0].min(lo);
            edges[1] = edges[1].max(hi);
        } else if rows.len() == 1 {
            let first = rows.start.checked_sub(1).map_or(0, |row| self.bands[row].run_end);
            let runs = &self.runs[first..self.bands[rows.start].run_end];
            let first = runs.partition_point(|run| scale(run[1]) + reach < clip_left);
            let last = runs.partition_point(|run| scale(run[0]) - reach <= clip_right);
            if first < last {
                edges[0] = edges[0].min((scale(runs[first][0]) - reach).max(clip_left));
                edges[1] = edges[1].max((scale(runs[last - 1][1]) + reach).min(clip_right));
            }
        } else {
            let mid = rows.start + rows.len() / 2;
            let boundary = self.block_start(mid.min(self.bands.len())) as f64 * query.scale[1];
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
    scale: [f64; 2],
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
                    scale: [1.0; 2],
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
                    let actual = index.inline_edges([1.0, 1.0 / 17.0], clip, [start, end], margin, false);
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
