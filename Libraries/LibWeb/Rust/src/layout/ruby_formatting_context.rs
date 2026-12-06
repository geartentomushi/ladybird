/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::formatting_context::{
    self, AlgorithmInput, AlgorithmOutput, ChildLayoutResult, DerivedBaselines, FormattingContextAlgorithm,
    FormattingContextRun,
};
use super::{
    AvailableSize, AvailableSpace, FfiCssPixelPoint, LayoutInput, NodeFacts, ParticipationInParentFormattingContext,
    line_builder::TextLayoutBounds, style_values::StyleValues, used_values,
};
use crate::css::css_enums::{display_internal, keyword};
use crate::css::css_pixels::CssPixels;
use crate::css::style_value::StyleValueData;

fn is_annotation_wrapper(pass: &super::LayoutPass<'_>, wrapper: super::Node) -> bool {
    let child = pass.first_child(wrapper);
    !child.is_invalid()
        && matches!(
            NodeFacts::new(pass, child).display().internal,
            display_internal::RUBY_TEXT | display_internal::RUBY_TEXT_CONTAINER
        )
}

pub(super) fn base_wrappers(
    pass: super::LayoutPass<'_>,
    column: super::Node,
) -> impl Iterator<Item = super::Node> + '_ {
    pass.children(column)
        .take_while(move |&wrapper| !is_annotation_wrapper(&pass, wrapper))
}

pub(super) fn column_share(excess: CssPixels, index: usize, count: usize) -> CssPixels {
    let boundary = |i| i64::from(excess.raw_value()) * i as i64 / count as i64;
    CssPixels::from_raw((boundary(index + 1) - boundary(index)) as i32)
}

#[derive(Default)]
pub(super) struct RubyColumnFormattingContext;

impl<'pass> FormattingContextAlgorithm<'pass> for RubyColumnFormattingContext {
    fn lay_out(&mut self, run: &FormattingContextRun<'pass>, input: AlgorithmInput<'_>) -> AlgorithmOutput {
        let root_cells = std::cell::Cell::new(input.root_cells);
        let constraints = run.sizing().constraints_for_child_context(
            run.box_,
            &root_cells,
            input.body_input.containing_block_constraints,
        );
        let mut children = run.pass.children(run.box_).peekable();
        let Some(base) = children.next() else {
            return AlgorithmOutput::of_root(ChildLayoutResult::default(), root_cells.get());
        };
        let lay_out_child = |child| {
            let child_cells = used_values::cells_before_sizing(&run.pass, child, constraints);
            let child_input = LayoutInput::new(
                AvailableSpace {
                    inline_size: AvailableSize::MaxContent,
                    block_size: AvailableSize::Indefinite,
                },
                constraints,
                ParticipationInParentFormattingContext::AtomicInline,
            );
            let laid_out = formatting_context::layout_inside_child_with_input_cells(
                run,
                None,
                None,
                child,
                child_input,
                child_cells,
                None,
                true,
                run.percentage_block_insets_of_root_children_have_definite_basis(&root_cells),
            );
            laid_out.report_percentage_block_size_dependency_of(run, child);
            laid_out
        };

        let mut bases = vec![(base, lay_out_child(base))];
        while let Some(wrapper) = children.next_if(|wrapper| !is_annotation_wrapper(&run.pass, *wrapper)) {
            bases.push((wrapper, lay_out_child(wrapper)));
        }
        let (mut base_ascent, mut base_descent, mut base_width) =
            (CssPixels::default(), CssPixels::default(), CssPixels::default());
        let base_metrics = |child, layout: &formatting_context::ChildLayout| {
            let cells = layout.cells();
            if run.pass.first_child(child).is_invalid() {
                let bounds = TextLayoutBounds::new(StyleValues::for_node(&run.pass, child), None);
                return (bounds.ascent, bounds.descent);
            }
            let ascent = layout.baselines().first.unwrap_or(cells.content_block_size);
            (ascent, cells.content_block_size - ascent)
        };
        for (child, layout) in &bases {
            let (ascent, descent) = base_metrics(*child, layout);
            base_ascent = base_ascent.max(ascent);
            base_descent = base_descent.max(descent);
            base_width += layout.cells().content_inline_size;
        }
        let base_height = base_ascent + base_descent;
        let base_style = NodeFacts::new(&run.pass, base).computed_values_view_if_styled();
        let half_leading = base_style.map_or(CssPixels::default(), |style| {
            (style.line_height() - CssPixels::nearest_value_for_f32(style.font_ascent() + style.font_descent()))
                .max(CssPixels::default())
                / 2
        });
        let mut inline_size = base_width;
        let mut above = CssPixels::default();
        let mut below = CssPixels::default();
        let mut previous_under = None;
        let mut annotations = Vec::new();
        for wrapper in children {
            let annotation = NodeFacts::new(&run.pass, run.pass.first_child(wrapper));
            let position_style = if annotation.display().internal == display_internal::RUBY_TEXT_CONTAINER {
                annotation
            } else {
                NodeFacts::new(&run.pass, run.box_)
            };
            let under = match position_style
                .computed_values_view_if_styled()
                .and_then(|style| style.ruby_position())
            {
                Some(StyleValueData::Keyword {
                    keyword: keyword::UNDER,
                }) => true,
                Some(StyleValueData::Keyword {
                    keyword: keyword::ALTERNATE,
                }) => previous_under == Some(false),
                Some(StyleValueData::ValueList { values, .. }) => previous_under.map_or_else(
                    || {
                        matches!(
                            values.as_slice().last().map(|value| value.data()),
                            Some(StyleValueData::Keyword {
                                keyword: keyword::UNDER
                            })
                        )
                    },
                    |under| !under,
                ),
                _ => false,
            };
            previous_under = Some(under);
            let layout = lay_out_child(wrapper);
            let cells = layout.cells();
            inline_size = inline_size.max(cells.content_inline_size);
            let top = if under {
                let top = base_height - half_leading + below;
                below += cells.content_block_size;
                top
            } else {
                above += cells.content_block_size;
                half_leading - above
            };
            annotations.push((wrapper, layout, top));
        }

        let mut root_cells = root_cells.into_inner();
        let justified_inline_size = input.body_input.sizing.ruby_justification_inline_size.get();
        if !root_cells.has_definite_inline_size {
            root_cells.set_content_inline_size(inline_size);
        }
        let extra = (above + below - half_leading * 2).max(CssPixels::default());
        let extra_below = (below - half_leading).clamp(CssPixels::default(), extra);
        let extra_above = extra - extra_below;
        let base_count = bases.len();
        let inline_size = justified_inline_size.unwrap_or(inline_size);
        let base_excess = inline_size - base_width;
        let mut start = CssPixels::default();
        let mut base_placements = Vec::new();
        for (index, (child, layout)) in bases.into_iter().enumerate() {
            let cells = layout.cells();
            let share = column_share(base_excess, index, base_count);
            let (ascent, _) = base_metrics(child, &layout);
            let indent = if justified_inline_size.is_some() {
                CssPixels::default()
            } else {
                share / 2
            };
            base_placements.push((child, layout, start + indent, base_ascent - ascent));
            start += cells.content_inline_size + share;
        }
        for (child, layout, x, top) in
            base_placements
                .into_iter()
                .chain(annotations.into_iter().map(|(child, layout, top)| {
                    let x = (inline_size - layout.cells().content_inline_size) / 2;
                    (child, layout, x, top)
                }))
        {
            let offset = FfiCssPixelPoint {
                x,
                y: extra_above + top,
            };
            formatting_context::place_child(
                run,
                child,
                layout.placed_child(),
                offset,
                None,
                layout.into_fragment_arrival(run),
            );
        }
        let baseline = base_ascent + extra_above;
        AlgorithmOutput::of_root(
            ChildLayoutResult {
                automatic_content_block_size: extra_above + base_height + extra_below,
                baselines: DerivedBaselines::new(Some(baseline), Some(baseline), Some(baseline)).into(),
                ..ChildLayoutResult::default()
            },
            root_cells,
        )
    }
}
