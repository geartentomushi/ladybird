/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

/// A face of the family being matched, as the font matching algorithm weighs it: its weight range,
/// its slope, and its width range in percentages.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct FfiFontMatchingCandidate {
    pub weight_min: i32,
    pub weight_max: i32,
    pub slope: i32,
    pub width_min: f64,
    pub width_max: f64,
}

/// Writes the order in which to try a family's faces for the desired weight, width and slope to
/// `order`, by index, and returns how many it wrote: a partial implementation of
/// https://drafts.csswg.org/css-fonts-4/#font-matching-algorithm. The first face that renders is the
/// match.
fn font_matching_order(
    candidates: &[FfiFontMatchingCandidate],
    weight: i32,
    width: f64,
    slope: i32,
    order: &mut [usize],
) -> usize {
    // 1. font-width is tried first. When there is no exact match, search one side of the
    // requested width before the other, comparing the nearest endpoints on each side.
    let width_preference = |candidate: &FfiFontMatchingCandidate| {
        if width < candidate.width_min {
            (if width > 100.0 { 1 } else { 2 }, candidate.width_min)
        } else if width > candidate.width_max {
            (if width <= 100.0 { 1 } else { 2 }, -candidate.width_max)
        } else {
            (0, 0.0)
        }
    };
    let Some(best_width) = candidates
        .iter()
        .map(width_preference)
        .reduce(|a, b| if a < b { a } else { b })
    else {
        return 0;
    };
    let mut matching: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter_map(|(index, candidate)| (width_preference(candidate) == best_width).then_some(index))
        .collect();
    let mut narrow_to = |matches: &dyn Fn(&FfiFontMatchingCandidate) -> bool| {
        if matching.iter().any(|&index| matches(&candidates[index])) {
            matching.retain(|&index| matches(&candidates[index]));
        }
    };

    // 2. font-style is tried next.
    // We don't have complete support of italic and oblique fonts, so matching on font-style can be simplified to:
    // If a matching slope is found, all faces which don't have that matching slope are excluded from the matching set.
    narrow_to(&|candidate| candidate.slope == slope);
    matching.sort_by_key(|&index| candidates[index].weight_min);

    // The faces from the lightest one that matches on, and up to the heaviest one that does.
    let first = |matches: fn(&FfiFontMatchingCandidate, i32) -> bool| {
        matching
            .iter()
            .position(|&index| matches(&candidates[index], weight))
            .unwrap_or(matching.len())
    };
    let last = |matches: fn(&FfiFontMatchingCandidate, i32) -> bool| {
        matching
            .iter()
            .rposition(|&index| matches(&candidates[index], weight))
            .map_or(0, |last| last + 1)
    };
    let mut length = 0;
    let mut try_faces = |faces: &mut dyn Iterator<Item = &usize>| {
        for &index in faces {
            // A face that did not render the first time it was tried does not render later either.
            if !order[..length].contains(&index) {
                order[length] = index;
                length += 1;
            }
        }
    };

    // 3. font-weight is matched next.
    // If the matching set after performing the steps above includes faces with weight values containing the
    // font-weight desired value, faces with weight values which do not include the desired font-weight value are
    // removed from the matching set.
    // FIXME: This tries every face from the first one that contains the desired value instead.
    try_faces(&mut matching[first(|face, weight| (face.weight_min..=face.weight_max).contains(&weight))..].iter());

    // If there is no face which contains the desired value, a weight value is chosen using the rules below:
    if (400..=500).contains(&weight) {
        // - If the desired weight is inclusively between 400 and 500, weights greater than or equal to the target
        //   weight are checked in ascending order until 500 is hit and checked, followed by weights less than the
        //   target weight in descending order, followed by weights greater than 500, until a match is found.
        let heavier = first(|face, weight| face.weight_min >= weight);
        let above_500 = heavier.max(first(|face, _| face.weight_min > 500));
        try_faces(&mut matching[heavier..above_500].iter());
        try_faces(&mut matching[..last(|face, weight| face.weight_max < weight)].iter().rev());
        try_faces(&mut matching[above_500..].iter());
    } else if weight < 400 {
        // - If the desired weight is less than 400, weights less than or equal to the desired weight are checked in
        //   descending order followed by weights above the desired weight in ascending order until a match is found.
        try_faces(&mut matching[..last(|face, weight| face.weight_max <= weight)].iter().rev());
        try_faces(&mut matching[first(|face, weight| face.weight_min > weight)..].iter());
    } else {
        // - If the desired weight is greater than 500, weights greater than or equal to the desired weight are
        //   checked in ascending order followed by weights below the desired weight in descending order until a
        //   match is found.
        try_faces(&mut matching[first(|face, weight| face.weight_min >= weight)..].iter());
        try_faces(&mut matching[..last(|face, weight| face.weight_max < weight)].iter().rev());
    }
    length
}

/// Writes the order to try `candidates` in to `order`, which holds as many entries, and answers how many it wrote.
#[unsafe(no_mangle)]
pub extern "C" fn rust_font_matching_order(
    candidates: ak::Span<'_, FfiFontMatchingCandidate>,
    weight: i32,
    width: f64,
    slope: i32,
    order: ak::SpanMut<'_, usize>,
) -> usize {
    let order = order.into_slice();
    assert_eq!(candidates.as_slice().len(), order.len());
    font_matching_order(candidates.as_slice(), weight, width, slope, order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_matched_before_weight_using_range_endpoints() {
        let faces = [
            (60.0, 80.0, 700),
            (85.0, 95.5, 400),
            (96.0, 104.0, 700),
            (120.0, 130.0, 700),
        ]
        .map(|(width_min, width_max, weight)| FfiFontMatchingCandidate {
            weight_min: weight,
            weight_max: weight,
            slope: 0,
            width_min,
            width_max,
        });
        let matched_face = |width| {
            let mut order = [0; 4];
            assert_eq!(font_matching_order(&faces, 400, width, 0, &mut order), 1);
            order[0]
        };
        assert_eq!(matched_face(80.0), 0);
        assert_eq!(matched_face(95.75), 1);
        assert_eq!(matched_face(100.0), 2);
        assert_eq!(matched_face(105.0), 3);

        assert_eq!(matched_face(82.0), 0);
        assert_eq!(matched_face(110.0), 3);
    }

    #[test]
    fn style_then_weight_break_ties_between_overlapping_width_ranges() {
        let faces = [
            (80.0, 110.0, 0, 400),
            (90.0, 120.0, 1, 700),
            (95.0, 125.0, 1, 500),
        ]
        .map(|(width_min, width_max, slope, weight)| FfiFontMatchingCandidate {
            weight_min: weight,
            weight_max: weight,
            slope,
            width_min,
            width_max,
        });
        let mut order = [0; 3];
        font_matching_order(&faces, 400, 100.0, 1, &mut order);
        assert_eq!(order[0], 2);
        font_matching_order(&faces, 700, 100.0, 1, &mut order);
        assert_eq!(order[0], 1);
    }

    #[test]
    fn weights_are_tried_in_the_order_the_spec_gives() {
        let faces = [100, 300, 500, 700, 900].map(|weight| FfiFontMatchingCandidate {
            weight_min: weight,
            weight_max: weight,
            slope: 0,
            width_min: 100.0,
            width_max: 100.0,
        });
        let order = |weight| {
            let mut order = [0; 5];
            assert_eq!(font_matching_order(&faces, weight, 100.0, 0, &mut order), 5);
            order
        };
        assert_eq!(order(400), [2, 1, 0, 3, 4]);
        assert_eq!(order(350), [1, 0, 2, 3, 4]);
        assert_eq!(order(600), [3, 4, 2, 1, 0]);
        assert_eq!(order(700), [3, 4, 2, 1, 0]);
    }
}
