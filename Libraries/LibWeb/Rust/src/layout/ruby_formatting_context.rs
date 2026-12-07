/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use std::collections::HashMap;
use std::sync::Arc;

use super::formatting_context::{
    self, AlgorithmInput, AlgorithmOutput, ChildLayout, ChildLayoutResult, DerivedBaselines,
    FormattingContextAlgorithm, FormattingContextRun, RunCaller, RunRequest, RunSideInputs,
};
use super::fragment_tree::{Fragment, FragmentLink};
use super::inline_content::{InlineContent, PhysicalPlane};
use super::node_data::{NodeData, NodeFlag, NodeKind};
use super::{
    AvailableSize, AvailableSpace, ContainingBlockConstraints, FfiCssPixelPoint, LayoutInput, Node, NodeFacts,
    ParticipationInParentFormattingContext, line_builder::TextLayoutBounds, style_values::StyleValues, used_values,
};
use crate::css::computed_value_views::ComputedValuesView;
use crate::css::css_enums::{direction, display_internal, keyword, writing_mode};
use crate::css::css_pixels::CssPixels;
use crate::css::style_value::StyleValueData;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct AnnotationBounds {
    block_start: Option<CssPixels>,
    block_end: Option<CssPixels>,
}

impl AnnotationBounds {
    fn include(&mut self, at_block_end: bool, edge: CssPixels) {
        if at_block_end {
            self.block_end = Some(self.block_end.map_or(edge, |previous| previous.max(edge)));
        } else {
            self.block_start = Some(self.block_start.map_or(edge, |previous| previous.min(edge)));
        }
    }

    pub(super) fn include_at(&mut self, child: Self, offset: CssPixels) {
        if let Some(start) = child.block_start {
            self.include(false, start + offset);
        }
        if let Some(end) = child.block_end {
            self.include(true, end + offset);
        }
    }

    pub(super) fn nonempty(self) -> Option<Self> {
        (self.block_start.is_some() || self.block_end.is_some()).then_some(self)
    }
}

pub(super) fn is_ruby_base_wrapper(pass: &super::LayoutPass<'_>, wrapper: Node) -> bool {
    let parent = pass.parent(wrapper);
    if parent.is_invalid() || !NodeFacts::new(pass, wrapper).is_anonymous() {
        return false;
    }
    let facts = NodeFacts::new(pass, parent);
    super::node_facts::node_is_ruby_column(facts.data(), facts.computed_values_view_if_styled())
        && !is_annotation_wrapper(pass, wrapper)
}

pub(super) fn lays_out_ruby_columns(style: ComputedValuesView<'_>) -> bool {
    style.display().is_ruby_inside()
        && matches!(
            style.writing_mode(),
            writing_mode::HORIZONTAL_TB | writing_mode::VERTICAL_RL | writing_mode::VERTICAL_LR
        )
}

fn annotation_box(pass: &super::LayoutPass<'_>, wrapper: Node) -> Node {
    let facts = NodeFacts::new(pass, wrapper);
    if facts.display().internal == display_internal::RUBY_TEXT_CONTAINER {
        wrapper
    } else {
        pass.first_child(wrapper)
    }
}

fn is_annotation_wrapper(pass: &super::LayoutPass<'_>, wrapper: Node) -> bool {
    let child = annotation_box(pass, wrapper);
    !child.is_invalid()
        && matches!(
            NodeFacts::new(pass, child).display().internal,
            display_internal::RUBY_TEXT | display_internal::RUBY_TEXT_CONTAINER
        )
}

fn annotation_is_under(
    pass: &super::LayoutPass<'_>,
    column: Node,
    annotation: Node,
    previous_under: Option<bool>,
) -> bool {
    let facts = NodeFacts::new(pass, annotation);
    let position_style = if facts.display().internal == display_internal::RUBY_TEXT_CONTAINER {
        facts
    } else {
        NodeFacts::new(pass, column)
    };
    match position_style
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
    }
}

fn split_annotation_is_under(pass: &super::LayoutPass<'_>, annotation: Node) -> Option<bool> {
    let arena = pass.arena();
    let principal = arena.bound_row(arena.dom_node_style_node(annotation)?);
    if principal.is_invalid() || principal == annotation {
        return None;
    }
    let mut positions = pass.ruby_annotation_positions().lock().unwrap();
    if let Some(&under) = positions.get(&principal) {
        return Some(under);
    }
    // Every split level has a reading in the first column, even if it is absent from later ones.
    let first_column = pass.parent(principal);
    let mut previous = None;
    for level in pass
        .children(first_column)
        .filter(|&child| is_annotation_wrapper(pass, child))
    {
        let under = annotation_is_under(pass, first_column, annotation_box(pass, level), previous);
        positions.insert(level, under);
        previous = Some(under);
    }
    positions.get(&principal).copied()
}

pub(super) fn is_paired_annotation_level(data: &NodeData, style: Option<ComputedValuesView<'_>>) -> bool {
    data.kind.get() == NodeKind::BlockContainer
        && !super::node_facts::has_flag(data, NodeFlag::ChildrenAreInline)
        && style.is_some_and(|style| {
            let display = style.display();
            display.is_internal_ruby() && display.internal == display_internal::RUBY_TEXT_CONTAINER
        })
}

fn lay_out_child(
    run: &FormattingContextRun<'_>,
    child: Node,
    constraints: ContainingBlockConstraints,
    percentage_block_size_has_definite_basis: bool,
    column_widths: Option<std::sync::Arc<[CssPixels]>>,
    measure_only: bool,
) -> ChildLayout {
    let child_cells = used_values::cells_before_sizing(&run.pass, child, constraints);
    let mut input = LayoutInput::new(
        AvailableSpace {
            inline_size: AvailableSize::MaxContent,
            block_size: AvailableSize::Indefinite,
        },
        constraints,
        ParticipationInParentFormattingContext::AtomicInline,
    );
    input.sizing.ruby_annotation_column_widths = column_widths;
    let facts = NodeFacts::new(&run.pass, child);
    let created_fc_type = formatting_context::formatting_context_type_created_by_box(facts);
    let plan = formatting_context::child_run_plan(
        run,
        child,
        created_fc_type,
        input,
        true,
        percentage_block_size_has_definite_basis,
    );
    let mut request = RunRequest::of_child(run, child, plan, child_cells);
    if measure_only {
        request = RunRequest::new(
            &run.pass,
            child,
            request.key.fc_type,
            request.key.input,
            child_cells,
            request.root_containing_block,
            RunCaller::ResultQuery,
            false,
        );
    }
    let layout = formatting_context::run_formatting_context(run.pass, request, RunSideInputs::default());
    layout.report_percentage_block_size_dependency_of(run, child);
    layout
}

fn lay_out_annotation_level(run: &FormattingContextRun<'_>, input: AlgorithmInput<'_>) -> AlgorithmOutput {
    let root_cells = std::cell::Cell::new(input.root_cells);
    let constraints = run.sizing().constraints_for_child_context(
        run.box_,
        &root_cells,
        input.body_input.containing_block_constraints,
    );
    let definite_basis = run.percentage_block_insets_of_root_children_have_definite_basis(&root_cells);
    let widths = input.body_input.sizing.ruby_annotation_column_widths.as_deref();
    let rtl = StyleValues::for_node(&run.pass, run.pass.parent(run.box_)).direction() == direction::RTL;
    let mut children = Vec::new();
    let (mut ascent, mut descent, mut total) = (CssPixels::default(), CssPixels::default(), CssPixels::default());
    for (index, child) in run.pass.children(run.box_).enumerate() {
        let layout = lay_out_child(run, child, constraints, definite_basis, None, false);
        let cells = layout.cells();
        let child_ascent = layout.baselines().first.unwrap_or(cells.content_block_size);
        let track_width = widths.map_or(cells.content_inline_size, |widths| widths[index]);
        children.push((child, layout, child_ascent, track_width, total));
        total += track_width;
        ascent = ascent.max(child_ascent);
        descent = descent.max(cells.content_block_size - child_ascent);
    }
    let total = widths.map_or(total, total_column_width);
    for (child, layout, child_ascent, track_width, start) in children {
        let start = if rtl { total - start - track_width } else { start };
        let x = start + (track_width - layout.cells().content_inline_size) / 2;
        formatting_context::place_child(
            run,
            child,
            layout.placed_child(),
            FfiCssPixelPoint {
                x,
                y: ascent - child_ascent,
            },
            None,
            layout.into_fragment_arrival(run),
        );
    }
    let mut root_cells = root_cells.into_inner();
    root_cells.set_content_inline_size(total);
    AlgorithmOutput::of_root(
        ChildLayoutResult {
            automatic_content_block_size: ascent + descent,
            baselines: DerivedBaselines::new(Some(ascent), Some(ascent), Some(ascent)).into(),
            ..ChildLayoutResult::default()
        },
        root_cells,
    )
}

pub(super) fn base_wrappers(
    pass: super::LayoutPass<'_>,
    column: super::Node,
) -> impl Iterator<Item = super::Node> + '_ {
    pass.children(column)
        .take_while(move |&wrapper| !is_annotation_wrapper(&pass, wrapper))
}

pub(super) fn has_paired_annotation_level(pass: super::LayoutPass<'_>, column: Node) -> bool {
    pass.children(column).any(|child| {
        let facts = NodeFacts::new(&pass, child);
        is_paired_annotation_level(facts.data(), facts.computed_values_view_if_styled())
    })
}

pub(super) fn column_share(excess: CssPixels, index: usize, count: usize) -> CssPixels {
    let boundary = |i| i64::from(excess.raw_value()) * i as i64 / count as i64;
    CssPixels::from_raw((boundary(index + 1) - boundary(index)) as i32)
}

pub(super) fn total_column_width(widths: &[CssPixels]) -> CssPixels {
    widths.iter().fold(CssPixels::default(), |total, &width| total + width)
}

#[derive(Default)]
pub(super) struct RubyColumnFormattingContext;

fn has_enclosing_ruby_base(run: &FormattingContextRun<'_>) -> bool {
    let pass = &run.pass;
    let mut ancestor = pass.parent(run.box_);
    while !ancestor.is_invalid() {
        let facts = NodeFacts::new(pass, ancestor);
        if is_ruby_base_wrapper(pass, ancestor) {
            return facts
                .computed_values_view_if_styled()
                .is_some_and(|style| style.writing_mode() == pass.frame.writing_mode());
        }
        if !facts.is_fragmented_inline() {
            break;
        }
        ancestor = pass.parent(ancestor);
    }
    false
}

struct RubyEmphasisPlacement {
    reading_start: CssPixels,
    reading_end: CssPixels,
    start: CssPixels,
    end: CssPixels,
}

impl RubyEmphasisPlacement {
    fn place_lines(&mut self, run: &FormattingContextRun<'_>, lines: &mut Arc<InlineContent>, top: CssPixels) -> bool {
        let writing_mode = run.pass.frame.writing_mode();
        if lines.writing_mode != writing_mode {
            return false;
        }
        let vertical_lr = writing_mode == writing_mode::VERTICAL_LR;
        let plane = PhysicalPlane::of(lines, Default::default());
        let mut offsets = Vec::new();
        for (index, fragment) in lines.fragments.iter().enumerate() {
            let Some(glyphs) = &fragment.glyph_run else { continue };
            let Some(style) = run.pass.computed_values_view_if_styled(fragment.style_source) else {
                continue;
            };
            let Some(mark) = super::text_emphasis::Mark::for_style(style, fragment.text_emphasis_auto_under) else {
                continue;
            };
            if fragment.is_block_ellipsis
                || fragment.is_text_overflow_ellipsis
                || !NodeFacts::new(&run.pass, fragment.layout_node).is_text_node()
            {
                continue;
            }
            let mut ancestor = fragment.style_source;
            let mut in_annotation = false;
            while !ancestor.is_invalid() {
                if run
                    .pass
                    .computed_values_view_if_styled(ancestor)
                    .is_some_and(super::text_emphasis::is_ruby_annotation)
                {
                    in_annotation = true;
                    break;
                }
                ancestor = run.pass.parent(ancestor);
            }
            if in_annotation {
                continue;
            }
            let rendered = run.pass.text_content(fragment.layout_node).rendered();
            if !super::text_emphasis::has_markable_grapheme(
                &rendered.text[fragment.start..fragment.start + fragment.length_in_code_units],
            ) {
                continue;
            }
            let at_block_end = mark.under ^ vertical_lr;
            let offset = plane.block_offset_in_line(fragment.line_index, fragment.block_offset, fragment.block_length);
            let baseline = top
                + offset
                + if vertical_lr {
                    fragment.block_length - fragment.baseline
                } else {
                    fragment.baseline
                };
            let reading_extent = if at_block_end {
                self.reading_end - baseline
            } else {
                baseline - self.reading_start
            };
            let base_extent = super::text_emphasis::base_font_extent(
                style,
                &glyphs.font,
                &glyphs.glyphs,
                mark.under,
                glyphs.is_upright,
            );
            let extent = base_extent.max(reading_extent);
            let font = mark.font(style);
            let metrics = super::text_emphasis::Metrics::new(&font);
            let ink = if mark.upright {
                mark.upright_ink(&font, &mark.shape(&font)).map(|ink| ink.cross)
            } else {
                None
            };
            let reach = extent + mark.cross_size(&metrics, ink);
            if at_block_end {
                self.end = self.end.max(baseline + reach);
            } else {
                self.start = self.start.min(baseline - reach);
            }
            offsets.push((index, extent));
        }
        if offsets.is_empty() {
            return false;
        }
        let lines = Arc::make_mut(lines);
        for (index, extent) in offsets {
            lines.fragments[index].set_ruby_emphasis_base_extent(extent);
        }
        true
    }

    fn place_nested_children(
        &mut self,
        run: &FormattingContextRun<'_>,
        parent: &Fragment,
        top: CssPixels,
    ) -> Option<Vec<FragmentLink>> {
        let inline_block_shifts: HashMap<_, _> = parent
            .line_data
            .iter()
            .flat_map(|lines| &lines.fragments)
            .filter(|fragment| fragment.is_atomic_inline && fragment.relpos_delta.y != CssPixels::default())
            .map(|fragment| (fragment.layout_node, fragment.relpos_delta.y))
            .collect();
        let mut updated = None::<Vec<FragmentLink>>;
        for (index, link) in parent.children.iter().enumerate() {
            let child = &link.fragment;
            if link.placement.containing_block != parent.node {
                continue;
            }
            let facts = NodeFacts::new(&run.pass, child.node);
            let style = facts.computed_values_view_if_styled();
            if !style.is_some_and(|style| style.writing_mode() == run.pass.frame.writing_mode())
                || (!super::node_facts::node_is_ruby_column(facts.data(), style)
                    && !is_ruby_base_wrapper(&run.pass, child.node))
            {
                continue;
            }
            // Reading bounds use the in-flow positions; relative positioning moves the marks at paint time.
            let own_block_shift = if facts.is_relatively_positioned() {
                let insets = link.placement.insets();
                match run.pass.frame.writing_mode() {
                    writing_mode::VERTICAL_RL => insets.right,
                    writing_mode::VERTICAL_LR => insets.left,
                    _ => insets.top,
                }
            } else {
                CssPixels::default()
            };
            let child_top = top + link.offset_in_frame(run.pass.frame, parent.sides.content_size).y
                - own_block_shift
                - inline_block_shifts.get(&child.node).copied().unwrap_or_default();
            let mut lines = child.line_data.clone();
            let changed_lines = lines
                .as_mut()
                .is_some_and(|lines| self.place_lines(run, lines, child_top));
            let children = self.place_nested_children(run, child, child_top);
            if changed_lines || children.is_some() {
                let updated = updated.get_or_insert_with(|| parent.children.clone());
                updated[index].fragment = Arc::new(child.with_ruby_emphasis(lines, children));
            }
        }
        updated
    }
}

impl<'pass> FormattingContextAlgorithm<'pass> for RubyColumnFormattingContext {
    fn lay_out(&mut self, run: &FormattingContextRun<'pass>, input: AlgorithmInput<'_>) -> AlgorithmOutput {
        let root = NodeFacts::new(&run.pass, run.box_);
        if is_paired_annotation_level(root.data(), root.computed_values_view_if_styled()) {
            return lay_out_annotation_level(run, input);
        }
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
        let definite_basis = run.percentage_block_insets_of_root_children_have_definite_basis(&root_cells);
        let lay_out_box = |child| lay_out_child(run, child, constraints, definite_basis, None, false);

        let mut bases = vec![(base, lay_out_box(base))];
        while let Some(wrapper) = children.next_if(|wrapper| !is_annotation_wrapper(&run.pass, *wrapper)) {
            bases.push((wrapper, lay_out_box(wrapper)));
        }
        let (mut base_ascent, mut base_descent) = (CssPixels::default(), CssPixels::default());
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
        }
        let base_height = base_ascent + base_descent;
        let base_style = NodeFacts::new(&run.pass, base).computed_values_view_if_styled();
        let half_leading = base_style.map_or(CssPixels::default(), |style| {
            (style.line_height() - CssPixels::nearest_value_for_f32(style.font_ascent() + style.font_descent()))
                .max(CssPixels::default())
                / 2
        });
        let mut column_widths = bases
            .iter()
            .map(|(_, layout)| layout.cells().content_inline_size)
            .collect::<Vec<_>>();
        let layers = children
            .map(|wrapper| {
                let facts = NodeFacts::new(&run.pass, wrapper);
                let paired = is_paired_annotation_level(facts.data(), facts.computed_values_view_if_styled());
                let layout = if paired {
                    for (index, unit) in run.pass.children(wrapper).enumerate() {
                        let width = lay_out_child(run, unit, constraints, definite_basis, None, true)
                            .cells()
                            .content_inline_size;
                        if let Some(track) = column_widths.get_mut(index) {
                            *track = (*track).max(width);
                        } else {
                            column_widths.push(width);
                        }
                    }
                    None
                } else {
                    Some(lay_out_box(wrapper))
                };
                (wrapper, layout)
            })
            .collect::<Vec<_>>();
        let has_paired_readings = layers.iter().any(|(_, layout)| layout.is_none());
        let column_width = total_column_width(&column_widths);
        let inline_size = layers
            .iter()
            .filter_map(|(_, layout)| layout.as_ref())
            .fold(column_width, |width, layout| {
                width.max(layout.cells().content_inline_size)
            });
        let justified_inline_size = input.body_input.sizing.ruby_justification_inline_size.get();
        let track_excess = justified_inline_size.unwrap_or(inline_size) - column_width;
        let track_count = column_widths.len();
        for (index, width) in column_widths.iter_mut().enumerate() {
            *width += column_share(track_excess, index, track_count);
        }
        let column_widths: std::sync::Arc<[CssPixels]> = column_widths.into();
        let mut bounds = AnnotationBounds::default();
        for (child, layout) in &bases {
            if let Some(nested) = layout.result().and_then(|result| result.ruby_annotation_bounds) {
                bounds.include_at(nested, base_ascent - base_metrics(*child, layout).0);
            }
        }
        let start_edge = half_leading;
        let end_edge = base_height - half_leading;
        let mut start = bounds.block_start.map_or(start_edge, |start| start.min(start_edge));
        let mut end = bounds.block_end.map_or(end_edge, |end| end.max(end_edge));
        let mut previous_under = None;
        let mut annotations = Vec::new();
        for (wrapper, layout) in layers {
            let annotation = annotation_box(&run.pass, wrapper);
            let under = (layout.is_none())
                .then(|| split_annotation_is_under(&run.pass, annotation))
                .flatten()
                .unwrap_or_else(|| annotation_is_under(&run.pass, run.box_, annotation, previous_under));
            previous_under = Some(under);
            let layout = layout.unwrap_or_else(|| {
                lay_out_child(
                    run,
                    wrapper,
                    constraints,
                    definite_basis,
                    Some(column_widths.clone()),
                    false,
                )
            });
            let cells = layout.cells();
            // In vertical-lr the frame's block axis points right, which is line-over.
            let at_block_end = under ^ (run.pass.frame.writing_mode() == writing_mode::VERTICAL_LR);
            let top = if at_block_end {
                let top = end;
                end += cells.content_block_size;
                top
            } else {
                start -= cells.content_block_size;
                start
            };
            if cells.content_block_size > CssPixels::default() {
                bounds.include(at_block_end, if at_block_end { end } else { start });
            }
            annotations.push((wrapper, layout, top));
        }

        // Only the enclosing column knows the outermost reading on each side.
        let mut emphasis = RubyEmphasisPlacement {
            reading_start: start,
            reading_end: end,
            start,
            end,
        };
        let place_emphasis = !has_enclosing_ruby_base(run);
        let mut root_cells = root_cells.into_inner();
        if !root_cells.has_definite_inline_size {
            root_cells.set_content_inline_size(inline_size);
        }
        let inline_size = justified_inline_size.unwrap_or(inline_size);
        let rtl = StyleValues::for_node(&run.pass, run.box_).direction() == direction::RTL;
        let mut start = CssPixels::default();
        let mut base_placements = Vec::new();
        for (index, (child, layout)) in bases.into_iter().enumerate() {
            let cells = layout.cells();
            let track_width = column_widths[index];
            let (ascent, _) = base_metrics(child, &layout);
            let indent = if justified_inline_size.is_some() && !has_paired_readings {
                CssPixels::default()
            } else {
                (track_width - cells.content_inline_size) / 2
            };
            let left = if rtl { inline_size - start - track_width } else { start };
            let top = base_ascent - ascent;
            let mut placed = layout.placed_child();
            let mut arrival = layout.into_fragment_arrival(run);
            if place_emphasis {
                if let Some(lines) = &mut placed.geometry.line_data {
                    emphasis.place_lines(run, lines, top);
                }
                if let Some(root) = &mut arrival
                    && let Some(children) = emphasis.place_nested_children(run, &root.fragment, top)
                {
                    root.fragment = Arc::new(
                        root.fragment
                            .with_ruby_emphasis(root.fragment.line_data.clone(), Some(children)),
                    );
                }
            }
            base_placements.push((child, placed, arrival, left + indent, top));
            start += track_width;
        }

        let above = start_edge - emphasis.start;
        let below = emphasis.end - end_edge;
        let (extra_above, extra_below) = if run.pass.frame.writing_mode() == writing_mode::HORIZONTAL_TB {
            let extra = (above + below - half_leading * 2).max(CssPixels::default());
            let extra_below = (below - half_leading).clamp(CssPixels::default(), extra);
            (extra - extra_below, extra_below)
        } else {
            // Facing readings on adjacent lines each get their own half of the leading.
            (
                (above - half_leading).max(CssPixels::default()),
                (below - half_leading).max(CssPixels::default()),
            )
        };
        for (child, placed, arrival, x, top) in
            base_placements
                .into_iter()
                .chain(annotations.into_iter().map(|(child, layout, top)| {
                    let x = (inline_size - layout.cells().content_inline_size) / 2;
                    let placed = layout.placed_child();
                    (child, placed, layout.into_fragment_arrival(run), x, top)
                }))
        {
            let offset = FfiCssPixelPoint {
                x,
                y: extra_above + top,
            };
            formatting_context::place_child(run, child, placed, offset, None, arrival);
        }
        let baseline = base_ascent + extra_above;
        let mut placed_bounds = AnnotationBounds::default();
        placed_bounds.include_at(bounds, extra_above);
        AlgorithmOutput::of_root(
            ChildLayoutResult {
                automatic_content_block_size: extra_above + base_height + extra_below,
                baselines: DerivedBaselines::new(Some(baseline), Some(baseline), Some(baseline)).into(),
                ruby_annotation_bounds: placed_bounds.nonempty(),
                ..ChildLayoutResult::default()
            },
            root_cells,
        )
    }
}
