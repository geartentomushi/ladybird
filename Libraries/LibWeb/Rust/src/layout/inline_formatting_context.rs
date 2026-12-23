/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::*;

const ELLIPSIS_CODE_POINT: u32 = 0x2026;

fn truncate_line_at_glyph_boundary(
    line: &mut line_box::LineBoxData,
    available_inline_size: CssPixels,
    line_direction: u8,
) -> Option<(usize, CssPixels)> {
    let index = line.fragments.iter().position(|fragment| {
        !fragment.is_fully_truncated && fragment.inline_offset + fragment.inline_length > available_inline_size
    })?;
    let fragment = &mut line.fragments[index];
    let available = available_inline_size - fragment.inline_offset;
    let Some(glyphs) = fragment.glyphs.as_mut().filter(|_| available > CssPixels::default()) else {
        return (index > 0).then_some((index, fragment.inline_offset));
    };
    let placed: Vec<_> = glyphs.glyphs.placed().collect();
    let glyph_end = |placed: &libgfx_rust::text_layout::PlacedGlyph| {
        CssPixels::nearest_value_for_f32(placed.x + placed.glyph.advance)
    };
    let keep_from_end = fragment.current_insert_direction == direction::RTL && line_direction == direction::RTL;
    let (mut start, mut end) = if keep_from_end {
        (
            placed.partition_point(|placed| {
                fragment.record.inline_length - CssPixels::nearest_value_for_f32(placed.x) > available
            }),
            placed.len(),
        )
    } else {
        (0, placed.partition_point(|placed| glyph_end(placed) <= available))
    };
    while end > start && end < placed.len() && placed[end].glyph.length_in_code_units() == 0 {
        end -= 1;
    }
    while start < end && placed[start].glyph.length_in_code_units() == 0 {
        start += 1;
    }
    if start == end {
        return (index > 0).then_some((index, fragment.inline_offset));
    }
    let origin = CssPixels::nearest_value_for_f32(placed[start].x);
    let inline_size = glyph_end(&placed[end - 1]) - origin;
    glyphs.glyphs.keep_range(start..end);
    let origin_x = origin.to_double() as f32;
    glyphs.glyphs.update_positions(|_, x, _| *x -= origin_x);
    let length = glyphs.glyphs.iter().map(|glyph| glyph.length_in_code_units()).sum();
    glyphs.width = inline_size.to_double() as f32;
    if fragment.current_insert_direction == direction::RTL && !keep_from_end {
        fragment.start += fragment.length_in_code_units - length;
    }
    fragment.length_in_code_units = length;
    fragment.inline_length = inline_size;
    fragment.trailing_whitespace = Default::default();
    Some((index + 1, fragment.inline_offset + inline_size))
}

struct TextOverflowMarker {
    runs: Vec<TextOverflowRun>,
    width: f32,
}

struct TextOverflowRun {
    glyphs: libgfx_rust::text_layout::GlyphBuffer,
    font: libgfx_rust::font::FontHandle,
    language: libgfx_rust::text_layout::ShapingLanguage,
    width: f32,
    length_in_code_units: usize,
    is_upright: bool,
}

impl TextOverflowMarker {
    fn of_block(context: &InlineFormattingContext<'_>, line: &line_box::LineBoxData) -> Self {
        // https://drafts.csswg.org/css-overflow-4/#ellipsing-details
        // "The ellipsis is styled and baseline-aligned according to the block."
        let style = context.style(context.containing_block);
        let language = super::text_chunker::shaping_language(&context.pass, context.containing_block, &style);
        if let crate::css::style_value::StyleValueData::String { string, .. } =
            context.style(context.text_overflow_source()).text_overflow()
        {
            return Self::shape_string(style, language, line.direction, string.units().to_vec());
        }
        let font_list = style.frozen_font_list();
        let first_available_font = style
            .font()
            .first_available_font()
            .expect("layout read a font group that never received a frozen font list");
        let presentation = libgfx_rust::font::emoji_presentation_for_code_point(ELLIPSIS_CODE_POINT, None, None);
        // NB: Where the block's first available font has no glyph for U+2026 HORIZONTAL ELLIPSIS, three periods stand
        //     for it, rather than an ellipsis from whatever font the cascade falls back to.
        const ELLIPSIS: [u16; 1] = [ELLIPSIS_CODE_POINT as u16];
        const THREE_PERIODS: [u16; 3] = [b'.' as u16; 3];
        // NB: The cascade can hand back the first font for a code point that no font in it has, so the first font
        //     also has to have the glyph.
        let text: &[u16] = if first_available_font.contains_glyph(ELLIPSIS_CODE_POINT)
            && font_list.font_for_code_point(ELLIPSIS_CODE_POINT, presentation) == *first_available_font
        {
            &ELLIPSIS
        } else {
            &THREE_PERIODS
        };
        // NB: The periods come from whichever font of the block has a period for them, which needn't be its first
        //     available font: That one can be a font whose unicode-range leaves the period out.
        let code_point = u32::from(text[0]);
        let font = font_list.font_for_code_point(
            code_point,
            libgfx_rust::font::emoji_presentation_for_code_point(code_point, None, None),
        );
        let letter_spacing = style.letter_spacing().to_double() as f32;
        let word_spacing = style.word_spacing().to_double() as f32;
        let is_upright =
            inline_level_iterator::text_is_set_upright(style.writing_mode(), style.text_orientation(), code_point);
        let shaped = libgfx_rust::text_layout::shape_text_shared(
            &font,
            text,
            libgfx_rust::text_layout::TextType::Common,
            letter_spacing,
            word_spacing,
            libgfx_rust::text_layout::JoiningContext::default(),
            is_upright,
            language,
        );
        let mut glyphs = shaped.glyphs().clone();
        let width = if is_upright {
            // NB: The font's own size takes any font-size-adjust into account.
            let advance = font.facts().pixel_size + letter_spacing;
            inline_level_iterator::set_glyphs_upright(&mut glyphs, 0.0, advance)
        } else {
            shaped.width()
        };
        let run = TextOverflowRun {
            width,
            glyphs,
            font,
            language,
            length_in_code_units: text.len(),
            is_upright,
        };
        Self {
            width: run.width,
            runs: vec![run],
        }
    }

    fn shape_string(
        style: StyleValues<'_>,
        language: libgfx_rust::text_layout::ShapingLanguage,
        base_direction: u8,
        mut text: Vec<u16>,
    ) -> Self {
        let is_forced_break = |unit| matches!(unit, 0x0a..=0x0d | 0x85 | 0x2028 | 0x2029);
        text.dedup_by(|next, previous| is_forced_break(*next) && is_forced_break(*previous));
        for unit in &mut text {
            if is_forced_break(*unit) || *unit == u16::from(b'\t') {
                *unit = u16::from(b' ');
            }
        }
        let (levels, indices) = bidi::resolve_isolated_line(&text, base_direction);
        let chunked = text_chunker::chunk_text(text_chunker::TextChunkInputs {
            text: &text,
            frozen_font_list: style.frozen_font_list(),
            white_space_collapse: white_space_collapse::PRESERVE,
            word_break: style.word_break(),
            line_break: style.line_break(),
            line_break_language: text_chunker::LineBreakLanguage::Other,
            case_language: libgfx_rust::font::CaseLanguage::Default,
            breaks_after_soft_hyphen: false,
            font_variant_emoji: style.font_variant_emoji(),
            should_wrap_lines: false,
            should_respect_linebreaks: false,
            bidi_levels: Some(&levels),
            splits_at_orientation_changes: false,
        });
        let mut chunks: Vec<_> = chunked.iter().collect();
        chunks.sort_by_key(|chunk| {
            indices[chunk.start()..chunk.start() + chunk.length()]
                .iter()
                .min()
                .copied()
        });
        let runs: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                let font = chunked.font_of(chunk).clone();
                let text_type = if bidi::direction_of_level(chunk.bidi_level) == direction::RTL {
                    libgfx_rust::text_layout::TextType::Rtl
                } else {
                    libgfx_rust::text_layout::TextType::Ltr
                };
                let shaped = libgfx_rust::text_layout::shape_text(
                    &font,
                    &text[chunk.start()..chunk.start() + chunk.length()],
                    text_type,
                    0.0,
                    style.letter_spacing().to_double() as f32,
                    style.word_spacing().to_double() as f32,
                    language,
                );
                TextOverflowRun {
                    width: shaped.width(),
                    glyphs: shaped.into_glyphs(),
                    font,
                    language,
                    length_in_code_units: chunk.length(),
                    is_upright: false,
                }
            })
            .collect();
        Self {
            width: runs.iter().map(|run| run.width).sum(),
            runs,
        }
    }

    fn inline_size(&self) -> CssPixels {
        CssPixels::nearest_value_for_f32(self.width)
    }

    fn insert_fragments(
        mut self,
        context: &InlineFormattingContext<'_>,
        line: &mut line_box::LineBoxData,
        index: usize,
        layout_node: Node,
        start: usize,
        inline_offset: CssPixels,
    ) -> usize {
        if line.uses_last_line_alignment.is_none() && context.atomic_items_are_right_to_left {
            self.runs.reverse();
        }
        let count = self.runs.len();
        let mut run_offset = 0.0;
        let fragments: Vec<_> = self
            .runs
            .into_iter()
            .map(|run| {
                let offset = inline_offset + CssPixels::nearest_value_for_f32(run_offset);
                run_offset += run.width;
                run.into_fragment(context, line, layout_node, start, offset)
            })
            .collect();
        line.fragments.splice(index..index, fragments);
        count
    }
}

impl TextOverflowRun {
    fn into_fragment(
        self,
        context: &InlineFormattingContext<'_>,
        line: &line_box::LineBoxData,
        layout_node: Node,
        start: usize,
        inline_offset: CssPixels,
    ) -> line_box_fragment::LineBoxFragmentData {
        let style_source = context.containing_block;
        let style = context.style(style_source);
        let inline_size = CssPixels::nearest_value_for_f32(self.width);
        let mut fragment = line_box_fragment::LineBoxFragmentData::new(
            layout_node,
            start,
            self.length_in_code_units,
            inline_offset,
            CssPixels::default(),
            inline_size,
            line_builder::content_area_block_size(style),
            CssPixels::default(),
            line.direction,
            line.writing_mode,
            Some(line_box_fragment::GlyphData {
                glyphs: self.glyphs,
                font: self.font,
                language: self.language,
                text_type: line_box_fragment::GLYPH_TEXT_TYPE_COMMON,
                width: self.width,
                is_upright: self.is_upright,
                derived_placements_end: None,
            }),
            line_box_fragment::FragmentBuildFacts {
                style_source,
                is_atomic_inline: false,
                white_space_collapse: style.white_space_collapse(),
                text_utf16: std::ptr::null(),
                text_length_in_code_units: 0,
            },
        );
        fragment.is_text_overflow_ellipsis = true;
        // NB: Placing a line aligns its fragments, so on a line that's placed already, the ellipsis sits on the line's
        //     baseline by itself. The fragments of a placed line are offset from the start of the formatting context,
        //     and its baseline from the start of the line.
        if line.uses_last_line_alignment.is_some() {
            let ascent = CssPixels::nearest_value_for_f32(style.font_ascent());
            fragment.baseline = ascent;
            fragment.block_offset = line.block_start + line.baseline - ascent;
        }
        fragment
    }
}

fn placed_glyph_inline_advance(placed: &libgfx_rust::text_layout::PlacedGlyph, upright_advance: Option<f32>) -> f32 {
    match upright_advance {
        Some(advance) => {
            if placed.glyph.length_in_code_units() != 0 && placed.glyph.should_paint() {
                advance
            } else {
                0.0
            }
        }
        None => placed.glyph.advance,
    }
}

/// The glyphs of `glyphs` whose clusters lie wholly within what `keeps` accepts, as the start and end of each cluster
/// along the inline axis, with the cluster's extent. A cluster such as a base character and its combining marks is
/// kept or dropped as a whole.
fn glyphs_of_clusters_kept(
    glyphs: &libgfx_rust::text_layout::GlyphBuffer,
    upright_advance: Option<f32>,
    keeps: impl Fn(f32, f32) -> bool,
) -> (libgfx_rust::text_layout::GlyphBuffer, Option<(f32, f32)>) {
    let mut cluster_extents = HashMap::<u32, (f32, f32)>::default();
    for placed in glyphs.placed() {
        let advance = placed_glyph_inline_advance(&placed, upright_advance);
        let extent = cluster_extents
            .entry(placed.cluster_start)
            .or_insert((placed.x, placed.x + advance));
        extent.0 = extent.0.min(placed.x);
        extent.1 = extent.1.max(placed.x + advance);
    }
    let mut kept = libgfx_rust::text_layout::GlyphBuffer::default();
    let mut kept_extent = None::<(f32, f32)>;
    for placed in glyphs.placed() {
        let (start, end) = cluster_extents[&placed.cluster_start];
        if !keeps(start, end) {
            continue;
        }
        kept_extent = Some(kept_extent.map_or((start, end), |(kept_start, kept_end)| {
            (kept_start.min(start), kept_end.max(end))
        }));
        kept.push_placed(placed);
    }
    (kept, kept_extent)
}

/// The cluster of `glyphs` that's farthest toward the line's start edge: its left end, or its right end where
/// `from_right` is set. Its start and end along the inline axis.
fn start_edge_cluster(
    glyphs: &libgfx_rust::text_layout::GlyphBuffer,
    upright_advance: Option<f32>,
    from_right: bool,
) -> Option<(f32, f32)> {
    let mut extent = None::<(f32, f32)>;
    for placed in glyphs.placed() {
        let advance = placed_glyph_inline_advance(&placed, upright_advance);
        let (start, end) = (placed.x, placed.x + advance);
        let is_farther = extent.is_none_or(
            |(kept_start, kept_end)| {
                if from_right { end > kept_end } else { start < kept_start }
            },
        );
        if is_farther {
            extent = Some((start, end));
        }
    }
    extent
}

// https://drafts.csswg.org/css-overflow-4/#text-overflow
// "implementations must hide characters and atomic inline-level elements at the applicable edge(s) of the line as
// necessary to fit the ellipsis/string, and place the ellipsis/string immediately adjacent to the applicable edge(s)
// of the remaining inline content. The first character or atomic inline-level element on a line must be clipped
// rather than ellipsed."
fn apply_text_overflow_to_line(line: &mut line_box::LineBoxData, context: &InlineFormattingContext<'_>) {
    if !matches!(line.original_available_inline_size, AvailableSize::Definite(_)) {
        return;
    }
    let available_inline_size = line.original_available_inline_size.to_px_or_zero();
    if line.inline_length <= available_inline_size || line.fragments.is_empty() {
        return;
    }
    let ellipsis = TextOverflowMarker::of_block(context, line);
    // NB: The end edge of a right-to-left line is its left end. Its fragments are laid out from the left, in logical
    //     order, and placing the line aligns its right end with the right edge of the line box, past its indent. So
    //     on a line that's placed already, what overflows is left of where the line box starts; on one that isn't,
    //     it's whatever is more than the available inline size, less the indent, away from its right end. A line
    //     whose items are ordered right to left is mirrored as it's placed, so until then, its end is on its right
    //     like that of any other line.
    let is_placed = line.uses_last_line_alignment.is_some();
    if line.direction == direction::RTL && (is_placed || !context.atomic_items_are_right_to_left) {
        let (left_edge, shift) = if is_placed {
            (line.placed_inline_start, CssPixels::default())
        } else {
            let overflow = line.inline_length - available_inline_size;
            (overflow + line.indent, overflow)
        };
        apply_text_overflow_at_left_edge(line, context, ellipsis, left_edge, shift, available_inline_size);
    } else {
        let line_start = if is_placed {
            line.placed_inline_start
        } else {
            CssPixels::default()
        };
        let ellipsis = if line.direction != direction::RTL && !line.bidi_reordered && context.applies_middle_ellipsis()
        {
            match apply_text_overflow_in_the_middle(line, context, ellipsis, line_start, available_inline_size) {
                Ok(()) => return,
                Err(ellipsis) => ellipsis,
            }
        } else {
            ellipsis
        };
        apply_text_overflow_at_right_edge(
            line,
            context,
            ellipsis,
            line_start + available_inline_size,
            available_inline_size,
        );
    }
}

/// INTEROP: A file input elides the name of its one selected file in the middle of its line rather than at its end,
///          which keeps the name's extension in view. The content before the first text and after the last text on the
///          line stays whole, and the text between keeps what fits of its start and end on either side of the
///          ellipsis. Hands the ellipsis back where the line has no text to elide, other content between its texts, or
///          no room for the ellipsis.
fn apply_text_overflow_in_the_middle(
    line: &mut line_box::LineBoxData,
    context: &InlineFormattingContext<'_>,
    ellipsis: TextOverflowMarker,
    line_start: CssPixels,
    available_inline_size: CssPixels,
) -> Result<(), TextOverflowMarker> {
    let order = line.fragment_indices_in_visual_order();
    let is_text = |fragment: &line_box_fragment::LineBoxFragmentData| {
        fragment.glyphs.is_some() && !fragment.is_atomic_inline && !fragment.is_fully_truncated
    };
    let (Some(first), Some(last)) = (
        order.iter().position(|&index| is_text(&line.fragments[index])),
        order.iter().rposition(|&index| is_text(&line.fragments[index])),
    ) else {
        return Err(ellipsis);
    };
    if !order[first..=last].iter().all(|&index| is_text(&line.fragments[index])) {
        return Err(ellipsis);
    }
    let text_start = line.fragments[order[first]].inline_offset;
    let text_end = {
        let fragment = &line.fragments[order[last]];
        fragment.inline_offset + fragment.inline_length
    };
    let static_inline_size = (text_start - line_start) + (line_start + line.inline_length - text_end);
    let ellipsis_inline_size = ellipsis.inline_size();
    let available_for_text = available_inline_size - static_inline_size - ellipsis_inline_size;
    if available_for_text <= CssPixels::default() {
        return Err(ellipsis);
    }
    let available_on_left = available_for_text / 2;
    let available_on_right = available_for_text - available_on_left;

    // NB: The fragment that the ellipsis follows keeps the clusters of its text that end within the room on the left.
    let mut left = first;
    while left < last {
        let fragment = &line.fragments[order[left]];
        if fragment.inline_offset + fragment.inline_length - text_start > available_on_left {
            break;
        }
        left += 1;
    }
    // NB: The fragment that the ellipsis precedes keeps the clusters of its text that start within the room on the
    //     right.
    let mut right = last;
    while right > left {
        let fragment = &line.fragments[order[right]];
        if text_end - fragment.inline_offset > available_on_right {
            break;
        }
        right -= 1;
    }

    let left_index = order[left];
    let right_fragment = {
        let fragment = &line.fragments[order[right]];
        let glyph_data = fragment.glyphs.as_ref().unwrap();
        let min_text_start = (text_end - available_on_right - fragment.inline_offset).to_double() as f32;
        let (kept, kept_extent) = glyphs_of_clusters_kept(&glyph_data.glyphs, None, |start, _| start >= min_text_start);
        let kept_start = kept_extent.map_or(glyph_data.width, |(start, _)| start);
        let mut right_fragment = fragment.clone();
        let glyph_data = right_fragment.glyphs.as_mut().unwrap();
        glyph_data.glyphs = kept;
        glyph_data.glyphs.update_positions(|_, x, _| *x -= kept_start);
        glyph_data.width -= kept_start;
        glyph_data.derived_placements_end = None;
        let kept_start_px = CssPixels::nearest_value_for_f32(kept_start);
        right_fragment.inline_offset += kept_start_px;
        right_fragment.inline_length -= kept_start_px;
        right_fragment.has_text_overflow_ellipsis = false;
        right_fragment
    };

    let original_left_inline_length = line.fragments[left_index].inline_length;
    let left_fragment = &mut line.fragments[left_index];
    let left_fragment_start = left_fragment.inline_offset;
    let glyph_data = left_fragment.glyphs.as_mut().unwrap();
    let max_text_end = (text_start + available_on_left - left_fragment_start).to_double() as f32;
    let (kept, kept_extent) = glyphs_of_clusters_kept(&glyph_data.glyphs, None, |_, end| end <= max_text_end);
    let kept_end = kept_extent.map_or(0.0, |(_, end)| end);
    glyph_data.glyphs = kept;
    glyph_data.width = kept_end;
    glyph_data.derived_placements_end = None;
    left_fragment.inline_length = CssPixels::nearest_value_for_f32(kept_end);
    left_fragment.has_text_overflow_ellipsis = true;
    let layout_node = left_fragment.layout_node;
    let ellipsis_start = left_fragment.start + left_fragment.length_in_code_units;
    let ellipsis_offset = left_fragment_start + left_fragment.inline_length;

    // NB: What follows the ellipsis moves up to it.
    let right_offset = ellipsis_offset + ellipsis_inline_size;
    let shift = right_fragment.inline_offset - right_offset;
    let right_fragment_start = line.fragments[order[right]].inline_offset;
    line.note_text_overflow_elision(left_fragment_start, original_left_inline_length, None);
    for &hidden in &order[left + 1..=right] {
        hide_fragment_for_text_overflow(&mut line.fragments[hidden], context);
    }
    for &after in &order[right + 1..] {
        line.fragments[after].inline_offset -= shift;
    }
    for marker in &mut line.static_position_markers {
        if marker.inline_offset > right_fragment_start {
            marker.inline_offset -= shift;
        }
    }
    let mut right_fragment = right_fragment;
    right_fragment.inline_offset = right_offset;
    // NB: The fragments stay in logical order: What's left of the fragment the ellipsis precedes follows that
    //     fragment, and the ellipsis follows the fragment it ends.
    line.fragments.insert(order[right] + 1, right_fragment);
    ellipsis.insert_fragments(
        context,
        line,
        left_index + 1,
        layout_node,
        ellipsis_start,
        ellipsis_offset,
    );
    line.inline_length -= shift;
    Ok(())
}

/// Where a fragment's border box starts and ends on its line: The fragment of an atomic inline is its content box.
fn border_box_inline_extent(fragment: &line_box_fragment::LineBoxFragmentData) -> (CssPixels, CssPixels) {
    let start = fragment.inline_offset;
    let end = start + fragment.inline_length;
    match fragment.box_cells.filter(|_| fragment.is_atomic_inline) {
        Some(cells) => (
            start - cells.border_left - cells.padding_left,
            end + cells.padding_right + cells.border_right,
        ),
        None => (start, end),
    }
}

/// Hides a fragment that text-overflow elides, and the box of an atomic inline with it, since that box paints itself.
fn hide_fragment_for_text_overflow(
    fragment: &mut line_box_fragment::LineBoxFragmentData,
    context: &InlineFormattingContext<'_>,
) {
    fragment.is_fully_truncated = true;
    fragment.is_hidden_by_text_overflow = true;
    if fragment.is_atomic_inline {
        context.hide_atomic_inline(fragment.layout_node);
    }
}

// https://drafts.csswg.org/css-overflow-4/#text-overflow
// "For the ellipsis and string values, implementations must hide characters and atomic inline-level elements at the
// applicable edge(s) of the line as necessary to fit the ellipsis/string, and place the ellipsis/string immediately
// adjacent to the applicable edge(s) of the remaining inline content. The first character or atomic inline-level
// element on a line must be clipped rather than ellipsed."
fn apply_text_overflow_at_right_edge(
    line: &mut line_box::LineBoxData,
    context: &InlineFormattingContext<'_>,
    ellipsis: TextOverflowMarker,
    right_edge: CssPixels,
    available_inline_size: CssPixels,
) {
    // NB: Content can only reach as far as leaves room for the ellipsis before the edge.
    let content_right_limit = right_edge - ellipsis.inline_size();
    let mut line_has_visible_content = false;
    let order = line.fragment_indices_in_visual_order();
    for (position, &index) in order.iter().enumerate() {
        let fragment_start = line.fragments[index].inline_offset;
        if border_box_inline_extent(&line.fragments[index]).1 <= content_right_limit {
            line_has_visible_content = true;
            continue;
        }
        let Some(glyph_data) = &line.fragments[index].glyphs else {
            if !line.fragments[index].is_atomic_inline {
                continue;
            }
            // NB: An atomic inline is hidden as a whole, unless it's the first content on the line, and the ellipsis
            //     then follows the content before it.
            let keeps_atomic_inline = !line_has_visible_content;
            let original_inline_length = line.fragments[index].inline_length;
            let ellipsis_offset = if keeps_atomic_inline {
                border_box_inline_extent(&line.fragments[index]).1
            } else {
                order[..position]
                    .iter()
                    .map(|&index| &line.fragments[index])
                    .filter(|fragment| !fragment.is_fully_truncated)
                    .map(|fragment| border_box_inline_extent(fragment).1)
                    .max()
                    .unwrap_or_else(|| border_box_inline_extent(&line.fragments[index]).0)
                    .min(content_right_limit)
            };
            line.note_text_overflow_elision(fragment_start, original_inline_length, None);
            let first_hidden = position + usize::from(keeps_atomic_inline);
            for &hidden in &order[first_hidden..] {
                hide_fragment_for_text_overflow(&mut line.fragments[hidden], context);
            }
            line.fragments[index].has_text_overflow_ellipsis = true;
            let layout_node = line.fragments[index].layout_node;
            ellipsis.insert_fragments(context, line, index + 1, layout_node, 0, ellipsis_offset);
            line.inline_length = available_inline_size;
            line.clamp_static_position_markers_to_inline_end();
            break;
        };
        let max_text_end = (content_right_limit - fragment_start).to_double() as f32;
        let upright_advance = glyph_data.is_upright.then(|| {
            glyph_data.font.facts().pixel_size
                + context
                    .style(line.fragments[index].style_source)
                    .letter_spacing()
                    .to_double() as f32
        });
        let (mut kept, mut kept_extent) =
            glyphs_of_clusters_kept(&glyph_data.glyphs, upright_advance, |_, end| end <= max_text_end);
        let keeps_first_character = kept_extent.is_none() && !line_has_visible_content;
        if keeps_first_character {
            let first = start_edge_cluster(&glyph_data.glyphs, upright_advance, false);
            (kept, kept_extent) = glyphs_of_clusters_kept(&glyph_data.glyphs, upright_advance, |start, _| {
                first.is_some_and(|(first_start, _)| start == first_start)
            });
        }
        let kept_end = kept_extent.map_or(0.0, |(_, end)| end);
        let original_inline_length = line.fragments[index].inline_length;
        let fragment = &mut line.fragments[index];
        let glyph_data = fragment.glyphs.as_mut().unwrap();
        glyph_data.glyphs = kept;
        glyph_data.width = kept_end;
        glyph_data.derived_placements_end = None;
        fragment.inline_length = CssPixels::nearest_value_for_f32(kept_end);
        fragment.has_text_overflow_ellipsis = true;
        let (layout_node, ellipsis_start) = (fragment.layout_node, fragment.start + fragment.length_in_code_units);
        let ellipsis_offset = if keeps_first_character {
            fragment_start + fragment.inline_length
        } else {
            (fragment_start + fragment.inline_length).min(content_right_limit)
        };
        line.note_text_overflow_elision(fragment_start, original_inline_length, None);
        for &later in &order[position + 1..] {
            hide_fragment_for_text_overflow(&mut line.fragments[later], context);
        }
        ellipsis.insert_fragments(context, line, index + 1, layout_node, ellipsis_start, ellipsis_offset);
        line.inline_length = available_inline_size;
        line.clamp_static_position_markers_to_inline_end();
        break;
    }
}

/// `left_edge` is where what's left of the line starts, and `shift` is how far its fragments then move left, so that
/// placing the line leaves them there.
fn apply_text_overflow_at_left_edge(
    line: &mut line_box::LineBoxData,
    context: &InlineFormattingContext<'_>,
    ellipsis: TextOverflowMarker,
    left_edge: CssPixels,
    shift: CssPixels,
    available_inline_size: CssPixels,
) {
    let ellipsis_inline_size = ellipsis.inline_size();
    // NB: Content can only start as far left as leaves room for the ellipsis after the edge.
    let content_left_limit = left_edge + ellipsis_inline_size;
    let mut line_has_visible_content = false;
    let order = line.fragment_indices_in_visual_order();
    for (position, &index) in order.iter().enumerate().rev() {
        let fragment_start = line.fragments[index].inline_offset;
        if border_box_inline_extent(&line.fragments[index]).0 >= content_left_limit {
            line_has_visible_content = true;
            continue;
        }
        let Some(glyph_data) = &line.fragments[index].glyphs else {
            if !line.fragments[index].is_atomic_inline {
                continue;
            }
            // NB: An atomic inline is hidden as a whole, unless it's the first content on the line, and the ellipsis
            //     then precedes the content after it.
            let keeps_atomic_inline = !line_has_visible_content;
            let ellipsis_offset = if keeps_atomic_inline {
                border_box_inline_extent(&line.fragments[index]).0 - ellipsis_inline_size
            } else {
                order[position + 1..]
                    .iter()
                    .map(|&index| &line.fragments[index])
                    .filter(|fragment| !fragment.is_fully_truncated)
                    .map(|fragment| border_box_inline_extent(fragment).0)
                    .min()
                    .unwrap_or_else(|| border_box_inline_extent(&line.fragments[index]).1)
                    .max(content_left_limit)
                    - ellipsis_inline_size
            };
            let original_inline_length = line.fragments[index].inline_length;
            let hidden_end = position + usize::from(!keeps_atomic_inline);
            for &hidden in &order[..hidden_end] {
                hide_fragment_for_text_overflow(&mut line.fragments[hidden], context);
            }
            line.fragments[index].has_text_overflow_ellipsis = true;
            let layout_node = line.fragments[index].layout_node;
            let inserted = ellipsis.insert_fragments(context, line, index, layout_node, 0, ellipsis_offset);
            if shift != CssPixels::default() {
                for fragment in &mut line.fragments {
                    fragment.inline_offset -= shift;
                }
                for marker in &mut line.static_position_markers {
                    marker.inline_offset -= shift;
                }
            }
            line.note_text_overflow_elision(
                line.fragments[index + inserted].inline_offset,
                original_inline_length,
                Some(CssPixels::default()),
            );
            line.inline_length = available_inline_size;
            line.clamp_static_position_markers_to_inline_end();
            break;
        };
        let min_text_start = (content_left_limit - fragment_start).to_double() as f32;
        let upright_advance = glyph_data.is_upright.then(|| {
            glyph_data.font.facts().pixel_size
                + context
                    .style(line.fragments[index].style_source)
                    .letter_spacing()
                    .to_double() as f32
        });
        let (mut kept, mut kept_extent) =
            glyphs_of_clusters_kept(&glyph_data.glyphs, upright_advance, |start, _| start >= min_text_start);
        let keeps_first_character = kept_extent.is_none() && !line_has_visible_content;
        if keeps_first_character {
            let first = start_edge_cluster(&glyph_data.glyphs, upright_advance, true);
            (kept, kept_extent) = glyphs_of_clusters_kept(&glyph_data.glyphs, upright_advance, |_, end| {
                first.is_some_and(|(_, first_end)| end == first_end)
            });
        }
        let original_inline_length = line.fragments[index].inline_length;
        let kept_start = kept_extent.map_or(original_inline_length.to_double() as f32, |(start, _)| start);
        let kept_start_px = CssPixels::nearest_value_for_f32(kept_start);
        let fragment = &mut line.fragments[index];
        kept.update_positions(|_, x, _| *x -= kept_start);
        let glyph_data = fragment.glyphs.as_mut().unwrap();
        glyph_data.glyphs = kept;
        glyph_data.width -= kept_start;
        glyph_data.derived_placements_end = None;
        fragment.inline_offset += kept_start_px;
        fragment.inline_length -= kept_start_px;
        fragment.has_text_overflow_ellipsis = true;
        let (layout_node, ellipsis_start) = (fragment.layout_node, fragment.start + fragment.length_in_code_units);
        let ellipsis_offset = if keeps_first_character {
            fragment.inline_offset - ellipsis_inline_size
        } else {
            (fragment.inline_offset - ellipsis_inline_size).max(left_edge)
        };
        for &earlier in &order[..position] {
            hide_fragment_for_text_overflow(&mut line.fragments[earlier], context);
        }
        let inserted = ellipsis.insert_fragments(context, line, index, layout_node, ellipsis_start, ellipsis_offset);
        if shift != CssPixels::default() {
            for fragment in &mut line.fragments {
                fragment.inline_offset -= shift;
            }
            for marker in &mut line.static_position_markers {
                marker.inline_offset -= shift;
            }
        }
        line.note_text_overflow_elision(
            line.fragments[index + inserted].inline_offset,
            original_inline_length,
            Some(kept_start_px),
        );
        line.inline_length = available_inline_size;
        line.clamp_static_position_markers_to_inline_end();
        break;
    }
}

// https://drafts.csswg.org/css-overflow-4/#block-ellipsis
// The user agent makes room as necessary of the block overflow ellipsis by displacing content from the end of the
// line as if wrapping, until the last soft wrap opportunity that would still allow the entire block overflow
// ellipsis to fit on the line.
fn apply_block_ellipsis(
    line: &mut line_box::LineBoxData,
    context: &InlineFormattingContext<'_>,
    ellipsis_text: &[u16],
) {
    let (style_source, style) = (context.containing_block, context.style(context.containing_block));
    let language = super::text_chunker::shaping_language(&context.pass, context.containing_block, &style);
    // NB: The code points after the first can make it the start of an emoji sequence.
    let mut code_points = char::decode_utf16(ellipsis_text.iter().copied())
        .map(|result| result.unwrap_or(char::REPLACEMENT_CHARACTER) as u32);
    let first_code_point = code_points.next().unwrap_or(char::REPLACEMENT_CHARACTER as u32);
    let next_code_point = code_points.next();
    let code_point_after_next = code_points.next();
    let presentation =
        libgfx_rust::font::emoji_presentation_for_code_point(first_code_point, next_code_point, code_point_after_next);
    let font = style
        .frozen_font_list()
        .font_for_code_point(first_code_point, presentation);
    let shaped_ellipsis = libgfx_rust::text_layout::shape_text(
        &font,
        ellipsis_text,
        libgfx_rust::text_layout::TextType::Common,
        0.0,
        style.letter_spacing().to_double() as f32,
        style.word_spacing().to_double() as f32,
        language,
    );
    let ellipsis_width = shaped_ellipsis.width();
    let ellipsis_inline_size = CssPixels::nearest_value_for_f32(ellipsis_width);
    let available_inline_size = match line.original_available_inline_size {
        AvailableSize::Definite(size) => size,
        _ => line.inline_length + ellipsis_inline_size,
    };
    line.inline_length_before_block_ellipsis = Some(line.inline_length);
    // NB: The block overflow ellipsis takes the place of any text-overflow ellipsis on the line, and the fragment that
    //     text-overflow cut keeps what of its text still fits.
    line.fragments.retain(|fragment| !fragment.is_text_overflow_ellipsis);
    for fragment in &mut line.fragments {
        fragment.has_text_overflow_ellipsis = false;
    }
    line.trim_trailing_whitespace_before_block_ellipsis();
    let available_for_content = (available_inline_size - ellipsis_inline_size).max(CssPixels::default());
    let content_fits = line.inline_length <= available_for_content;
    let opportunity = if content_fits {
        None
    } else {
        line.fragments.iter().enumerate().rev().find_map(|(index, fragment)| {
            let trailing = fragment.trailing_whitespace;
            let inline_size = fragment.inline_length - trailing.inline_size;
            let inline_offset = fragment.inline_offset + inline_size;
            if fragment.has_soft_wrap_opportunity_after && inline_offset <= available_for_content {
                return Some((
                    index + 1,
                    inline_offset,
                    fragment.length_in_code_units - trailing.length_in_code_units,
                    inline_size,
                    None,
                ));
            }
            let offsets = &fragment.block_ellipsis_text.as_ref()?.soft_wrap_offsets;
            let style = context.style(fragment.style_source);
            let text_content = context.pass.text_content(fragment.layout_node);
            offsets.iter().rev().find_map(|offset| {
                if *offset <= fragment.start || *offset >= fragment.start + fragment.length_in_code_units {
                    return None;
                }
                let length = *offset - fragment.start;
                let (inline_size, glyphs) = fragment.reshape_prefix_for_block_ellipsis(
                    &text_content.text,
                    *offset,
                    style.letter_spacing().to_double() as f32,
                    style.word_spacing().to_double() as f32,
                );
                let inline_offset = fragment.inline_offset + inline_size;
                (inline_offset <= available_for_content)
                    .then(|| (index + 1, inline_offset, length, inline_size, Some(glyphs)))
            })
        })
    };
    let (first_displaced_fragment, retained_inline_size) = if content_fits {
        (line.fragments.len(), line.inline_length)
    } else if let Some((fragment_count, inline_offset, length, inline_size, reshaped_glyphs)) = opportunity {
        let last_retained_fragment = &mut line.fragments[fragment_count - 1];
        if last_retained_fragment.length_in_code_units > length {
            let mut retained_code_units = 0usize;
            if let Some(glyphs) = reshaped_glyphs {
                last_retained_fragment.glyphs = Some(glyphs);
            } else if let Some(glyphs) = &mut last_retained_fragment.glyphs {
                let retained_glyph_count = glyphs
                    .glyphs
                    .iter()
                    .take_while(|glyph| {
                        retained_code_units += glyph.length_in_code_units();
                        retained_code_units <= length
                    })
                    .count();
                glyphs.glyphs.truncate(retained_glyph_count);
                glyphs.width = inline_size.to_double() as f32;
            }
            last_retained_fragment.length_in_code_units = length;
            last_retained_fragment.inline_length = inline_size;
            last_retained_fragment.trailing_whitespace = Default::default();
        }
        (fragment_count, inline_offset)
    } else {
        // INTEROP: Legacy -webkit-line-clamp truncates unbreakable text at a glyph boundary when no soft wrap exists.
        // NB: Trailing inline box edges can overflow available_for_content even when every content fragment fits.
        //     Preserve those fragments if glyph truncation therefore finds no boundary to remove.
        let mut retained_inline_size: Option<CssPixels> = None;
        let mut all_content_fits = true;
        for fragment in line.visible_fragments() {
            let content_inline_size = if fragment.is_atomic_inline {
                Some(fragment.inline_length)
            } else {
                fragment
                    .glyphs
                    .as_ref()
                    .filter(|glyphs| !glyphs.glyphs.is_empty())
                    .map(|glyphs| CssPixels::nearest_value_for_f32(glyphs.width))
            };
            let Some(content_inline_size) = content_inline_size else {
                continue;
            };
            let fragment_end = fragment.inline_offset + content_inline_size;
            if fragment_end > available_for_content {
                all_content_fits = false;
                break;
            }
            retained_inline_size = Some(retained_inline_size.unwrap_or_default().max(fragment_end));
        }
        let preserve_existing_fragments = retained_inline_size
            .filter(|_| all_content_fits)
            .map(|retained_inline_size| (line.fragments.len(), retained_inline_size));
        truncate_line_at_glyph_boundary(line, available_for_content, line.direction)
            .or(preserve_existing_fragments)
            .unwrap_or_default()
    };
    for fragment in &mut line.fragments[first_displaced_fragment..] {
        fragment.is_fully_truncated = true;
        fragment.is_hidden_by_text_overflow = false;
        if fragment.is_atomic_inline {
            context.hide_atomic_inline(fragment.layout_node);
        }
    }
    line.static_position_markers
        .retain(|marker| marker.inline_offset <= retained_inline_size);

    // https://drafts.csswg.org/css-overflow-4/#block-ellipsis
    // For bidi purposes, the block overflow ellipsis must be treated as an anonymous inline with unicode-bidi:
    // isolate, with the same embedding level as the bidi paragraph, and which inherits direction from the bidi
    // paragraph.
    let ellipsis_precedes_content = context.bidi_paragraphs.is_empty()
        && line.direction == direction::RTL
        && line
            .visible_fragments()
            .next_back()
            .is_none_or(|fragment| fragment.current_insert_direction != direction::LTR);
    let (content_inline_start, ellipsis_inline_offset) = if ellipsis_precedes_content {
        (ellipsis_inline_size, CssPixels::default())
    } else {
        (CssPixels::default(), retained_inline_size)
    };
    for fragment in &mut line.fragments {
        fragment.inline_offset += content_inline_start;
    }
    for marker in &mut line.static_position_markers {
        marker.inline_offset += content_inline_start;
    }
    line.inline_length = retained_inline_size + ellipsis_inline_size;

    let baseline = CssPixels::nearest_value_for_f32(style.font_ascent())
        + (style.line_height() - CssPixels::nearest_value_for_f32(style.font_ascent() + style.font_descent())) / 2;
    let boundary_fragment = line.visible_fragments().next_back().or_else(|| line.fragments.first());
    let layout_node =
        boundary_fragment.map_or_else(|| context.first_child(style_source), |fragment| fragment.layout_node);
    let start = boundary_fragment.map_or(0, |fragment| {
        if fragment.is_fully_truncated {
            fragment.start
        } else {
            fragment.start + fragment.length_in_code_units
        }
    });
    let mut ellipsis = line_box_fragment::LineBoxFragmentData::new(
        layout_node,
        start,
        ellipsis_text.len(),
        ellipsis_inline_offset,
        CssPixels::default(),
        ellipsis_inline_size,
        line_builder::content_area_block_size(style),
        CssPixels::default(),
        line.direction,
        line.writing_mode,
        Some(line_box_fragment::GlyphData {
            glyphs: shaped_ellipsis.into_glyphs(),
            font,
            language,
            text_type: line_box_fragment::GLYPH_TEXT_TYPE_COMMON,
            width: ellipsis_width,
            is_upright: false,
            derived_placements_end: None,
        }),
        line_box_fragment::FragmentBuildFacts {
            style_source,
            is_atomic_inline: false,
            white_space_collapse: style.white_space_collapse(),
            text_utf16: std::ptr::null(),
            text_length_in_code_units: 0,
        },
    );
    // https://drafts.csswg.org/css-overflow-4/#block-ellipsis
    // The block overflow ellipsis is wrapped in an anonymous inline whose parent is the block container's root
    // inline box. This inline is assigned line-height: 0.
    // NB: The fragment is inserted after line sizing, so its recorded block length is only used to align its glyphs
    //     and cannot increase the line box's block size.
    ellipsis.baseline = baseline;
    ellipsis.is_block_ellipsis = true;
    line.push_fragment(ellipsis);
}

pub(crate) fn apply_to_fragments(
    text_justify: u8,
    atomic_items_are_right_to_left: bool,
    line: &mut line_box::LineBoxData,
    context: &InlineFormattingContext<'_>,
) {
    if text_justify == text_justify::NONE {
        return;
    }
    assert!(matches!(
        text_justify,
        text_justify::AUTO | text_justify::INTER_WORD | text_justify::INTER_CHARACTER
    ));

    let excess_inline_space =
        line.original_available_inline_size.to_px_or_zero() - (line.inline_length - line.hanging_space_inline_size);
    // https://drafts.csswg.org/css-text-3/#text-align-property
    // If (after justification, if any) the inline contents of a line box are too long to fit within it, then the
    // contents are start-aligned: any content that doesn't fit overflows the line box's end edge.
    if excess_inline_space < CssPixels::default() {
        return;
    }
    let mut excess_inline_space_including_whitespace = excess_inline_space;
    let fragment_count = line.fragments.len();
    // Negative margins can put a fragment before its predecessor's offset. Expand spaces in bidi placement order.
    let order = line.bidi_reordered.then(|| {
        let mut indices: Vec<_> = (0..fragment_count).collect();
        indices.sort_by_key(|&index| line.fragments[index].bidi_visual_index);
        indices
    });
    let visual_index = |index| {
        if let Some(order) = &order {
            order[index]
        } else if atomic_items_are_right_to_left {
            fragment_count - 1 - index
        } else {
            index
        }
    };
    // INTEROP: Justification also widens the tracks of ruby bases next to each other in the same ruby, one
    //          opportunity between each two, as long as a fragment of something else doesn't come between them.
    let ruby_justifies = context.style(context.containing_block).writing_mode() == writing_mode::HORIZONTAL_TB
        && text_justify != text_justify::INTER_WORD;
    let bare_ruby_base = |fragment: &line_box_fragment::LineBoxFragmentData| {
        let mut node = fragment.style_source;
        while !node.is_invalid() && node != context.containing_block {
            let parent = context.parent_node(node);
            let display = context.style(node).display();
            if display.is_internal_ruby() && display.internal == display_internal::RUBY_BASE {
                return (!parent.is_invalid()
                    && context.style(parent).display().is_ruby_inside()
                    && !context.facts(parent).is_anonymous())
                .then_some(line_box_fragment::RubyTrack {
                    ruby: parent,
                    unit: line_box_fragment::RubyUnit::Base(node),
                    slot: Some(0),
                    slots: 1,
                    centered: false,
                    base: true,
                });
            }
            if !context.facts(node).is_fragmented_inline() {
                break;
            }
            node = parent;
        }
        None
    };
    let tracks: Vec<_> = line
        .fragments
        .iter()
        .map(|fragment| {
            if !ruby_justifies || fragment.is_fully_truncated {
                None
            } else if fragment.ruby_track.is_some() {
                fragment.ruby_track
            } else if fragment.is_ruby_annotation {
                None
            } else {
                bare_ruby_base(fragment)
            }
        })
        .collect();
    // The ruby units in visual order, each with the run of units it widens with and its first track in that run.
    struct RubyUnitOnLine {
        track: line_box_fragment::RubyTrack,
        run: usize,
        first_track: usize,
    }
    let mut units = Vec::<RubyUnitOnLine>::new();
    let mut run_track_counts = Vec::<usize>::new();
    let mut unit_of_fragment = vec![None; fragment_count];
    let mut breaks_run = true;
    for index in 0..fragment_count {
        let index = visual_index(index);
        let Some(track) = tracks[index] else {
            if !line.fragments[index].is_ruby_annotation {
                breaks_run = true;
            }
            continue;
        };
        let unit = match units.iter().rposition(|unit| unit.track.unit == track.unit) {
            Some(unit) => unit,
            None => {
                if breaks_run || units.last().is_none_or(|unit| unit.track.ruby != track.ruby) {
                    run_track_counts.push(0);
                }
                let run = run_track_counts.len() - 1;
                units.push(RubyUnitOnLine {
                    track,
                    run,
                    first_track: run_track_counts[run],
                });
                run_track_counts[run] += track.slots;
                units.len() - 1
            }
        };
        breaks_run = false;
        unit_of_fragment[index] = Some(unit);
    }
    let mut opportunity_count = run_track_counts.iter().map(|count| count - 1).sum::<usize>();
    for (index, fragment) in line.fragments.iter().enumerate() {
        if !fragment.is_fully_truncated
            && !fragment.is_ruby_annotation
            && line.hanging_space_fragments.binary_search(&index).is_err()
        {
            let (count, advance) = fragment.justification_opportunities(|| {
                context.style(fragment.style_source).letter_spacing().to_double() as f32
            });
            opportunity_count += count;
            excess_inline_space_including_whitespace += advance;
        }
    }
    if opportunity_count == 0 {
        return;
    }
    let mut previous_target = 0;
    let mut space_sizes = (1..=opportunity_count).map(|index| {
        let target = (i128::from(excess_inline_space_including_whitespace.raw_value()) * index as i128
            / opportunity_count as i128) as i32;
        let size = CssPixels::from_raw(target - previous_target);
        previous_target = target;
        size
    });
    let track_shares: Vec<Vec<CssPixels>> = run_track_counts
        .iter()
        .map(|&count| {
            let extra = (&mut space_sizes)
                .take(count - 1)
                .fold(CssPixels::default(), |total, share| total + share);
            (0..count)
                .map(|index| {
                    let boundary = |index: usize| i64::from(extra.raw_value()) * index as i64 / count as i64;
                    CssPixels::from_raw((boundary(index + 1) - boundary(index)) as i32)
                })
                .collect()
        })
        .collect();
    // The inline extent of each unit and of the bases in each of its tracks, before justification.
    type UnitExtent = (CssPixels, CssPixels, Vec<Option<(CssPixels, CssPixels)>>);
    let mut unit_extents: Vec<UnitExtent> =
        vec![(CssPixels::from_raw(i32::MAX), CssPixels::from_raw(i32::MIN), Vec::new()); units.len()];
    for (index, fragment) in line.fragments.iter().enumerate() {
        let (Some(unit), Some(track)) = (unit_of_fragment[index], tracks[index]) else {
            continue;
        };
        let (fragment_start, fragment_end) = (fragment.inline_offset, fragment.inline_offset + fragment.inline_length);
        let (start, end, slot_extents) = &mut unit_extents[unit];
        *start = (*start).min(fragment_start);
        *end = (*end).max(fragment_end);
        slot_extents.resize(track.slots, None);
        if let (true, Some(slot)) = (track.base, track.slot) {
            slot_extents[slot] = Some(
                slot_extents[slot].map_or((fragment_start, fragment_end), |(first, last)| {
                    (first.min(fragment_start), last.max(fragment_end))
                }),
            );
        }
    }
    let unit_shares =
        |unit: &RubyUnitOnLine| &track_shares[unit.run][unit.first_track..unit.first_track + unit.track.slots];
    let sum = |shares: &[CssPixels]| shares.iter().fold(CssPixels::default(), |total, &share| total + share);
    let mut running_diff = CssPixels::default();
    // The unit being laid out, with the inline extent its fragments take before it's widened.
    let mut open_unit: Option<(usize, CssPixels, CssPixels)> = None;
    for index in 0..=fragment_count {
        let index = (index < fragment_count).then(|| visual_index(index));
        let unit = index.and_then(|index| unit_of_fragment[index]);
        if let Some((open, start, end)) = open_unit
            && Some(open) != unit
        {
            let extra = sum(unit_shares(&units[open]));
            running_diff += extra;
            line.ruby_extents.push((units[open].track.ruby, start, end + extra));
            for marker in &mut line.static_position_markers {
                if marker.inline_offset >= end {
                    marker.inline_offset += extra;
                }
            }
            for strut in &mut line.inline_box_struts {
                if strut.inline_offset >= end {
                    strut.inline_offset += extra;
                }
            }
            open_unit = None;
        }
        let Some(index) = index else {
            break;
        };
        let fragment = &mut line.fragments[index];
        if fragment.is_fully_truncated {
            continue;
        }
        fragment.inline_offset += running_diff;
        if let Some(unit) = unit {
            let (start, end) = (fragment.inline_offset, fragment.inline_offset + fragment.inline_length);
            open_unit = Some(open_unit.map_or((unit, start, end), |(unit, first, last)| {
                (unit, first.min(start), last.max(end))
            }));
            let shares = unit_shares(&units[unit]);
            let track = tracks[index].expect("a fragment of a ruby unit has a track");
            fragment.inline_offset += match track.slot {
                Some(slot) if track.centered => sum(&shares[..slot]) + shares[slot] / 2,
                // NB: Bases kept at the start of their tracks share all the room their unit has past them.
                Some(slot) if track.base => {
                    let (unit_start, unit_end, slot_extents) = &unit_extents[unit];
                    let extent =
                        |slot: usize| slot_extents[slot].map_or(CssPixels::default(), |(first, last)| last - first);
                    let bases = (0..track.slots).fold(CssPixels::default(), |total, slot| total + extent(slot));
                    let room = *unit_end - *unit_start + sum(shares) - bases;
                    let boundary = |index: usize| i64::from(room.raw_value()) * index as i64 / track.slots as i64;
                    let before = (0..slot).fold(CssPixels::default(), |total, before| {
                        total + extent(before) + CssPixels::from_raw((boundary(before + 1) - boundary(before)) as i32)
                    });
                    *unit_start - slot_extents[slot].map_or(*unit_start, |(first, _)| first) + before
                }
                Some(slot) => sum(&shares[..slot]),
                None => sum(shares) / 2,
            };
        }
        if !fragment.is_ruby_annotation && line.hanging_space_fragments.binary_search(&index).is_err() {
            let style_source = fragment.style_source;
            let diff = fragment.justify_spaces(&mut space_sizes, || {
                context.style(style_source).letter_spacing().to_double() as f32
            });
            if diff == CssPixels::default() {
                continue;
            }
            running_diff += diff;
            for marker in &mut line.static_position_markers {
                // This intentionally compares against the fragment's already
                // shifted offset, matching the C++ ordering.
                if marker.inline_offset > fragment.inline_offset {
                    marker.inline_offset += diff;
                }
            }
            for strut in &mut line.inline_box_struts {
                if strut.inline_offset > fragment.inline_offset {
                    strut.inline_offset += diff;
                }
            }
        }
    }
}

pub(crate) const EDGE_TOP: u8 = 1 << 0;
pub(crate) const EDGE_RIGHT: u8 = 1 << 1;
pub(crate) const EDGE_BOTTOM: u8 = 1 << 2;
pub(crate) const EDGE_LEFT: u8 = 1 << 3;

pub(crate) use inline_content::InlineBoxPieceRecord as InlineBoxPieceData;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StagedPiece {
    pub(crate) piece: InlineBoxPieceData,
    pub(crate) depth: u32,
    pub(crate) discovery_index: usize,
}

pub(crate) fn sort_for_emission(pieces: &mut [StagedPiece]) {
    pieces.sort_by_key(|piece| {
        (
            piece.piece.line_index,
            piece.depth,
            piece.discovery_index,
            piece.piece.first_fragment_index,
        )
    });
}

#[derive(Debug)]
struct PerLine {
    line_index: usize,
    visual_range: Option<std::ops::Range<usize>>,
    last_bidi_position: Option<bidi::Position>,
    fragment_indices: Vec<u32>,
    contributions_inline_range: Option<(CssPixels, CssPixels)>,
    first_direct_fragment_block_start: Option<CssPixels>,
    max_direct_fragment_block_length: CssPixels,
    interrupting_block: Option<((CssPixels, CssPixels), CandidateLineCorners)>,
    first_fragment_index: Option<u32>,
    fragment_count: u32,
    /// Whether the inline box is on the line by its strut alone, with no fragment of its content there.
    is_strut: bool,
    /// For a piece of a ruby annotation level, the reading it holds: Each reading is a fragment of its level.
    ruby_reading: Option<Node>,
    /// The block extent of the reading a piece of a ruby annotation level holds, which the piece covers.
    reading_block_range: Option<(CssPixels, CssPixels)>,
}

impl PerLine {
    fn new(line_index: usize) -> Self {
        Self {
            line_index,
            visual_range: None,
            last_bidi_position: None,
            fragment_indices: Vec::new(),
            contributions_inline_range: None,
            first_direct_fragment_block_start: None,
            max_direct_fragment_block_length: CssPixels::default(),
            interrupting_block: None,
            first_fragment_index: None,
            fragment_count: 0,
            is_strut: false,
            ruby_reading: None,
            reading_block_range: None,
        }
    }

    fn note_fragment(&mut self, index: u32, visual_index: Option<usize>, bidi_position: Option<bidi::Position>) {
        let first = self.first_fragment_index.unwrap_or(index);
        let end = (first + self.fragment_count).max(index + 1);
        let first = first.min(index);
        self.first_fragment_index = Some(first);
        self.fragment_count = end - first;
        if let Some(visual_index) = visual_index {
            self.visual_range.get_or_insert(visual_index..visual_index).end = visual_index + 1;
            self.fragment_indices.push(index);
            if bidi_position.is_some() {
                self.last_bidi_position = bidi_position;
            }
        }
    }

    fn sparse_fragment_ranges(&mut self) -> Option<std::sync::Arc<[std::ops::Range<u32>]>> {
        if self.fragment_indices.is_empty() || self.fragment_indices.len() == self.fragment_count as usize {
            return None;
        }
        self.fragment_indices.sort_unstable();
        let mut ranges: Vec<std::ops::Range<u32>> = Vec::new();
        for &index in &self.fragment_indices {
            if let Some(last) = ranges.last_mut()
                && last.end == index
            {
                last.end += 1;
            } else {
                ranges.push(index..index + 1);
            }
        }
        Some(ranges.into())
    }
}

#[derive(Debug)]
struct PerNode {
    node: Node,
    parent_index: Option<usize>,
    depth: u32,
    lines: Vec<PerLine>,
    first_line_with_content: Option<usize>,
    last_line_with_content: Option<usize>,
}

fn ensure_line(per_node: &mut PerNode, line_index: usize) -> &mut PerLine {
    let insertion = per_node.lines.partition_point(|line| line.line_index <= line_index);
    if insertion != 0 && per_node.lines[insertion - 1].line_index == line_index {
        return &mut per_node.lines[insertion - 1];
    }
    per_node.lines.insert(insertion, PerLine::new(line_index));
    &mut per_node.lines[insertion]
}

fn piece_for_fragment<'a>(
    per_node: &'a mut PerNode,
    line_index: usize,
    visual_index: Option<usize>,
    bidi_position: Option<bidi::Position>,
    paragraphs: &[bidi::Paragraph],
) -> &'a mut PerLine {
    let Some(visual_index) = visual_index else {
        return ensure_line(per_node, line_index);
    };
    if !per_node.lines.last().is_some_and(|piece| {
        piece.line_index == line_index
            && piece
                .visual_range
                .as_ref()
                .is_some_and(|range| range.end == visual_index)
            && piece
                .last_bidi_position
                .zip(bidi_position)
                .is_none_or(|(previous, current)| {
                    previous.paragraph == current.paragraph
                        && paragraphs[current.paragraph].same_unwrapped_inline_piece(
                            per_node.node,
                            previous.offset,
                            current.offset,
                        )
                })
    }) {
        per_node.lines.push(PerLine::new(line_index));
    }
    per_node.lines.last_mut().unwrap()
}

fn piece_for_reading(per_node: &mut PerNode, line_index: usize, reading: Node) -> &mut PerLine {
    let first = per_node.lines.partition_point(|piece| piece.line_index < line_index);
    let end = per_node.lines.partition_point(|piece| piece.line_index <= line_index);
    if let Some(index) = (first..end).find(|&index| per_node.lines[index].ruby_reading == Some(reading)) {
        return &mut per_node.lines[index];
    }
    let mut piece = PerLine::new(line_index);
    piece.ruby_reading = Some(reading);
    per_node.lines.insert(end, piece);
    &mut per_node.lines[end]
}

fn piece_for_child<'a>(parent: &'a mut PerNode, child: &PerLine, child_node: Node) -> &'a mut PerLine {
    if parent
        .lines
        .iter()
        .any(|piece| piece.line_index == child.line_index && piece.ruby_reading == Some(child_node))
    {
        return piece_for_reading(parent, child.line_index, child_node);
    }
    let Some(visual_range) = &child.visual_range else {
        return ensure_line(parent, child.line_index);
    };
    let first_on_line = parent
        .lines
        .partition_point(|piece| piece.line_index < child.line_index);
    parent.lines[first_on_line..]
        .iter_mut()
        .take_while(|piece| piece.line_index == child.line_index)
        .find(|piece| {
            piece
                .visual_range
                .as_ref()
                .is_some_and(|range| range.contains(&visual_range.start))
        })
        .expect("a parent inline piece contains the child piece's fragments")
}

fn note_contribution(line: &mut PerLine, inline_start: CssPixels, inline_end: CssPixels) {
    line.contributions_inline_range = Some(
        line.contributions_inline_range
            .map_or((inline_start, inline_end), |(current_start, current_end)| {
                (current_start.min(inline_start), current_end.max(inline_end))
            }),
    );
}

fn nesting_depth(context: &InlineFormattingContext, node: Node) -> u32 {
    let mut depth = 1;
    let mut ancestor = context.nearest_fragmented_inline_ancestor(node);
    while !ancestor.is_invalid() {
        depth += 1;
        ancestor = context.nearest_fragmented_inline_ancestor(ancestor);
    }
    depth
}

fn edge_bits(low: bool, high: bool) -> u8 {
    let mut edges = EDGE_TOP | EDGE_BOTTOM;
    if low {
        edges |= EDGE_LEFT;
    }
    if high {
        edges |= EDGE_RIGHT;
    }
    edges
}

pub(crate) struct InlineContainingBlockRectCandidate {
    pub(crate) inline_containing_block: Node,
    pub(crate) rect: CssPixelRect,
}

#[derive(Clone, Copy, Debug)]
struct CandidateLineCorners {
    inline_start: CssPixels,
    inline_end: CssPixels,
    block_start: CssPixels,
    block_end: CssPixels,
}

impl CandidateLineCorners {
    fn unite(&mut self, other: Self) {
        self.inline_start = self.inline_start.min(other.inline_start);
        self.inline_end = self.inline_end.max(other.inline_end);
        self.block_start = self.block_start.min(other.block_start);
        self.block_end = self.block_end.max(other.block_end);
    }
}

#[derive(Default)]
struct FirstAndLastContentLineCorners {
    first: Option<CandidateLineCorners>,
    last: Option<CandidateLineCorners>,
}

pub(crate) fn compute(
    context: &InlineFormattingContext,
) -> (Vec<InlineBoxPieceData>, Vec<InlineContainingBlockRectCandidate>) {
    let writing_mode = context.style(context.containing_block).writing_mode();
    let mirrors_line = writing_mode == writing_mode::VERTICAL_LR;
    let trimmed_content_edges = |style| {
        if matches!(
            writing_mode,
            writing_mode::HORIZONTAL_TB | writing_mode::VERTICAL_RL | writing_mode::VERTICAL_LR
        ) {
            line_builder::trimmed_inline_content_edges(style, mirrors_line)
        } else {
            None
        }
    };
    let collect_inline_containing_block_rects = context
        .run
        .fragments
        .is_some_and(fragment_tree::RunFragmentBuilder::any_pending_abspos_has_inline_containing_block);
    let container_inline_axis_is_reverse =
        collect_inline_containing_block_rects && context.facts(context.containing_block).inline_axis_is_reverse();
    let mut inline_containing_block_rect_candidates = Vec::<InlineContainingBlockRectCandidate>::new();
    let mut per_nodes = Vec::<PerNode>::new();
    let mut node_to_index = HashMap::<Node, usize>::default();
    let mut has_reordered_lines = false;

    let mut committed_fragment_index = 0u32;
    for (line_index, line) in context.line_data().line_boxes.iter().enumerate() {
        let fragments = line
            .fragments
            .iter()
            .filter(|fragment| !fragment.is_fully_truncated && !fragment.is_block_ellipsis)
            .map(|fragment| {
                let index = committed_fragment_index;
                committed_fragment_index += 1;
                (fragment, index)
            });
        let mut note_fragment = |fragment: &line_box_fragment::LineBoxFragmentData, fragment_index, visual_index| {
            // NB: The text-overflow ellipsis is committed like any other fragment, so it takes an index, but it
            //     belongs to no inline box.
            if fragment.is_text_overflow_ellipsis {
                return;
            }
            let interrupting = line.has_block_level_box;
            // Block-level here means what the line builder interrupted the line for, which includes
            // boxes whose outer display is not `block` (e.g. `run-in`, laid out as a block).
            debug_assert!(
                !interrupting || context.facts(fragment.layout_node).is_inline_flow_interrupting_block(),
                "an interrupting line's fragment must be a block-level box"
            );
            let position = fragment.offset();
            let size = fragment.size();
            let mut inline_start = position.0;
            let mut inline_end = inline_start + size.0;
            let block_start = position.1;
            let block_length = size.1;

            if !interrupting && fragment.is_atomic_inline {
                let atomic_inline = fragment.box_cells();
                inline_start -= atomic_inline.margin_left + atomic_inline.border_box_left(false);
                inline_end += atomic_inline.margin_right + atomic_inline.border_box_right(false);
            }

            let interrupting_block = if interrupting {
                let block = line
                    .block_level_box
                    .expect("a line interrupted for a block-level box keeps the box")
                    .cells;
                let collapsed = block.uses_collapsing_borders_model();
                let extent_block_start = block_start - block.border_box_top(collapsed);
                // NB: A block-level box inside an inline box adds nothing to the inline extent of that inline box, so
                //     on the block's line, the inline box takes no more room than an empty piece at the line's start.
                let line_start = if context.facts(context.containing_block).inline_axis_is_reverse() {
                    context.inline_size_of_block_container_holding_lines()
                } else {
                    CssPixels::default()
                };
                Some((
                    position,
                    CandidateLineCorners {
                        inline_start: line_start,
                        inline_end: line_start,
                        block_start: extent_block_start,
                        block_end: extent_block_start + block.border_box_block_size(collapsed),
                    },
                ))
            } else {
                None
            };

            let mut direct = true;
            let mut previous: Option<usize> = None;
            let mut ancestor = context.inline_box_for_fragment(fragment.layout_node);
            while !ancestor.is_invalid() {
                let node_index = if let Some(index) = node_to_index.get(&ancestor) {
                    *index
                } else {
                    let index = per_nodes.len();
                    per_nodes.push(PerNode {
                        node: ancestor,
                        parent_index: None,
                        depth: nesting_depth(context, ancestor),
                        lines: Vec::new(),
                        first_line_with_content: None,
                        last_line_with_content: None,
                    });
                    node_to_index.insert(ancestor, index);
                    index
                };
                let reading = previous
                    .filter(|_| {
                        let display = context.style(ancestor).display();
                        display.is_internal_ruby() && display.internal == display_internal::RUBY_TEXT_CONTAINER
                    })
                    .map(|previous| per_nodes[previous].node);
                if let Some(previous) = previous {
                    per_nodes[previous].parent_index = Some(node_index);
                }
                previous = Some(node_index);
                let per_node = &mut per_nodes[node_index];
                let line = if let Some(reading) = reading {
                    piece_for_reading(per_node, line_index, reading)
                } else {
                    piece_for_fragment(
                        per_node,
                        line_index,
                        visual_index,
                        fragment.bidi_position,
                        &context.bidi_paragraphs,
                    )
                };
                line.note_fragment(fragment_index, visual_index, fragment.bidi_position);
                if let Some(interrupting_block) = interrupting_block {
                    line.interrupting_block.get_or_insert(interrupting_block);
                    ancestor = context.nearest_fragmented_inline_ancestor(ancestor);
                    continue;
                }
                if direct {
                    note_contribution(line, inline_start, inline_end);
                    if !fragment.is_atomic_inline {
                        line.first_direct_fragment_block_start.get_or_insert(block_start);
                        line.max_direct_fragment_block_length = line.max_direct_fragment_block_length.max(block_length);
                    }
                }
                per_node.first_line_with_content.get_or_insert(line_index);
                per_node.last_line_with_content = Some(line_index);
                direct = false;
                ancestor = context.nearest_fragmented_inline_ancestor(ancestor);
            }
        };
        if line.bidi_reordered {
            has_reordered_lines = true;
            let mut fragments: Vec<_> = fragments.collect();
            fragments.sort_by_key(|(fragment, _)| fragment.bidi_visual_index);
            for (visual_index, (fragment, index)) in fragments.into_iter().enumerate() {
                note_fragment(fragment, index, Some(visual_index));
            }
        } else {
            for (fragment, index) in fragments {
                note_fragment(fragment, index, None);
            }
        }
        for &(ruby, start, end) in &line.ruby_extents {
            if let Some(&node_index) = node_to_index.get(&ruby) {
                note_contribution(ensure_line(&mut per_nodes[node_index], line_index), start, end);
            }
        }
        if !line.takes_inline_box_struts() {
            continue;
        }
        // An inline box that's on the line by its strut alone gets a piece there too, as wide as nothing.
        for strut in &line.inline_box_struts {
            let node_index = *node_to_index.entry(strut.box_).or_insert_with(|| {
                per_nodes.push(PerNode {
                    node: strut.box_,
                    parent_index: None,
                    depth: nesting_depth(context, strut.box_),
                    lines: Vec::new(),
                    first_line_with_content: None,
                    last_line_with_content: None,
                });
                per_nodes.len() - 1
            });
            let per_node = &mut per_nodes[node_index];
            let per_line = ensure_line(per_node, line_index);
            if per_line.first_fragment_index.is_some() {
                continue;
            }
            per_line.is_strut = true;
            note_contribution(per_line, strut.inline_offset, strut.inline_offset);
            per_node.first_line_with_content.get_or_insert(line_index);
            per_node.last_line_with_content = Some(line_index);
        }
    }

    let without_fragments: Vec<_> = context
        .fragmented_inlines_in_pre_order
        .iter()
        .copied()
        .filter(|node| context.facts(*node).has_dom_node() && !node_to_index.contains_key(node))
        .collect();

    let mut empty_inline_positions = HashMap::<Node, (usize, CssPixels, CssPixels)>::default();
    if !without_fragments.is_empty() {
        for (line_index, line) in context.line_data().line_boxes.iter().enumerate() {
            for marker in &line.static_position_markers {
                let mut ancestor = context.nearest_fragmented_inline_ancestor(marker.box_);
                while !ancestor.is_invalid() {
                    if !node_to_index.contains_key(&ancestor) {
                        empty_inline_positions.entry(ancestor).or_insert((
                            line_index,
                            marker.inline_offset,
                            marker.block_offset,
                        ));
                    }
                    ancestor = context.nearest_fragmented_inline_ancestor(ancestor);
                }
            }
        }
    }

    let mut staged = Vec::<StagedPiece>::new();
    // Visual collection can encounter inline siblings out of tree order. Keep their paint order in tree order.
    let inline_tree_order: HashMap<Node, usize> = if has_reordered_lines {
        context
            .fragmented_inlines_in_pre_order
            .iter()
            .copied()
            .enumerate()
            .map(|(index, node)| (node, index))
            .collect()
    } else {
        HashMap::default()
    };
    let mut deepest_first: Vec<_> = (0..per_nodes.len()).collect();
    deepest_first.sort_by(|left, right| {
        per_nodes[*right]
            .depth
            .cmp(&per_nodes[*left].depth)
            .then_with(|| left.cmp(right))
    });

    for node_index in deepest_first {
        let (node, parent_index, depth, first_line_with_content, last_line_with_content, lines) = {
            let per_node = &mut per_nodes[node_index];
            (
                per_node.node,
                per_node.parent_index,
                per_node.depth,
                per_node.first_line_with_content,
                per_node.last_line_with_content,
                std::mem::take(&mut per_node.lines),
            )
        };
        let sides = context.sides_of_entered_inline_box(node);
        let style = context.style(node);
        let trimmed_edges = trimmed_content_edges(style);
        let discovery_index = inline_tree_order.get(&node).copied().unwrap_or(node_index);
        let reversed = context.facts(node).inline_axis_is_reverse();
        let (
            border_padding_low,
            border_padding_high,
            border_padding_block_low,
            border_padding_block_high,
            margin_low,
            margin_high,
        ) = (
            sides.border_box_left(false),
            sides.border_box_right(false),
            sides.border_box_top(false),
            sides.border_box_bottom(false),
            sides.margin_left,
            sides.margin_right,
        );

        let node_is_inline_containing_block = collect_inline_containing_block_rects
            && context
                .run
                .fragments
                .is_some_and(|fragments| fragments.any_pending_abspos_names_inline_containing_block(node));
        let mut corners = FirstAndLastContentLineCorners::default();
        let mut first_corner_line = None;
        let mut last_corner_line = None;
        // NB: Lines that hold only a block-level box inside the inline box don't count as its first or last line. They
        //     stand in for it only where it has no other lines.
        let mut corners_from_block_lines = FirstAndLastContentLineCorners::default();

        // NB: A box with content on some line, in this fragment or another, has its edges where that content is, so
        //     only an empty box is on the line that holds its strut alone, for its background, borders, and outline
        //     to be painted there and its border box to be hit there. Elsewhere, such a line holds a placeholder piece.
        let holds_content = lines.iter().any(|line| line.first_fragment_index.is_some())
            || context.inline_boxes_continued_from_previous_fragment.contains(&node)
            || context.inline_boxes_continued_in_next_fragment.borrow().contains(&node);
        let mut previous_line = None;
        let mut lines = lines.into_iter().peekable();
        while let Some(mut line) = lines.next() {
            let first_piece_on_line = previous_line != Some(line.line_index);
            let last_piece_on_line = lines.peek().is_none_or(|next| next.line_index != line.line_index);
            previous_line = Some(line.line_index);
            let inline_box_anchor = || {
                let line_data = context.line_data();
                let line_box = &line_data.line_boxes[line.line_index];
                line_box.inline_box_baseline(node).map_or(
                    (line_box.block_start + line_box.baseline, CssPixels::default()),
                    |entry| (entry.baseline, entry.accumulated_vertical_shift),
                )
            };
            let Some((contributions_inline_start, contributions_inline_end)) = line.contributions_inline_range else {
                if let Some((position, extent)) = line.interrupting_block {
                    if node_is_inline_containing_block {
                        corners_from_block_lines.first.get_or_insert(extent);
                        corners_from_block_lines.last = Some(extent);
                    }
                    let (inline_box_baseline, inline_box_vertical_shift) = inline_box_anchor();
                    staged.push(StagedPiece {
                        piece: InlineBoxPieceData {
                            node,
                            first_fragment_index: line.first_fragment_index.unwrap_or(0),
                            fragment_count: line.fragment_count,
                            sparse_fragment_ranges: None,
                            line_index: line.line_index as u32,
                            border_box_rect: FfiCssPixelRect {
                                x: position.0,
                                y: position.1,
                                ..Default::default()
                            },
                            relpos_delta: FfiCssPixelPoint::default(),
                            baseline: inline_box_baseline,
                            accumulated_vertical_shift: inline_box_vertical_shift,
                            present_edges: edge_bits(true, true),
                            is_geometry_only_placeholder: true,
                        },
                        depth,
                        discovery_index,
                    });
                }
                continue;
            };
            let first = first_line_with_content == Some(line.line_index)
                && !context.inline_boxes_continued_from_previous_fragment.contains(&node);
            let last = last_line_with_content == Some(line.line_index)
                && !context.inline_boxes_continued_in_next_fragment.borrow().contains(&node);
            let has_low_edge = first_piece_on_line && if reversed { last } else { first };
            let has_high_edge = last_piece_on_line && if reversed { first } else { last };
            let (inline_box_baseline, inline_box_vertical_shift) = inline_box_anchor();
            let (content_block_start, content_block_length) = if let Some((over, under)) = trimmed_edges {
                (inline_box_baseline - over, (over + under).max(CssPixels::default()))
            } else if let Some(block_start) = line.first_direct_fragment_block_start {
                (block_start, line.max_direct_fragment_block_length)
            } else {
                let height = line_builder::content_area_block_size(style);
                let baseline = line_builder::LineBuilder::baseline_for_style(style, height);
                (inline_box_baseline - baseline, height)
            };
            let (content_block_start, content_block_length) = match line.reading_block_range {
                Some((start, end)) => {
                    let block_start = content_block_start.min(start);
                    (
                        block_start,
                        (content_block_start + content_block_length).max(end) - block_start,
                    )
                }
                None => (content_block_start, content_block_length),
            };
            let border_inline_start = contributions_inline_start
                - if has_low_edge {
                    border_padding_low
                } else {
                    CssPixels::default()
                };
            let border_inline_end = contributions_inline_end
                + if has_high_edge {
                    border_padding_high
                } else {
                    CssPixels::default()
                };
            let border_block_start = content_block_start - border_padding_block_low;
            let border_block_length = content_block_length + border_padding_block_low + border_padding_block_high;
            // NB: A placeholder piece holds the content box of its inline box.
            let is_placeholder = line.is_strut && holds_content;
            let rect = if is_placeholder {
                FfiCssPixelRect {
                    x: contributions_inline_start,
                    y: content_block_start,
                    width: CssPixels::default(),
                    height: content_block_length,
                }
            } else {
                FfiCssPixelRect {
                    x: border_inline_start,
                    y: border_block_start,
                    width: border_inline_end - border_inline_start,
                    height: border_block_length,
                }
            };
            staged.push(StagedPiece {
                piece: InlineBoxPieceData {
                    node,
                    first_fragment_index: line.first_fragment_index.unwrap_or(0),
                    fragment_count: line.fragment_count,
                    sparse_fragment_ranges: line.sparse_fragment_ranges(),
                    line_index: line.line_index as u32,
                    border_box_rect: rect,
                    relpos_delta: FfiCssPixelPoint::default(),
                    baseline: inline_box_baseline,
                    accumulated_vertical_shift: inline_box_vertical_shift,
                    present_edges: edge_bits(has_low_edge, has_high_edge),
                    is_geometry_only_placeholder: is_placeholder,
                },
                depth,
                discovery_index,
            });
            if node_is_inline_containing_block {
                let block_start = if mirrors_line {
                    context.line_data().line_boxes[line.line_index]
                        .mirrored_block_offset(border_block_start, border_block_length)
                } else {
                    border_block_start
                };
                let source = CandidateLineCorners {
                    inline_start: border_inline_start,
                    inline_end: border_inline_end,
                    block_start,
                    block_end: block_start + border_block_length,
                };
                let first_line = *first_corner_line.get_or_insert(line.line_index);
                if line.line_index == first_line {
                    corners.first.get_or_insert(source).unite(source);
                }
                if last_corner_line == Some(line.line_index) {
                    corners.last.as_mut().unwrap().unite(source);
                } else {
                    last_corner_line = Some(line.line_index);
                    corners.last = Some(source);
                }
            }
            if let Some(parent_index) = parent_index {
                let parent_line = piece_for_child(&mut per_nodes[parent_index], &line, node);
                note_contribution(
                    parent_line,
                    border_inline_start - if has_low_edge { margin_low } else { CssPixels::default() },
                    border_inline_end
                        + if has_high_edge {
                            margin_high
                        } else {
                            CssPixels::default()
                        },
                );
                if parent_line.ruby_reading == Some(node) {
                    let (start, end) = (border_block_start, border_block_start + border_block_length);
                    parent_line.reading_block_range = Some(
                        parent_line
                            .reading_block_range
                            .map_or((start, end), |(first, last)| (first.min(start), last.max(end))),
                    );
                }
            }
        }

        if corners.first.is_none() {
            corners = corners_from_block_lines;
        }
        if node_is_inline_containing_block
            && let Some(rect) = padding_box_rect_spanning_first_and_last_content_lines(
                &corners,
                &sides,
                reversed,
                container_inline_axis_is_reverse,
            )
        {
            inline_containing_block_rect_candidates.push(InlineContainingBlockRectCandidate {
                inline_containing_block: node,
                rect,
            });
        }
    }

    for (index, node) in without_fragments.into_iter().enumerate() {
        assert!(
            context.entered_inline_box(node).is_some(),
            "a fragmented inline without fragments is an inline box the context entered"
        );
        let style = context.style(node);
        let mut placeholder_rect = FfiCssPixelRect {
            height: style.line_height(),
            ..Default::default()
        };
        let mut placeholder_line_index = 0;
        if let Some(&(line_index, inline_offset, block_offset)) = empty_inline_positions.get(&node) {
            // An inline with only out-of-flow content still occupies its position on the line. Its child's marker
            // retains that position even though the inline has no in-flow fragment to supply its containing block.
            let data = context.line_data();
            let line = &data.line_boxes[line_index];
            placeholder_line_index = line_index as u32;
            placeholder_rect.x = inline_offset;
            if line.is_empty() {
                placeholder_rect.y = block_offset;
                placeholder_rect.height = CssPixels::default();
            } else if let Some((over, under)) = trimmed_content_edges(style) {
                placeholder_rect.y = line.block_start + line.baseline - over;
                placeholder_rect.height = (over + under).max(CssPixels::default());
            } else {
                placeholder_rect.height = line_builder::content_area_block_size(style);
                placeholder_rect.y = line.block_start + line.baseline
                    - line_builder::LineBuilder::baseline_for_style(style, placeholder_rect.height);
            }
        }
        if collect_inline_containing_block_rects
            && context
                .run
                .fragments
                .is_some_and(|fragments| fragments.any_pending_abspos_names_inline_containing_block(node))
        {
            inline_containing_block_rect_candidates.push(InlineContainingBlockRectCandidate {
                inline_containing_block: node,
                rect: CssPixelRect {
                    x: placeholder_rect.x,
                    y: placeholder_rect.y,
                    width: placeholder_rect.width,
                    height: placeholder_rect.height,
                },
            });
        }
        staged.push(StagedPiece {
            piece: InlineBoxPieceData {
                node,
                first_fragment_index: 0,
                fragment_count: 0,
                sparse_fragment_ranges: None,
                line_index: placeholder_line_index,
                border_box_rect: placeholder_rect,
                relpos_delta: FfiCssPixelPoint::default(),
                baseline: CssPixels::default(),
                accumulated_vertical_shift: CssPixels::default(),
                present_edges: edge_bits(true, true),
                is_geometry_only_placeholder: true,
            },
            depth: nesting_depth(context, node),
            discovery_index: per_nodes.len() + index,
        });
    }
    sort_for_emission(&mut staged);
    let pieces = staged.into_iter().map(|staged| staged.piece).collect();
    (pieces, inline_containing_block_rect_candidates)
}

fn padding_box_rect_spanning_first_and_last_content_lines(
    corners: &FirstAndLastContentLineCorners,
    sides: &used_values::RootInputCells,
    inline_axis_is_reverse: bool,
    container_inline_axis_is_reverse: bool,
) -> Option<CssPixelRect> {
    let first = corners.first?;
    let last = corners.last?;

    let (border_inline_low, border_inline_high, border_block_low, border_block_high) = (
        sides.border_left,
        sides.border_right,
        sides.border_top,
        sides.border_bottom,
    );
    let direction_matches = inline_axis_is_reverse == container_inline_axis_is_reverse;
    let (contracted_inline_low, contracted_inline_high) = if direction_matches {
        (border_inline_low, border_inline_high)
    } else {
        Default::default()
    };

    let block_start = first.block_start + border_block_low;
    let block_size = (last.block_end - border_block_high - block_start).max(CssPixels::default());
    let (inline_low, inline_size) = if !container_inline_axis_is_reverse {
        let start = first.inline_start + contracted_inline_low;
        let end = last.inline_end - contracted_inline_high;
        (start, (end - start).max(CssPixels::default()))
    } else {
        let start = first.inline_end - contracted_inline_high;
        let end = last.inline_start + contracted_inline_low;
        let size = (start - end).max(CssPixels::default());
        (start - size, size)
    };
    Some(CssPixelRect {
        x: inline_low,
        y: block_start,
        width: inline_size,
        height: block_size,
    })
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct InlineAncestorChainRelativeOffset {
    pub(crate) offset_x: crate::layout::CssPixels,
    pub(crate) offset_y: crate::layout::CssPixels,
    pub(crate) found_fragmented_inline_node: bool,
}

/// Accumulates relative-position insets from a chain of inline-flow
/// ancestors, starting at first_ancestor and walking up until stop_at or
/// the first ancestor that is not inline-flow. `used_insets_of` gives the
/// used insets of a relatively positioned ancestor in the chain.
pub(crate) fn accumulated_relative_insets_from_inline_ancestor_chain(
    pass: &LayoutPass<'_>,
    first_ancestor: Node,
    stop_at: Node,
    used_insets_of: impl Fn(Node) -> run_state::UsedInsets,
) -> InlineAncestorChainRelativeOffset {
    let mut result = InlineAncestorChainRelativeOffset::default();
    let mut ancestor = first_ancestor;
    while !ancestor.is_invalid() && ancestor != stop_at {
        let facts = NodeFacts::new(pass, ancestor);
        if !facts.has_box_model_metrics() {
            break;
        }
        let display = facts.display();
        if !display.is_inline_outside() || !display.is_flow_inside() {
            break;
        }
        result.found_fragmented_inline_node |= facts.is_fragmented_inline();
        if facts.is_relatively_positioned() {
            // A relatively positioned inline-flow ancestor reachable from a
            // committed fragment or piece was entered by its inline
            // formatting context this pass, which resolved its insets.
            let insets = used_insets_of(ancestor);
            result.offset_x += insets.left;
            result.offset_y += insets.top;
        }
        ancestor = pass.parent(ancestor);
    }
    result
}

enum LineLimit {
    Fragmentainer(FragmentainerLineLimit),
    ClampProbe(usize),
    FirstFormattedLine,
}

impl LineLimit {
    fn is_reached(&mut self, context: &InlineFormattingContext<'_>) -> bool {
        match self {
            Self::Fragmentainer(limit) => limit.is_reached(context),
            Self::FirstFormattedLine => {
                let data = context.line_data();
                let finished = data.line_boxes.len().saturating_sub(1);
                data.line_boxes[..finished]
                    .iter()
                    .any(|line| line.counts_toward_widows_and_orphans())
            }
            Self::ClampProbe(limit) => {
                let data = context.line_data();
                let lines = &data.line_boxes;
                // A terminal forced break can leave an unused line box after the last content line.
                lines.len().saturating_sub(1) > *limit
                    || (lines.len() > *limit
                        && lines.last().is_some_and(|line| line.counts_toward_widows_and_orphans()))
            }
        }
    }

    fn clamp_probe_is_past_budget(&self, context: &InlineFormattingContext<'_>) -> bool {
        matches!(self, Self::ClampProbe(limit) if context.line_data().line_boxes.len() > *limit)
    }

    fn first_formatted_line_is_finished(limit: &mut Option<Self>, context: &InlineFormattingContext<'_>) -> bool {
        limit
            .as_mut()
            .is_some_and(|limit| matches!(limit, Self::FirstFormattedLine) && limit.is_reached(context))
    }
}

struct FragmentainerLineLimit {
    block_size: CssPixels,
    widows: usize,
    checked_line_count: usize,
    lines_past_end: usize,
    minimum_line_block_size: Option<CssPixels>,
}

impl FragmentainerLineLimit {
    fn is_reached(&mut self, context: &InlineFormattingContext<'_>) -> bool {
        let data = context.line_data();
        let finished_line_count = data.line_boxes.len().saturating_sub(1);
        if finished_line_count <= self.checked_line_count {
            return false;
        }
        let root_block_offset = context.content_box_position_in_bfc_root().y;
        for line in data.line_boxes[self.checked_line_count..finished_line_count]
            .iter()
            .filter(|line| line.counts_toward_widows_and_orphans())
        {
            let line_block_size = line.block_end - line.block_start;
            self.minimum_line_block_size = Some(
                self.minimum_line_block_size
                    .map_or(line_block_size, |minimum| minimum.min(line_block_size)),
            );
            let trim = if context.fragment_trim_sides.end || context.trims_column_end_at_line_break {
                line.text_box_trim_end().unwrap_or_default()
            } else {
                CssPixels::default()
            };
            if root_block_offset + line.block_end - trim > self.block_size {
                self.lines_past_end += 1;
            }
        }
        self.checked_line_count = finished_line_count;
        let lines_per_fragmentainer = self
            .minimum_line_block_size
            .filter(|minimum| *minimum > CssPixels::default())
            .map_or(usize::MAX, |minimum| {
                (self.block_size.to_double() / minimum.to_double()) as usize + 1
            });
        self.lines_past_end > self.widows.min(lines_per_fragmentainer)
    }
}

pub(crate) struct InlineFormattingContext<'context> {
    pub(crate) run: &'context FormattingContextRun<'context>,
    pub(crate) containing_block: Node,
    /// The containing block, with the cells its lines are laid out against.
    block_container: block_formatting_context::BlockContainer,
    pub(crate) input: LayoutInput,
    containing_block_position_in_bfc_root: FfiCssPixelPoint,
    pub(crate) pass: LayoutPass<'context>,
    pub(crate) parent: &'context block_formatting_context::BlockFormattingContext<'context>,
    /// The lines this context lays out, which it hands back once they are laid out.
    line_data: RefCell<used_values::LineData>,
    pub(crate) fragmented_inlines_in_pre_order: Vec<Node>,
    pub(crate) current_line_start: Cell<fragmentation::LinePosition>,
    pub(crate) atomic_items_are_right_to_left: bool,
    pub(super) bidi_paragraphs: std::sync::Arc<[bidi::Paragraph]>,
    inline_boxes_continued_from_previous_fragment: Vec<Node>,
    inline_boxes_continued_in_next_fragment: RefCell<Vec<Node>>,
    block_axis_float_clearance: Cell<CssPixels>,
    /// What the layout of each atomic inline hands its placement, which places it once its line is final.
    atomic_inline_fragment_arrivals: RefCell<HashMap<Node, fragment_tree::RunRootFragment>>,
    /// What placing each atomic inline this context laid out takes.
    placed_atomic_inlines: RefCell<HashMap<Node, formatting_context::PlacedChild>>,
    /// The break token of the containing block, once the fragmentainer stops before one of its lines.
    fragmentainer_stop_token: RefCell<Option<std::rc::Rc<fragmentation::BlockBreakToken>>>,
    interrupting_child_to_resume: RefCell<Option<std::rc::Rc<fragmentation::BlockBreakToken>>>,
    lines_are_unbreakable: Cell<bool>,
    fragments_lines: Cell<bool>,
    positioned_floats: RefCell<Vec<(usize, block_formatting_context::PositionedFloat)>>,
    floats_pending_start_trim: RefCell<
        Vec<(
            block_formatting_context::PositionedFloat,
            run_state::FragmentFactsDecidedByParent,
        )>,
    >,
    deferred_float_items: RefCell<Vec<(usize, Node)>>,
    /// Whether margins collapse through each block-level box this context interrupted its lines for, as the layout of
    /// the box found.
    margins_collapse_through_interrupting_blocks: RefCell<HashMap<Node, bool>>,
    /// Each inline box this context entered, as it resolved the box on entering it.
    entered_inline_boxes: RefCell<HashMap<Node, EnteredInlineBox>>,
    /// The used insets of each float this context laid out among its lines, as the float's layout resolved them.
    used_insets_of_floats: RefCell<HashMap<Node, run_state::UsedInsets>>,
    /// The floats among the lines laid out ahead of them, to balance the lines.
    floats_laid_out_ahead_of_lines: RefCell<HashMap<Node, block_formatting_context::FloatLaidOutAheadOfItsPosition>>,
    text_box_trim_sides: TextBoxTrimSides,
    fragment_trim_sides: TextBoxTrimSides,
    trims_column_end_at_line_break: bool,
    ends_column_at_line_break: Cell<bool>,
    line_root_has_continuation: Cell<bool>,
}

/// Whether text-box-trim trims the block-start side of the first formatted line of an inline formatting context, and
/// the block-end side of its last.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TextBoxTrimSides {
    pub(crate) start: bool,
    pub(crate) end: bool,
}

#[derive(Clone, Copy)]
pub(super) enum TextBoxTrimQuery {
    Start,
    End,
    HoldsLine,
}

pub(super) type TextBoxTrimMemo = crate::fast_hash::FastMap<Node, [Option<bool>; 3]>;

impl TextBoxTrimSides {
    fn of_style(style: StyleValues<'_>) -> Self {
        use crate::css::css_enums::text_box_trim;

        let trim = style.text_box_trim();
        Self {
            start: matches!(trim, text_box_trim::TRIM_START | text_box_trim::TRIM_BOTH),
            end: matches!(trim, text_box_trim::TRIM_END | text_box_trim::TRIM_BOTH),
        }
    }

    pub(crate) fn of_block_container(pass: &LayoutPass<'_>, block_container: Node) -> Self {
        use crate::css::css_enums::writing_mode;

        let style = StyleValues::for_node(pass, block_container);
        match style.writing_mode() {
            writing_mode::VERTICAL_LR | writing_mode::VERTICAL_RL => {
                return Self::of_style(style);
            }
            writing_mode::HORIZONTAL_TB => {}
            _ => return Self::default(),
        }
        let mut memo = pass.text_box_trim_memo();
        // NB: The arena follows trim through block boxes so a change can invalidate reused lines; the walk here
        //     also follows it through inline boxes.
        let sides = pass.arena().text_box_trim_sides(block_container).unwrap_or_default();
        Self {
            start: sides.start || text_box_trim_reaches_lines_of(pass, block_container, true, memo.as_deref_mut()),
            end: sides.end || text_box_trim_reaches_lines_of(pass, block_container, false, memo.as_deref_mut()),
        }
    }
}

// https://drafts.csswg.org/css-inline-3/#text-box-trim
fn text_box_trim_reaches_lines_of(
    pass: &LayoutPass<'_>,
    block_container: Node,
    at_start: bool,
    mut memo: Option<&mut TextBoxTrimMemo>,
) -> bool {
    use crate::css::css_enums::text_box_trim;

    let trims_side = if at_start {
        text_box_trim::TRIM_START
    } else {
        text_box_trim::TRIM_END
    };
    let query = if at_start {
        TextBoxTrimQuery::Start
    } else {
        TextBoxTrimQuery::End
    } as usize;
    let mut node = block_container;
    let mut visited = smallvec::SmallVec::<[Node; 8]>::new();
    let reaches = 'ancestors: loop {
        if let Some(memo) = memo.as_deref() {
            if let Some(reaches) = memo.get(&node).and_then(|entry| entry[query]) {
                break reaches;
            }
            visited.push(node);
        }
        let facts = NodeFacts::new(pass, node);
        let is_inline = facts.is_fragmented_inline();
        let style = StyleValues::for_node(pass, node);
        if is_inline {
            if !facts.is_in_flow() || inline_edge_holds_line(&facts, style, at_start) {
                break false;
            }
        } else {
            let trim = style.text_box_trim();
            if trim == text_box_trim::TRIM_BOTH || trim == trims_side {
                break true;
            }
            // "If there is no such line, or if there is intervening non-zero padding or borders, there is no effect."
            // NB: A percentage counts as non-zero padding.
            let (border, padding) = if at_start {
                (style.border_top_width(), style.padding_top())
            } else {
                (style.border_bottom_width(), style.padding_bottom())
            };
            if border != CssPixels::default()
                || padding.contains_percentage()
                || padding.to_px(CssPixels::default()) != CssPixels::default()
            {
                break false;
            }
            // NB: An inline-level block container's lines are inside its parent's line, not its parent's first or last.
            if !facts.is_in_flow() || !facts.display().is_block_outside() {
                break false;
            }
        }
        let parent = pass.parent(node);
        if parent.is_invalid() {
            break false;
        }
        let parent_facts = NodeFacts::new(pass, parent);
        let parent_is_inline = parent_facts.is_fragmented_inline();
        if parent_is_inline && !is_inline && !facts.is_inline_flow_interrupting_block() {
            break false;
        }
        // NB: Like ::first-line, text-box-trim does not propagate through flex, grid, or table formatting contexts.
        let parent_display = parent_facts.display();
        if !parent_display.is_flow_inside() && !parent_display.is_flow_root_inside() {
            break false;
        }
        let toward_edge = |node| {
            if at_start {
                pass.previous_sibling(node)
            } else {
                pass.next_sibling(node)
            }
        };
        let mut sibling = toward_edge(node);
        while !sibling.is_invalid() {
            let blocks_trim = if is_inline || parent_is_inline {
                inline_flow_sibling_holds_line(pass, sibling, memo.as_deref_mut())
            } else {
                let facts = NodeFacts::new(pass, sibling);
                // A line with just static position markers is still the first line.
                (!facts.is_text_node() && !facts.is_list_item_marker_box() && facts.is_in_flow())
                    || (at_start
                        && node_facts::node_is_leading_static_position_marker(
                            pass.node_data(parent),
                            pass.computed_values_view_if_styled(sibling),
                        ))
            };
            if blocks_trim {
                break 'ancestors false;
            }
            sibling = toward_edge(sibling);
        }
        node = parent;
    };
    if let Some(memo) = memo {
        for node in visited {
            memo.entry(node).or_default()[query] = Some(reaches);
        }
    }
    reaches
}

fn inline_edge_holds_line(facts: &NodeFacts<'_>, style: StyleValues<'_>, at_start: bool) -> bool {
    let (margin, border, padding) = if at_start != facts.inline_axis_is_reverse() {
        (style.margin_left(), style.border_left_width(), style.padding_left())
    } else {
        (style.margin_right(), style.border_right_width(), style.padding_right())
    };
    let zero = CssPixels::default();
    let depends_on_basis = |value: &ComputedLengthPercentageOrAuto| {
        value.contains_percentage() && value.inline_length_percentage() != Some(InlineLengthPercentage::Percentage(0.0))
    };
    border != zero
        || depends_on_basis(margin)
        || margin.to_px(zero) != zero
        || matches!(padding, style_values::PaddingValue::FromStyle(value, _) if depends_on_basis(value))
        || padding.to_px(zero) != zero
}

fn inline_flow_sibling_holds_line(pass: &LayoutPass<'_>, root: Node, mut memo: Option<&mut TextBoxTrimMemo>) -> bool {
    let query = TextBoxTrimQuery::HoldsLine as usize;
    let mut node = root;
    'visit: loop {
        let Some(holds_line) = inline_flow_line_presence(pass, node, memo.as_deref()) else {
            node = pass.first_child(node);
            continue;
        };
        while node != root {
            if !holds_line {
                let sibling = pass.next_sibling(node);
                if !sibling.is_invalid() {
                    node = sibling;
                    continue 'visit;
                }
            }
            node = pass.parent(node);
            if let Some(memo) = &mut memo {
                memo.entry(node).or_default()[query] = Some(holds_line);
            }
        }
        return holds_line;
    }
}

fn inline_flow_line_presence(pass: &LayoutPass<'_>, node: Node, memo: Option<&TextBoxTrimMemo>) -> Option<bool> {
    use crate::css::css_enums::white_space_collapse;

    let facts = NodeFacts::new(pass, node);
    if !facts.is_in_flow() || facts.is_list_item_marker_box() {
        return Some(false);
    }
    if facts.is_text_node() {
        let collapse = StyleValues::for_node(pass, pass.parent(node)).white_space_collapse();
        return Some(pass.text_content(node).text.iter().any(|&unit| match collapse {
            white_space_collapse::COLLAPSE => !line_box_fragment::is_ascii_space(unit),
            white_space_collapse::PRESERVE_BREAKS => unit == 0x0a || !line_box_fragment::is_ascii_space(unit),
            _ => true,
        }));
    }
    if !facts.is_fragmented_inline() {
        return Some(facts.is_box() || facts.is_break_node());
    }
    let query = TextBoxTrimQuery::HoldsLine as usize;
    if let Some(holds_line) = memo.and_then(|memo| memo.get(&node)).and_then(|entry| entry[query]) {
        return Some(holds_line);
    }
    let style = StyleValues::for_node(pass, node);
    if inline_edge_holds_line(&facts, style, true) || inline_edge_holds_line(&facts, style, false) {
        return Some(true);
    }
    pass.first_child(node).is_invalid().then_some(false)
}

/// What an inline formatting context resolved of an inline box on entering it.
#[derive(Clone, Copy)]
struct EnteredInlineBox {
    /// The sizes and box sides of the box.
    sides: used_values::RootInputCells,
    /// What the insets of the box resolved to.
    insets: abspos_engine::InFlowBoxInsets,
}

impl<'context> InlineFormattingContext<'context> {
    pub(crate) fn new_with_rust_parent(
        run: &'context FormattingContextRun<'context>,
        block_container: block_formatting_context::BlockContainer,
        input: LayoutInput,
        containing_block_position_in_bfc_root: FfiCssPixelPoint,
        pass: LayoutPass<'context>,
        parent: &'context block_formatting_context::BlockFormattingContext<'context>,
    ) -> Self {
        let text_box_trim_sides = TextBoxTrimSides::of_block_container(&pass, block_container.node);
        Self {
            run,
            containing_block: block_container.node,
            block_container,
            input,
            containing_block_position_in_bfc_root,
            pass,
            parent,
            line_data: RefCell::new(used_values::LineData::default()),
            fragmented_inlines_in_pre_order: Vec::new(),
            current_line_start: Cell::new(fragmentation::LinePosition::default()),
            atomic_items_are_right_to_left: false,
            bidi_paragraphs: Default::default(),
            inline_boxes_continued_from_previous_fragment: Vec::new(),
            inline_boxes_continued_in_next_fragment: RefCell::new(Vec::new()),
            block_axis_float_clearance: Cell::new(CssPixels::default()),
            atomic_inline_fragment_arrivals: RefCell::new(HashMap::default()),
            placed_atomic_inlines: RefCell::new(HashMap::default()),
            fragmentainer_stop_token: RefCell::new(None),
            interrupting_child_to_resume: RefCell::new(None),
            lines_are_unbreakable: Cell::new(false),
            fragments_lines: Cell::new(false),
            positioned_floats: RefCell::new(Vec::new()),
            floats_pending_start_trim: RefCell::new(Vec::new()),
            deferred_float_items: RefCell::new(Vec::new()),
            margins_collapse_through_interrupting_blocks: RefCell::new(HashMap::default()),
            entered_inline_boxes: RefCell::new(HashMap::default()),
            used_insets_of_floats: RefCell::new(HashMap::default()),
            floats_laid_out_ahead_of_lines: RefCell::new(HashMap::default()),
            text_box_trim_sides,
            fragment_trim_sides: TextBoxTrimSides::default(),
            trims_column_end_at_line_break: false,
            ends_column_at_line_break: Cell::new(false),
            line_root_has_continuation: Cell::new(false),
        }
    }

    pub(crate) fn text_box_trim_sides(&self) -> TextBoxTrimSides {
        self.text_box_trim_sides
    }

    pub(super) fn trims_fragment_start(&self) -> bool {
        self.fragment_trim_sides.start
    }

    pub(super) fn measures_line_end_trim(&self) -> bool {
        self.text_box_trim_sides.end || self.trims_column_end_at_line_break
    }

    fn can_trim_column_end_at_line_break(&self) -> bool {
        let root = self.run.box_;
        let column_style = self.style(root);
        if root == self.containing_block
            || !self.facts(root).lays_out_in_columns()
            || self.block_container.has_cloned_block_end_decoration_in_column
            || column_style.writing_mode() != crate::css::css_enums::writing_mode::HORIZONTAL_TB
            || !TextBoxTrimSides::of_style(column_style).end
        {
            return false;
        }
        let mut node = self.containing_block;
        while node != root {
            if node.is_invalid() || TextBoxTrimSides::of_style(self.style(node)).end {
                return false;
            }
            node = self.pass.parent(node);
        }
        true
    }

    fn trims_start_of_resumed_column(&self, fragmentation: &fragmentation::LineRootFragmentation) -> bool {
        let root = self.run.box_;
        if fragmentation.resume.is_none()
            || fragmentation.fragmentainer_had_content
            || root == self.containing_block
            || !self.facts(root).lays_out_in_columns()
            || self.block_container.has_cloned_block_start_decoration_in_column
        {
            return false;
        }
        let column_style = self.style(root);
        if column_style.writing_mode() != crate::css::css_enums::writing_mode::HORIZONTAL_TB
            || !TextBoxTrimSides::of_style(column_style).start
        {
            return false;
        }

        let mut node = self.containing_block;
        while node != root {
            if node.is_invalid() {
                return false;
            }
            if TextBoxTrimSides::of_style(self.style(node)).start
                && let Some(style) = self.facts(node).computed_values_view_if_styled()
            {
                return style.misc_layout().box_decoration_break == crate::css::css_enums::box_decoration_break::CLONE;
            }
            node = self.pass.parent(node);
        }
        true
    }

    // https://drafts.csswg.org/css-inline-3/#text-box-trim
    // "trim the block-end side of the last formatted line to the specified metric of its root inline box."
    fn last_formatted_line_end_trim(&self, lines: &[line_box::LineBoxData]) -> Option<(usize, CssPixels)> {
        let last_formatted_line = lines.iter().rposition(|line| line.counts_toward_widows_and_orphans())?;
        if lines[last_formatted_line..]
            .iter()
            .any(|line| line.block_level_box.is_some())
        {
            return None;
        }
        Some((last_formatted_line, lines[last_formatted_line].text_box_trim_end()?))
    }

    pub(super) fn trailing_float_end_trim(&self) -> CssPixels {
        if !self.text_box_trim_sides.end {
            return CssPixels::default();
        }
        self.last_formatted_line_end_trim(&self.line_data().line_boxes)
            .map_or_else(CssPixels::default, |(_, trim)| trim)
    }

    pub(super) fn place_trimmed_start_floats(&self, shift: CssPixels) {
        for (mut positioned, fragment_facts) in self.floats_pending_start_trim.take() {
            let node = positioned.laid_out_float.node;
            positioned.shift_block_offset(shift);
            let (insets, _, _) =
                self.parent
                    .place_positioned_float(self.run, positioned, self.block_container, fragment_facts);
            self.used_insets_of_floats
                .borrow_mut()
                .insert(node, insets.used_insets.unwrap_or_default());
        }
    }

    fn trim_block_end_of_last_formatted_line(&mut self) {
        let end_trim = self.last_formatted_line_end_trim(&self.line_data().line_boxes);
        let Some((last_formatted_line, trim)) = end_trim else {
            return;
        };
        let lines = &mut self.line_data.get_mut().line_boxes;
        lines[last_formatted_line].block_length -= trim;
        lines[last_formatted_line].block_end -= trim;
        // Lines after the last formatted line hold nothing, so they move up with its block end.
        for line in &mut lines[last_formatted_line + 1..] {
            line.block_start -= trim;
            line.block_end -= trim;
            line.next_line_block_offset -= trim;
        }
    }

    fn keep_atomic_inline_fragment_arrival(
        &self,
        node: Node,
        fragment_arrival: Option<fragment_tree::RunRootFragment>,
    ) {
        let mut arrivals = self.atomic_inline_fragment_arrivals.borrow_mut();
        let previous = match fragment_arrival {
            Some(fragment_arrival) => arrivals.insert(node, fragment_arrival),
            None => arrivals.remove(&node),
        };
        debug_assert!(
            previous.is_none(),
            "an atomic inline is laid out once by a run before its placement"
        );
    }

    fn take_atomic_inline_fragment_arrival(&self, node: Node) -> Option<fragment_tree::RunRootFragment> {
        self.atomic_inline_fragment_arrivals.borrow_mut().remove(&node)
    }

    /// Keeps what placing `node`, an atomic inline this context laid out, takes. A box laid out again keeps what the
    /// context decided about it before.
    fn keep_placed_atomic_inline(&self, node: Node, mut placed_child: formatting_context::PlacedChild) {
        let mut placed_atomic_inlines = self.placed_atomic_inlines.borrow_mut();
        if let Some(previous) = placed_atomic_inlines.get(&node) {
            placed_child.facts_decided_by_parent = previous.facts_decided_by_parent;
        }
        placed_atomic_inlines.insert(node, placed_child);
    }

    fn update_placed_atomic_inline(
        &self,
        node: Node,
        update: impl FnOnce(formatting_context::PlacedChild) -> formatting_context::PlacedChild,
    ) {
        let mut placed_atomic_inlines = self.placed_atomic_inlines.borrow_mut();
        if let Some(placed_child) = placed_atomic_inlines.remove(&node) {
            placed_atomic_inlines.insert(node, update(placed_child));
        }
    }

    /// Whether this context laid out `node` as an atomic inline-level box.
    fn laid_out_atomic_inline(&self, node: Node) -> bool {
        self.placed_atomic_inlines.borrow().contains_key(&node)
    }

    #[track_caller]
    fn placed_atomic_inline(&self, node: Node) -> formatting_context::PlacedChild {
        self.placed_atomic_inlines
            .borrow()
            .get(&node)
            .cloned()
            .expect("an atomic inline is laid out before it is placed")
    }

    fn hide_placed_atomic_inline_for_line_clamp(&self, node: Node) {
        self.update_placed_atomic_inline(node, |mut placed_child| {
            placed_child
                .facts_decided_by_parent
                .fragment_facts
                .show
                .hide_after_clamp_point();
            placed_child
        });
    }

    fn discard_unplaced_atomic_inline(&self, node: Node) {
        let fragment_arrival = self.take_atomic_inline_fragment_arrival(node);
        if let Some(fragments) = self.run.fragments {
            fragments.discard_unplaced_subtree(node, fragment_arrival);
        }
    }

    pub(crate) fn block_axis_float_clearance(&self) -> CssPixels {
        self.block_axis_float_clearance.get()
    }

    pub(crate) fn set_block_axis_float_clearance(&self, clearance: CssPixels) {
        self.block_axis_float_clearance.set(clearance);
    }

    /// Hides an atomic inline that a line clamp or text-overflow left out of its line.
    fn hide_atomic_inline(&self, node: Node) {
        self.discard_unplaced_atomic_inline(node);
        self.hide_placed_atomic_inline_for_line_clamp(node);
    }

    #[inline]
    fn stops_at_line_clamp_point<'builder>(
        &'builder self,
        line_builder: &line_builder::LineBuilder<'builder, 'context>,
        state_at_clamp_point: &mut Option<LineBuildingState<'builder, 'context>>,
    ) -> bool {
        if !self.parent.line_clamp_reached() || line_builder.only_finds_line_breaks() || state_at_clamp_point.is_some()
        {
            return false;
        }
        if !self.parent.clamped_content_is_scrollable_overflow() || self.run.fragments.is_none() {
            return true;
        }
        *state_at_clamp_point = Some(self.state_at_line_clamp_point(line_builder));
        false
    }

    #[cold]
    fn state_at_line_clamp_point<'builder>(
        &'builder self,
        line_builder: &line_builder::LineBuilder<'builder, 'context>,
    ) -> LineBuildingState<'builder, 'context> {
        let data = self.line_data();
        let current_line_index = data
            .line_boxes
            .len()
            .checked_sub(1)
            .expect("a clamp point follows a line");
        LineBuildingState {
            line_builder: line_builder.clone(),
            current_line_index,
            current_line: data.line_boxes[current_line_index].clone(),
            floating_box_count: self.parent.floating_box_count(),
        }
    }

    pub(crate) fn prepare_line_for_line_clamp(
        &self,
        line_index: usize,
        has_immediate_continuation: bool,
        line_block_end: CssPixels,
    ) {
        let line_block_end_in_bfc_root = self.content_box_position_in_bfc_root().y + line_block_end;
        let mut line_data = self.line_data_mut();
        let line = &mut line_data.line_boxes[line_index];
        if self.parent.register_line_for_line_clamp(
            self.containing_block,
            line,
            has_immediate_continuation,
            line_block_end_in_bfc_root,
        ) && let Some(ellipsis_text) = self.block_ellipsis_text()
        {
            line.trim_trailing_whitespace();
            if self.text_overflow_applies() {
                apply_text_overflow_to_line(line, self);
            }
            apply_block_ellipsis(line, self, &ellipsis_text);
        }
    }

    fn block_ellipsis_text(&self) -> Option<Vec<u16>> {
        let text = match self.style(self.containing_block).block_ellipsis() {
            crate::css::style_value::StyleValueData::Keyword { keyword: code } if *code == keyword::NO_ELLIPSIS => {
                return None;
            }
            crate::css::style_value::StyleValueData::Keyword { keyword: code } if *code == keyword::AUTO => {
                vec![ELLIPSIS_CODE_POINT as u16]
            }
            crate::css::style_value::StyleValueData::String { string, .. } => {
                crate::css::serialize::with_fly_string_units(string, |units| match units {
                    crate::css::serialize::StringUnits::Ascii(bytes) => {
                        bytes.iter().map(|byte| u16::from(*byte)).collect()
                    }
                    crate::css::serialize::StringUnits::Utf16(code_units) => code_units.to_vec(),
                })
            }
            _ => unreachable!("computed block-ellipsis is no-ellipsis, auto, or a string"),
        };
        (!text.is_empty()).then_some(text)
    }

    #[inline]
    pub(crate) fn style(&self, node: Node) -> StyleValues<'context> {
        StyleValues::for_node(&self.pass, node)
    }

    #[inline]
    pub(crate) fn facts(&self, node: Node) -> NodeFacts<'_> {
        NodeFacts::new(&self.pass, node)
    }

    pub(crate) fn style_source(&self, node: Node) -> Node {
        if self.facts(node).is_text_node() {
            self.parent_node(node)
        } else {
            node
        }
    }

    pub(crate) fn line_data(&self) -> Ref<'_, used_values::LineData> {
        self.line_data.borrow()
    }

    pub(crate) fn line_data_mut(&self) -> RefMut<'_, used_values::LineData> {
        self.line_data.borrow_mut()
    }

    fn inline_size_of_block_container_holding_lines(&self) -> CssPixels {
        self.input
            .containing_block_constraints
            .percentage_basis_inline_size
            .expect("lines are laid out in a block container of definite inline size")
    }

    /// The sizes, box sides and baselines of `node`, a box this context lays out or one it keeps for a run of its own
    /// that has not laid it out yet.
    #[track_caller]
    /// Keeps the sizes and box sides `sides` and the used insets `insets` this context resolved for `node`, an inline
    /// box it entered.
    pub(crate) fn keep_entered_inline_box(
        &self,
        node: Node,
        sides: used_values::RootInputCells,
        insets: abspos_engine::InFlowBoxInsets,
    ) {
        self.entered_inline_boxes
            .borrow_mut()
            .insert(node, EnteredInlineBox { sides, insets });
    }

    fn entered_inline_box(&self, node: Node) -> Option<used_values::RootInputCells> {
        self.entered_inline_boxes
            .borrow()
            .get(&node)
            .map(|entered| entered.sides)
    }

    /// The sizes and box sides of `node`, an inline box this context entered.
    #[track_caller]
    pub(crate) fn sides_of_entered_inline_box(&self, node: Node) -> used_values::RootInputCells {
        self.entered_inline_box(node)
            .expect("the inline formatting context entered the inline box")
    }

    /// What placing `node`, an inline box this context entered, takes.
    #[track_caller]
    fn placed_entered_inline_box(&self, node: Node) -> formatting_context::PlacedChild {
        let entered = *self
            .entered_inline_boxes
            .borrow()
            .get(&node)
            .expect("the inline formatting context entered the inline box");
        formatting_context::PlacedChild::new(fragment_tree::FragmentGeometry {
            cells: entered.sides,
            line_data: None,
        })
        .with_in_flow_box_insets(entered.insets)
    }

    /// The relative-position insets of the inline boxes this context entered from `first_ancestor` up to its
    /// containing block, summed.
    fn relative_insets_of_inline_ancestors(&self, first_ancestor: Node) -> InlineAncestorChainRelativeOffset {
        let used_insets_of_entered_inline_box = |ancestor| {
            if let Some(entered) = self.entered_inline_boxes.borrow().get(&ancestor) {
                return entered.insets.used_insets.unwrap_or_default();
            }
            // NB: A floated inline node can hold inline content this context lays out among its lines, while its
            //     float's own layout resolves its insets.
            *self
                .used_insets_of_floats
                .borrow()
                .get(&ancestor)
                .expect("a relatively positioned inline ancestor in the chain is a box the context laid out")
        };
        accumulated_relative_insets_from_inline_ancestor_chain(
            &self.pass,
            first_ancestor,
            self.containing_block,
            used_insets_of_entered_inline_box,
        )
    }

    /// Starts holding `node`, an atomic inline-level box, which a run of its own lays out in the formatting context it
    /// establishes. Returns the cells the box starts out with.
    pub(crate) fn hold_atomic_inline(&self, node: Node) -> used_values::RootInputCells {
        let mut input = self.input.clone();
        self.parent
            .adjust_table_cell_child_input(node, &self.block_container, &mut input);
        used_values::cells_before_sizing(&self.pass, node, input.containing_block_constraints)
    }

    pub(crate) fn parent_node(&self, node: Node) -> Node {
        self.pass.parent(node)
    }

    pub(crate) fn first_child(&self, node: Node) -> Node {
        self.pass.first_child(node)
    }

    fn fragmented_inline_ancestors(&self, node: Node) -> Vec<Node> {
        let mut ancestors = Vec::new();
        let mut ancestor = self.inline_box_for_fragment(node);
        while !ancestor.is_invalid() {
            ancestors.push(ancestor);
            ancestor = self.nearest_fragmented_inline_ancestor(ancestor);
        }
        ancestors
    }

    fn fragmented_inline_ancestors_spanning(&self, before: Node, after: Node) -> Vec<Node> {
        let after_ancestors = self.fragmented_inline_ancestors(after);
        let mut ancestors = self.fragmented_inline_ancestors(before);
        ancestors.retain(|ancestor| after_ancestors.contains(ancestor));
        ancestors
    }

    pub(super) fn inline_box_for_fragment(&self, node: Node) -> Node {
        if !node.is_invalid() && self.facts(node).is_fragmented_inline() {
            node
        } else {
            self.nearest_fragmented_inline_ancestor(node)
        }
    }

    pub(crate) fn nearest_fragmented_inline_ancestor(&self, node: Node) -> Node {
        let mut ancestor = self.parent_node(node);
        while !ancestor.is_invalid() {
            // The containing block bounds this context's subtree even when it
            // is itself inline-outside with flow inside (an inline list-item
            // root): ancestors beyond it belong to the enclosing run.
            if ancestor == self.containing_block {
                break;
            }
            let display = self.style(ancestor).display();
            if !display.is_inline_outside() || !display.is_flow_inside() {
                break;
            }
            let facts = self.facts(ancestor);
            if facts.is_fragmented_inline() && !facts.is_floating_or_absolutely_positioned() {
                return ancestor;
            }
            ancestor = self.parent_node(ancestor);
        }
        NodeSlotId::INVALID
    }

    /// Resolves the insets of `node`, an in-flow box in this context's lines, and keeps them for the box.
    pub(crate) fn compute_inset(&self, node: Node) -> abspos_engine::InFlowBoxInsets {
        let block_container_cells = self.block_container.cells;
        abspos_engine::compute_inset_native(
            self.run,
            node,
            &block_container_cells,
            geometry::LogicalSize {
                inline_size: block_container_cells.content_inline_size,
                block_size: block_container_cells.content_block_size,
            },
            self.block_container.percentage_block_insets_have_definite_basis,
        )
    }

    pub(crate) fn parent_commit_pending_margin_before_inline_content(&self) -> CssPixels {
        self.parent.commit_pending_margin_before_inline_content()
    }

    fn content_box_position_in_bfc_root(&self) -> FfiCssPixelPoint {
        let position = self.containing_block_position_in_bfc_root;
        FfiCssPixelPoint {
            x: position.x,
            y: position.y
                + self
                    .parent
                    .block_offset_adjustment_from_pending_ancestor_block_start_margins(self.containing_block),
        }
    }

    fn containing_block_rect_for_float_intrusions(&self) -> FfiCssPixelRect {
        let content_box_position_in_bfc_root = self.content_box_position_in_bfc_root();
        FfiCssPixelRect {
            x: content_box_position_in_bfc_root.x,
            y: content_box_position_in_bfc_root.y,
            width: self.inline_size_of_block_container_holding_lines(),
            height: self.block_container.cells.content_block_size,
        }
    }

    pub(crate) fn intrusion_by_floats_into_containing_block(
        &self,
        block_start: CssPixels,
        block_end: CssPixels,
    ) -> SpaceUsedByFloats {
        self.parent.line_wrapping_intrusions(
            self.containing_block_rect_for_float_intrusions(),
            block_start,
            block_end,
        )
    }

    /// How far floats reach into the start side of a line between these block offsets. A line laid out in an
    /// indefinite inline size, as for an intrinsic size, has no floats beside it to measure.
    pub(crate) fn start_side_float_intrusion(
        &self,
        block_start: CssPixels,
        block_end: CssPixels,
        line_direction: u8,
    ) -> CssPixels {
        if !matches!(self.input.available_space.inline_size, AvailableSize::Definite(_)) {
            return CssPixels::default();
        }
        let intrusion = self.intrusion_by_floats_into_containing_block(block_start, block_end);
        if line_direction == direction::RTL {
            intrusion.right
        } else {
            intrusion.left
        }
    }

    pub(crate) fn leftmost_inline_offset_at(&self, block_offset: CssPixels, line_block_size: CssPixels) -> CssPixels {
        self.intrusion_by_floats_into_containing_block(block_offset, block_offset + line_block_size)
            .left
    }

    pub(super) fn commit_gradient_line_position(&self, offset: CssPixels, height: CssPixels) {
        let start = self.content_box_position_in_bfc_root().y + offset;
        self.parent.commit_gradient_line_position(start, start + height);
    }

    pub(crate) fn available_space_for_line(
        &self,
        block_offset: CssPixels,
        line_block_size: CssPixels,
    ) -> AvailableSize {
        let AvailableSize::Definite(width) = self.input.available_space.inline_size else {
            return self.input.available_space.inline_size;
        };
        self.intrusion_by_floats_into_containing_block(block_offset, block_offset + line_block_size)
            .space_left_in(width)
    }

    pub(crate) fn any_floats_intrude_in_block_range(&self, block_start: CssPixels, block_end: CssPixels) -> bool {
        self.intrusion_by_floats_into_containing_block(block_start, block_end)
            .intrudes()
    }

    pub(crate) fn next_line_wrap_band_block_start_after(
        &self,
        block_offset: CssPixels,
        require_shape_before: Option<CssPixels>,
    ) -> Option<CssPixels> {
        let containing_block_offset_in_root = self.content_box_position_in_bfc_root().y;
        let next = self.parent.next_line_wrap_band_block_start_after(
            containing_block_offset_in_root + block_offset,
            require_shape_before.map(|block_end| containing_block_offset_in_root + block_end),
        );
        next.map(|next| next - containing_block_offset_in_root)
    }

    pub(crate) fn line_wrap_offset_before_boundary(
        &self,
        current: CssPixels,
        boundary: CssPixels,
        height: CssPixels,
        width: CssPixels,
    ) -> Option<CssPixels> {
        let origin = self.content_box_position_in_bfc_root().y;
        let fits = |offset| {
            let available = self.available_space_for_line(offset, height);
            matches!(available, AvailableSize::Definite(size) if size > CssPixels::default() && size >= width)
        };
        let mut current_fits = None;
        let mut legacy = || {
            if !self
                .parent
                .curved_float_reaches_line(origin + current, origin + current + height)
            {
                return None;
            }
            let mut first = i64::from(current.raw_value());
            let mut last = i64::from(boundary.raw_value()) - 1;
            let fits_raw = |at| fits(CssPixels::from_raw(at as i32));
            if first >= last || *current_fits.get_or_insert_with(|| fits(current)) || !fits_raw(last) {
                return None;
            }
            while last - first > 1 {
                let middle = first.midpoint(last);
                if fits_raw(middle) {
                    last = middle;
                } else {
                    first = middle;
                }
            }
            Some(CssPixels::from_raw(last as i32))
        };
        let legacy = legacy();
        let AvailableSize::Definite(inline_size) = self.input.available_space.inline_size else {
            return legacy;
        };
        let unit = CssPixels::from_raw(1);
        let first = current + unit;
        let last = legacy.unwrap_or(boundary) - unit;
        let required = width.max(unit);
        if first > last
            || height <= CssPixels::default()
            || required > inline_size
            || current_fits.unwrap_or_else(|| fits(current))
        {
            return legacy;
        }
        self.parent
            .sweep_path_retry(
                self.containing_block_rect_for_float_intrusions(),
                [origin + first, origin + last],
                height,
                inline_size - required,
                |offset| fits(offset - origin),
            )
            .map(|offset| offset - origin)
            .or(legacy)
    }

    /// Lays out the contents of `node`, which starts out with the cells `cells`, and returns the baselines of its
    /// contents and the cells its layout left it with.
    fn layout_inside(
        &self,
        node: Node,
        available_space: AvailableSpace,
        cells: used_values::RootInputCells,
    ) -> (DerivedBaselines, used_values::RootInputCells) {
        let mut input = LayoutInput::new(
            available_space,
            self.input.containing_block_constraints,
            ParticipationInParentFormattingContext::AtomicInline,
        );
        self.parent
            .adjust_table_cell_child_input(node, &self.block_container, &mut input);
        let laid_out = formatting_context::layout_inside_child_with_input_cells(
            self.run,
            Some(self.parent),
            None,
            node,
            input,
            cells,
            self.parent.take_table_inline_layout_of(node),
            false,
            self.block_container.percentage_block_insets_have_definite_basis,
        );
        self.accept_laid_out_atomic_inline(node, laid_out)
    }

    fn atomic_inline_run_request(&self, node: Node) -> (used_values::RootInputCells, LayoutInput) {
        let mut input = LayoutInput::new(
            self.input.available_space,
            self.input.containing_block_constraints,
            ParticipationInParentFormattingContext::AtomicInline,
        );
        self.parent
            .adjust_table_cell_child_input(node, &self.block_container, &mut input);
        let cells = used_values::cells_before_sizing(&self.pass, node, input.containing_block_constraints);
        (cells, input)
    }

    fn accept_laid_out_atomic_inline(
        &self,
        node: Node,
        laid_out: formatting_context::ChildLayout,
    ) -> (DerivedBaselines, used_values::RootInputCells) {
        laid_out.report_percentage_block_size_dependency_of(self.run, node);
        let baselines = laid_out.baselines();
        let cells = laid_out.cells();
        self.keep_placed_atomic_inline(node, laid_out.placed_child());
        self.keep_atomic_inline_fragment_arrival(node, laid_out.into_fragment_arrival(self.run));
        (baselines, cells)
    }

    pub(super) fn atomic_inline_fork_candidates(
        &self,
        items: &[prepared_inline_content::PreparedItem],
    ) -> Vec<(usize, Node)> {
        if self.run.fragmentainer.is_some()
            || self.pass.lays_out_with_position_option()
            || self.run.collects_devtools_layout_data()
        {
            return Vec::new();
        }
        parallel_layout::fork_candidates(
            &self.pass,
            items.iter().enumerate().filter_map(|(index, item)| {
                if item.type_() != inline_level_iterator::ItemType::Element {
                    return None;
                }
                let node = item.node();
                let facts = self.facts(node);
                (!self.pass.first_child(node).is_invalid()
                    && !facts.is_fragmented_inline()
                    && !facts.display().is_table_inside())
                .then_some((index, node))
            }),
            |(_, node)| node,
        )
    }

    /// Lays out `node`, an atomic inline-level box on a line, using or populating `laid_out_ahead` when parallel
    /// atomic inline layout is active.
    pub(crate) fn dimension_box_on_line_with_ahead(
        &self,
        item_index: usize,
        node: Node,
        candidates: &[(usize, Node)],
        next_candidate: &mut usize,
        laid_out_ahead: &mut formatting_context::ChildRunsLaidOutAhead,
        handed_over_to_runs_laid_out_ahead: &mut bool,
    ) -> (DerivedBaselines, used_values::RootInputCells) {
        let is_candidate = candidates
            .get(*next_candidate)
            .is_some_and(|&(idx, _)| idx == item_index);
        *next_candidate += usize::from(is_candidate);

        if let Some(laid_out) = laid_out_ahead.take(self.run, item_index) {
            let (content_baselines, laid_out_cells) = self.accept_laid_out_atomic_inline(node, laid_out);
            debug_assert!(
                laid_out_cells.has_definite_inline_size(),
                "atomic inline-level run left its root's inline size unresolved"
            );
            return (content_baselines, laid_out_cells);
        }

        if is_candidate && !*handed_over_to_runs_laid_out_ahead {
            let (cells, input) = self.atomic_inline_run_request(node);
            let percentage_block_insets_have_definite_basis =
                self.block_container.percentage_block_insets_have_definite_basis;
            match formatting_context::plan_child_run(
                self.run,
                node,
                input,
                cells,
                percentage_block_insets_have_definite_basis,
            ) {
                formatting_context::PlannedChildRun::Job(job) if job.reuses_stored_run() => {
                    let laid_out = formatting_context::lay_out_child_run_job(self.run.pass, job);
                    let (content_baselines, laid_out_cells) = self.accept_laid_out_atomic_inline(node, laid_out);
                    debug_assert!(
                        laid_out_cells.has_definite_inline_size(),
                        "atomic inline-level run left its root's inline size unresolved"
                    );
                    return (content_baselines, laid_out_cells);
                }
                formatting_context::PlannedChildRun::Job(job) => {
                    *handed_over_to_runs_laid_out_ahead = true;
                    *laid_out_ahead = formatting_context::ChildRunsLaidOutAhead::lay_out_from_first_miss(
                        self.run,
                        (item_index, job),
                        candidates[*next_candidate..].iter().map(|&(later_index, later_node)| {
                            let (later_cells, later_input) = self.atomic_inline_run_request(later_node);
                            (later_index, later_node, later_cells, later_input)
                        }),
                        percentage_block_insets_have_definite_basis,
                    );
                    let laid_out = laid_out_ahead
                        .take(self.run, item_index)
                        .expect("the item was laid out ahead");
                    let (content_baselines, laid_out_cells) = self.accept_laid_out_atomic_inline(node, laid_out);
                    debug_assert!(
                        laid_out_cells.has_definite_inline_size(),
                        "atomic inline-level run left its root's inline size unresolved"
                    );
                    return (content_baselines, laid_out_cells);
                }
                formatting_context::PlannedChildRun::Unplanned(cells, _) => {
                    return self.dimension_box_on_line(node, cells);
                }
            }
        }

        let cells = self.hold_atomic_inline(node);
        self.dimension_box_on_line(node, cells)
    }

    /// Lays out `node`, an atomic inline-level box on a line that starts out with the cells `cells`, and returns the
    /// baselines of its contents and the cells its layout left it with.
    pub(crate) fn dimension_box_on_line(
        &self,
        node: Node,
        cells: used_values::RootInputCells,
    ) -> (DerivedBaselines, used_values::RootInputCells) {
        let available_space = self.input.available_space;
        let facts = self.facts(node);
        // Any fragmented inline box should have generated line box fragments already.
        if facts.is_fragmented_inline() {
            return (DerivedBaselines::default(), cells);
        }

        let (content_baselines, laid_out_cells) = self.layout_inside(node, available_space, cells);
        debug_assert!(
            laid_out_cells.has_definite_inline_size(),
            "atomic inline-level run left its root's inline size unresolved"
        );
        (content_baselines, laid_out_cells)
    }

    #[inline]
    pub(crate) fn sizing(&self) -> sizing_context::SizingContext<'context, 'context> {
        self.parent.sizing()
    }

    fn clear_floating_boxes(&self, node: Node) -> bool {
        self.parent
            .clear_floating_boxes(node, Some(self), None, self.containing_block_position_in_bfc_root)
            .is_some()
    }

    fn reset_parent_margin_state(&self) {
        self.parent.reset_margin_state();
    }

    /// Whether a text-overflow ellipsis takes the place of text in the middle of the lines, as the box asks that the
    /// anonymous boxes between it and the containing block wrap the contents of.
    fn applies_middle_ellipsis(&self) -> bool {
        let mut node = self.containing_block;
        while node != Node::INVALID {
            let facts = self.facts(node);
            if !facts.is_anonymous() {
                return facts.applies_middle_ellipsis();
            }
            node = self.parent_node(node);
        }
        false
    }

    fn text_overflow_applies(&self) -> bool {
        let facts = self.facts(self.containing_block);
        let source = self.text_overflow_source();
        if self.facts(source).is_anonymous() {
            return false;
        }
        if facts.is_in_user_agent_shadow_tree()
            && source != self.containing_block
            && matches!(
                self.pass.node_data(source).kind.get(),
                NodeKind::TextAreaBox | NodeKind::TextInputBox
            )
        {
            let arena = self.pass.arena();
            return matches!(
                self.style(source).text_overflow(),
                crate::css::style_value::StyleValueData::String { .. }
            ) && node_facts::node_applies_text_overflow_ellipsis(
                self.facts(source).computed_values_view_if_styled(),
            ) && !arena.node_is_in_focused_text_control(self.containing_block)
                && arena.row_scroll_offset(source) == CssPixelPoint::default()
                && arena.row_scroll_offset(self.containing_block) == CssPixelPoint::default();
        }
        if facts.is_anonymous() {
            return facts.inherits_text_overflow_ellipsis();
        }
        node_facts::node_applies_text_overflow_ellipsis(facts.computed_values_view_if_styled())
    }

    fn text_overflow_source(&self) -> Node {
        if self.facts(self.containing_block).is_in_user_agent_shadow_tree()
            && self
                .pass
                .children(self.containing_block)
                .any(|child| self.facts(child).is_text_control_text())
        {
            let mut ancestor = self.pass.parent(self.containing_block);
            while !ancestor.is_invalid() {
                if matches!(
                    self.pass.node_data(ancestor).kind.get(),
                    NodeKind::TextAreaBox | NodeKind::TextInputBox
                ) {
                    return ancestor;
                }
                ancestor = self.pass.parent(ancestor);
            }
        }
        let mut source = self.containing_block;
        while self.facts(source).is_anonymous() {
            let parent = self.pass.parent(source);
            if parent.is_invalid() {
                break;
            }
            source = parent;
        }
        source
    }

    fn reusable_atomic_line_prefix(
        &self,
        previous: &inline_content::InlineContent,
        iterator: &inline_level_iterator::InlineLevelIterator,
    ) -> (Vec<line_box::LineBoxData>, usize) {
        if self.containing_block != self.run.box_
            || self.atomic_items_are_right_to_left
            || !previous.inline_box_pieces.is_empty()
            || iterator
                .items()
                .iter()
                .any(|item| item.type_ != inline_level_iterator::ItemType::Element)
        {
            return (Vec::new(), 0);
        }

        let mut item_index = 0usize;
        let mut reused_lines = Vec::new();
        let mut item_count_before_last_line = 0usize;
        let mut fragment_start = 0;
        for retained_line in &previous.lines {
            if !retained_line.reusable_atomic_prefix {
                break;
            }
            let fragment_end = fragment_start + retained_line.fragment_count as usize;
            let mut line = line_box::LineBoxData {
                start: fragmentation::LinePosition::default(),
                record: *retained_line,
                fragments: previous.fragments[fragment_start..fragment_end]
                    .iter()
                    .map(|fragment| line_box_fragment::LineBoxFragmentData::with_record(fragment.clone(), None))
                    .collect(),
                static_position_markers: Vec::new(),
                inline_box_baselines: Vec::new(),
                inline_box_struts: Vec::new(),
                text_overflow_elision: None,
                block_level_box: None,
                uses_last_line_alignment: None,
                placed_inline_start: CssPixels::default(),
                mirrored_trim_shift: CssPixels::default(),
                forced_break_clearance: None,
                text_box_trim_end: None,
                hanging_space_inline_size: CssPixels::default(),
                hanging_space_fragments: Vec::new(),
                bidi_reordered: false,
                ruby_extents: Vec::new(),
            };
            fragment_start = fragment_end;
            let line_item_start = item_index;
            let mut running_inline_length = CssPixels::default();
            let mut matched = true;
            for fragment in &mut line.fragments {
                let Some(item) = iterator.items().get(item_index) else {
                    matched = false;
                    break;
                };
                let atomic_inline = item.box_cells();
                let expected_inline_offset =
                    running_inline_length + item.margin_start + item.border_start + item.padding_start;
                if !fragment.is_atomic_inline
                    || fragment.layout_node != item.node
                    || fragment.inline_offset != expected_inline_offset
                    || fragment.inline_length != item.inline_size
                    || fragment.block_length != atomic_inline.content_block_size
                    || fragment.content_baselines()
                        != Some(item.content_baselines().coordinates_for_inline_alignment(
                            self.facts(item.node),
                            self.style(self.style_source(item.node)),
                        ))
                    || fragment.border_box_block_start != atomic_inline.border_box_top(false)
                {
                    matched = false;
                    break;
                }
                fragment.box_cells = Some(atomic_inline);
                running_inline_length += item.margin_start
                    + item.border_start
                    + item.padding_start
                    + item.inline_size
                    + item.padding_end
                    + item.border_end
                    + item.margin_end;
                item_index += 1;
            }
            if !matched || running_inline_length != line.inline_length {
                item_index = line_item_start;
                break;
            }
            item_count_before_last_line = line_item_start;
            reused_lines.push(line);
        }

        // Changed content can fit on the last reused line, including when an insertion
        // precedes an existing line. Removing all following lines also changes its final-break
        // state. Resume there even if all its old fragments still match.
        if !reused_lines.is_empty()
            && (item_index < iterator.items().len() || reused_lines.len() < previous.lines.len())
        {
            reused_lines.pop();
            item_index = item_count_before_last_line;
        }
        (reused_lines, item_index)
    }

    pub(crate) fn text_indentation(&self) -> TextIndentation {
        TextIndentation::of(
            self.style(self.containing_block),
            self.input.containing_block_constraints.inline_basis(),
        )
    }

    pub(crate) fn content_inline_sizes(&mut self) -> sizing_context::ContentInlineSizes {
        let inline_basis = self.input.containing_block_constraints.inline_basis();
        let prepared = prepared_inline_content::PreparedInlineContent::for_block_container(
            self.pass,
            self.containing_block,
            inline_basis,
        );
        let text_indentation = TextIndentation::of(self.style(self.containing_block), inline_basis);
        // NB: A ::first-line font changes the advances of the prepared text, which only the resolved items measure.
        if self.pass.arena().first_line_style(self.containing_block).is_none()
            && let Some(sizes) = self.measure_prepared_text(&prepared, text_indentation)
        {
            if cfg!(debug_assertions) || run_repeatability::verification_is_enabled() {
                assert_eq!(sizes, self.measure_resolved_items(prepared, text_indentation));
            }
            return sizes;
        }
        self.measure_resolved_items(prepared, text_indentation)
    }

    /// With just words and spaces in a text node, all advances and wrap
    /// opportunities are already in the prepared text. Measure both widths
    /// without expanding each word and space into a resolved layout item.
    fn measure_prepared_text(
        &self,
        prepared: &prepared_inline_content::PreparedInlineContent,
        text_indentation: TextIndentation,
    ) -> Option<sizing_context::ContentInlineSizes> {
        use prepared_inline_content::PreparedItem;

        if !prepared.box_events.is_empty()
            || !prepared.tab_stops.is_empty()
            || !prepared.soft_wraps.is_empty()
            || prepared.has_soft_hyphen
        {
            return None;
        }
        let first = prepared.items.first()?;
        if first.type_() != inline_level_iterator::ItemType::Text {
            return None;
        }
        let style = self.style(self.parent_node(first.node()));
        if style.text_wrap_mode() != text_wrap_mode::WRAP
            || breaks_between_graphemes(style)
            || !matches!(
                style.white_space_collapse(),
                white_space_collapse::COLLAPSE
                    | white_space_collapse::PRESERVE_BREAKS
                    | white_space_collapse::BREAK_SPACES
            )
        {
            return None;
        }

        let mut min = LinesWithoutLineBoxes::<true>::indented_by(text_indentation);
        let mut max = LinesWithoutLineBoxes::<false>::indented_by(text_indentation);
        for item in &prepared.items {
            if item.node() != first.node()
                || item.type_() != inline_level_iterator::ItemType::Text
                || item.length_in_node() == 0
                || item.has(PreparedItem::CONTINUES_GRAPHEME)
            {
                return None;
            }
            let width = CssPixels::nearest_value_for_f32(item.shape().width());
            if item.has(PreparedItem::COLLAPSIBLE_WHITESPACE) {
                // At min-content a collapsible space either breaks the line or
                // is trimmed from its end. Trimming must undo the addition.
                if min.inline_size + width - width != min.inline_size {
                    return None;
                }
                min.finish();
                if max.has_fragments && !item.has(PreparedItem::COLLAPSES_INTO_PRECEDING_SPACE) {
                    max.append(width, true, width);
                }
                continue;
            }
            let space = item.has(PreparedItem::PRESERVED_ASCII_WHITESPACE);
            if !space
                && (item.has(PreparedItem::TRAILING_WHITESPACE_IS_WHOLE_ITEM)
                    || item.shape().trailing_whitespace_length_in_code_units() != 0)
            {
                return None;
            }
            // With break-spaces every preserved space stays on the line and
            // gives a break after it, including between adjacent spaces.
            if min.ends_in_whitespace || (!space && item.has(PreparedItem::CAN_BREAK_BEFORE)) {
                min.finish();
            }
            min.append(width, space, CssPixels::default());
            max.append(width, false, CssPixels::default());
        }
        Some(self.finish_content_sizes(min, max))
    }

    fn measure_resolved_items(
        &mut self,
        prepared: std::sync::Arc<prepared_inline_content::PreparedInlineContent>,
        text_indentation: TextIndentation,
    ) -> sizing_context::ContentInlineSizes {
        use inline_level_iterator::{AtomicInlineSizing, InlineLevelIterator};
        let ordinary = prepared.resolve_items_for_run(self, AtomicInlineSizing::Contributions);
        let style = self.style(self.containing_block);
        let optimizes_wrapping = style.text_wrap_mode() == text_wrap_mode::WRAP
            && matches!(
                style.text_wrap_style(),
                text_wrap_style::BALANCE | text_wrap_style::PRETTY
            );
        let first_line_font = if optimizes_wrapping || self.facts(self.containing_block).lays_out_in_columns() {
            None
        } else {
            self.first_line_font(&ordinary)
        };
        let iterator = first_line_font.map_or(ordinary, |font| {
            InlineLevelIterator::for_first_line(self, font, AtomicInlineSizing::Contributions)
        });
        let items = iterator.items();
        let prepared = iterator.prepared_content();
        let mut max_content_lines = ContentSizingLines::<false>::new(text_indentation);
        let mut min_content_lines = ContentSizingLines::<true>::new(text_indentation);
        // A text node can give us an item for every word and space. Both measurements
        // read the same parent style for all of them.
        let mut index = 0;
        for run in items.chunk_by(|a, b| a.type_ == b.type_ && a.node == b.node) {
            let text_style = (run[0].type_ == inline_level_iterator::ItemType::Text)
                .then(|| self.style(self.parent_node(run[0].node)));
            for _ in run {
                max_content_lines.append(self, items, prepared, index, text_style.as_ref());
                min_content_lines.append(self, items, prepared, index, text_style.as_ref());
                index += 1;
            }
        }
        max_content_lines.append_pending_start_edges();
        min_content_lines.append_pending_start_edges();
        self.finish_content_sizes(min_content_lines.lines, max_content_lines.lines)
    }

    fn finish_content_sizes(
        &self,
        min_content_lines: LinesWithoutLineBoxes<true>,
        max_content_lines: LinesWithoutLineBoxes<false>,
    ) -> sizing_context::ContentInlineSizes {
        let (max_content_inline_size, first_line_max_content) = max_content_lines.finish_measurement_and_first_line();
        let min_content_inline_size = min_content_lines.finish_measurement();
        let sizing = self.sizing();
        sizing_context::ContentInlineSizes {
            sizes: sizing_context::ContentSizes {
                min: min_content_inline_size,
                max: max_content_inline_size,
            },
            first_line_max_content,
            dependencies: IntrinsicMeasurementDependencies {
                percentage_block_size: sizing.resolve_percentage_block_size_dependency(self.containing_block),
                percentage_inline_basis: sizing
                    .measurement_root_observes_percentage_inline_basis(self.containing_block),
                block_size: false,
            },
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn text_item_wrap_opportunity<Sequence>(
        &self,
        prepared: &prepared_inline_content::PreparedInlineContent,
        item: &inline_level_iterator::Item,
        style: StyleValues<'_>,
        is_whitespace: bool,
        whitespace_sequence: impl FnOnce() -> Option<Sequence>,
        line_ends_in_whitespace: impl FnOnce() -> bool,
        can_break_after_previous_overflow_item: bool,
    ) -> TextItemWrapOpportunity<Sequence> {
        if style.text_wrap_mode() != text_wrap_mode::WRAP || item.continues_grapheme(prepared) {
            return TextItemWrapOpportunity::None;
        }
        if is_whitespace {
            if style.white_space_collapse() == white_space_collapse::BREAK_SPACES {
                // https://drafts.csswg.org/css-text-4/#valdef-white-space-collapse-break-spaces
                // A soft wrap opportunity exists after every preserved white space character and after every other
                // space separator (including between adjacent spaces).
                return if line_ends_in_whitespace() || item.can_break_before {
                    TextItemWrapOpportunity::BeforeText
                } else {
                    TextItemWrapOpportunity::None
                };
            }
            return whitespace_sequence().map_or(
                TextItemWrapOpportunity::None,
                TextItemWrapOpportunity::BeforeWhitespaceSequence,
            );
        }
        if item.can_break_before || line_ends_in_whitespace() {
            TextItemWrapOpportunity::BeforeText
        } else if can_break_after_previous_overflow_item && !self.overflow_break_applies_to_style(style) {
            TextItemWrapOpportunity::AfterOverflowBreakableText
        } else {
            TextItemWrapOpportunity::None
        }
    }

    // https://drafts.csswg.org/css-ruby-1/#break-between
    // "The annotations are ignored when determining soft wrap opportunities for the base level."
    fn base_level_is_empty_or_ends_in_whitespace_that_wraps(&self, line: &line_box::LineBoxData) -> bool {
        line.fragments
            .iter()
            .rev()
            .find(|fragment| !fragment.is_ruby_annotation)
            .is_none_or(|fragment| {
                fragment.ends_in_whitespace()
                    && self.style(fragment.style_source).text_wrap_mode() == text_wrap_mode::WRAP
            })
    }

    pub(crate) fn overflow_break_applies(&self, text_node: Node) -> bool {
        self.overflow_break_applies_to_style(self.style(self.parent_node(text_node)))
    }

    pub(crate) fn overflow_break_applies_to_style(&self, style: StyleValues<'_>) -> bool {
        if style.text_wrap_mode() != text_wrap_mode::WRAP {
            return false;
        }
        breaks_between_graphemes(style) || style.overflow_wrap() == overflow_wrap::BREAK_WORD
    }

    fn set_current_line_start_offset(&self, item_index: usize, offset_in_node: usize) {
        self.current_line_start.set(fragmentation::LinePosition {
            item_index,
            offset_in_node,
        });
    }

    /// Splits off the longest prefix of `item` that fits `available` for an overflow break. A prefix that still ends at
    /// the item's soft hyphen ends the line in a hyphen as well, so it has to leave room for `hyphen` too.
    #[allow(clippy::too_many_arguments)]
    fn split_for_overflow_break_before_hyphen(
        &self,
        item: &mut inline_level_iterator::Item,
        prepared: &prepared_inline_content::PreparedInlineContent,
        text: &[u16],
        letter_spacing: f32,
        word_spacing: f32,
        available: CssPixels,
        hyphen: CssPixels,
        line_is_empty: bool,
    ) -> Option<inline_level_iterator::Item> {
        let split = |item: &mut inline_level_iterator::Item, available| {
            self.pass.with_grapheme_segmenter(item.node, |segmenter| {
                item.split_for_overflow_break(
                    prepared,
                    text,
                    segmenter,
                    letter_spacing,
                    word_spacing,
                    available,
                    line_is_empty,
                )
            })
        };
        if hyphen > CssPixels::default() {
            let end = item.offset_in_node + item.length_in_node;
            let mut remainder = item.clone();
            if let Some(prefix) = split(&mut remainder, available)
                && prefix.offset_in_node + prefix.length_in_node < end
            {
                *item = remainder;
                return Some(prefix);
            }
            return split(item, available - hyphen);
        }
        split(item, available)
    }

    #[allow(clippy::too_many_arguments)]
    fn break_soft_wrapped_text_item<'builder>(
        &'builder self,
        line_builder: &mut line_builder::LineBuilder<'builder, 'context>,
        iterator: &inline_level_iterator::InlineLevelIterator,
        item: &mut inline_level_iterator::Item,
        style: StyleValues<'_>,
        item_index: usize,
        can_break_before: bool,
        mut line_limit: Option<&mut LineLimit>,
        state_at_clamp_point: &mut Option<LineBuildingState<'builder, 'context>>,
    ) -> bool {
        let prepared = iterator.prepared_content();
        let Some(remaining) = line_builder.remaining_inline_size_for_soft_wrap() else {
            return false;
        };
        let item_extent = item.inline_extent();
        let mut following_inline_size = iterator.inline_size_following_text(self, item);
        // NB: Where nothing glued follows an item that ends in a soft hyphen, the line ends in that hyphen if the next
        //     run doesn't fit after the item.
        if prepared.has_soft_hyphen
            && following_inline_size == CssPixels::default()
            && item_extent + iterator.next_line_content_inline_size(self) > remaining
        {
            following_inline_size = inline_level_iterator::hyphen_inline_size_after(self, prepared, item);
        }
        if item_extent + following_inline_size <= remaining {
            return false;
        }
        let text_content = self.pass.text_content(item.node);
        let letter_spacing = style.letter_spacing().to_double() as f32;
        let word_spacing = style.word_spacing().to_double() as f32;
        let overflow_break_allowed = self.overflow_break_applies_to_style(style);
        let end = item.offset_in_node + item.length_in_node;
        let mut offset = item.offset_in_node;
        loop {
            if self.stops_at_line_clamp_point(line_builder, state_at_clamp_point) {
                return false;
            }
            if line_limit.as_deref_mut().is_some_and(|limit| limit.is_reached(self)) {
                return true;
            }
            let remaining = line_builder
                .remaining_inline_size_for_soft_wrap()
                .expect("splitting text requires a definite line width");
            let line_is_empty = line_builder.current_line_is_empty();
            self.set_current_line_start_offset(item_index, offset);
            if line_is_empty && line_builder.current_line_has_no_space_left_by_floats() {
                line_builder.break_line(line_builder::ForcedBreak::No, None, None);
                continue;
            }
            // Keep the remainder as an offset into the item. Each line needs only its candidate prefixes shaped.
            let mut prefix = item.fragment_at_soft_wrap(
                prepared,
                &text_content.text,
                offset,
                letter_spacing,
                word_spacing,
                remaining,
                following_inline_size,
                inline_level_iterator::soft_hyphen_hyphenates(style),
            );
            let is_last_prefix = prefix.offset_in_node + prefix.length_in_node == end;
            let hyphen = if is_last_prefix {
                CssPixels::default()
            } else {
                inline_level_iterator::hyphen_inline_size_after(self, prepared, &prefix)
            };
            let hanging_inline_size = if is_last_prefix && !iterator.next_line_content_continues_run(self) {
                prefix.hanging_ideographic_whitespace_inline_size(style)
            } else {
                CssPixels::default()
            };
            let grapheme_continuation = if overflow_break_allowed {
                iterator.grapheme_continuation_inline_size(self, &prefix)
            } else {
                CssPixels::default()
            };
            if prefix.inline_extent() - hanging_inline_size + hyphen + grapheme_continuation > remaining {
                if overflow_break_allowed {
                    let continues_grapheme = prefix.continues_grapheme(prepared);
                    let physical_remaining = line_builder
                        .remaining_inline_size_for_overflow_break()
                        .expect("splitting text requires a definite line width");
                    if prefix.border_box_inline_size() - hanging_inline_size + hyphen + grapheme_continuation
                        > physical_remaining
                    {
                        let split = self.split_for_overflow_break_before_hyphen(
                            &mut prefix,
                            prepared,
                            &text_content.text,
                            letter_spacing,
                            word_spacing,
                            physical_remaining,
                            hyphen,
                            line_is_empty || continues_grapheme,
                        );
                        if let Some(split) = split {
                            prefix = split;
                        } else if !line_is_empty && !continues_grapheme {
                            line_builder.break_line(
                                line_builder::ForcedBreak::No,
                                None,
                                Some(prefix.border_box_inline_size()),
                            );
                            continue;
                        }
                    }
                } else if !line_is_empty && can_break_before {
                    line_builder.break_line(
                        line_builder::ForcedBreak::No,
                        None,
                        Some(prefix.border_box_inline_size()),
                    );
                    continue;
                }
            }
            offset = prefix.offset_in_node + prefix.length_in_node;
            if offset == end {
                *item = prefix;
                return false;
            }
            if line_limit
                .as_deref()
                .is_some_and(|limit| limit.clamp_probe_is_past_budget(self))
            {
                return true;
            }
            line_builder.append_text_item(&mut prefix, prepared, style);
            self.set_current_line_start_offset(item_index, offset);
            line_builder.break_line(line_builder::ForcedBreak::No, None, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn break_overflowing_text_item<'builder>(
        &'builder self,
        line_builder: &mut line_builder::LineBuilder<'builder, 'context>,
        iterator: &inline_level_iterator::InlineLevelIterator,
        item: &mut inline_level_iterator::Item,
        style: StyleValues<'_>,
        item_index: usize,
        can_break_before: bool,
        mut line_limit: Option<&mut LineLimit>,
        state_at_clamp_point: &mut Option<LineBuildingState<'builder, 'context>>,
    ) -> bool {
        let prepared = iterator.prepared_content();
        if item.has_soft_wraps(prepared) {
            return self.break_soft_wrapped_text_item(
                line_builder,
                iterator,
                item,
                style,
                item_index,
                can_break_before,
                line_limit,
                state_at_clamp_point,
            );
        }
        debug_assert!(self.overflow_break_applies_to_style(style));
        loop {
            // NB: Splitting one text item can create several lines. Observe the clamp point before creating more,
            //     preserving the first clamped line while laying out legacy scrollable overflow.
            if self.stops_at_line_clamp_point(line_builder, state_at_clamp_point) {
                return false;
            }
            if line_limit.as_deref_mut().is_some_and(|limit| limit.is_reached(self)) {
                return true;
            }
            // No break can start before or within this item. The first piece of its grapheme already measured it.
            if item.is_only_grapheme_continuation(prepared) {
                return false;
            }
            let Some(remaining_inline_size) = line_builder.remaining_inline_size_for_overflow_break() else {
                return false;
            };
            // NB: An item that ends in a soft hyphen ends the line in a hyphen if the run after it doesn't fit there too.
            let hyphen = match inline_level_iterator::hyphen_inline_size_after(self, prepared, item) {
                hyphen
                    if hyphen > CssPixels::default()
                        && item.border_box_inline_size() + iterator.next_line_content_inline_size(self)
                            > remaining_inline_size =>
                {
                    hyphen
                }
                _ => CssPixels::default(),
            };
            let hanging_inline_size = if iterator.next_line_content_continues_run(self) {
                CssPixels::default()
            } else {
                item.hanging_ideographic_whitespace_inline_size(style)
            };
            let needed_inline_size = item.border_box_inline_size() - hanging_inline_size
                + hyphen
                + iterator.grapheme_continuation_inline_size(self, item);
            if needed_inline_size <= remaining_inline_size {
                return false;
            }
            let line_is_empty = self.line_data().line_boxes.last().is_some_and(|line| line.is_empty());
            let continues_grapheme = item.continues_grapheme(prepared);
            self.set_current_line_start_offset(item_index, item.offset_in_node);
            if line_is_empty && line_builder.current_line_has_no_space_left_by_floats() {
                line_builder.break_line(line_builder::ForcedBreak::No, None, None);
                continue;
            }
            let text_content = self.pass.text_content(item.node);
            let letter_spacing = style.letter_spacing().to_double() as f32;
            let word_spacing = style.word_spacing().to_double() as f32;
            // Breaking after bidi inline edges alone cannot help if the first grapheme overflows even a line clear of floats.
            let line_has_only_bidi_edges = self.line_data().line_boxes.last().is_some_and(|line| {
                !line.fragments.is_empty()
                    && line
                        .fragments
                        .iter()
                        .all(line_box_fragment::LineBoxFragmentData::is_bidi_inline_edge)
            });
            let keep_first_grapheme = line_is_empty
                || continues_grapheme
                || (line_has_only_bidi_edges && {
                    let first_grapheme_inline_size = self.pass.with_grapheme_segmenter(item.node, |segmenter| {
                        item.first_grapheme_cluster_inline_size(
                            prepared,
                            &text_content.text,
                            segmenter,
                            letter_spacing,
                            word_spacing,
                        )
                    });
                    let first_grapheme_inline_size = first_grapheme_inline_size
                        .map_or(needed_inline_size - hyphen, |size| {
                            item.border_start + item.padding_start + size
                        });
                    first_grapheme_inline_size > line_builder.unobstructed_inline_size_after_soft_break()
                });
            let split_item = self.split_for_overflow_break_before_hyphen(
                item,
                prepared,
                &text_content.text,
                letter_spacing,
                word_spacing,
                remaining_inline_size,
                hyphen,
                keep_first_grapheme,
            );
            let Some(mut prefix) = split_item else {
                if keep_first_grapheme {
                    return false;
                }
                line_builder.break_line(line_builder::ForcedBreak::No, None, Some(needed_inline_size));
                continue;
            };
            if line_limit
                .as_deref()
                .is_some_and(|limit| limit.clamp_probe_is_past_budget(self))
            {
                return true;
            }
            line_builder.append_text_item(&mut prefix, prepared, style);
            self.set_current_line_start_offset(item_index, item.offset_in_node);
            line_builder.break_line(line_builder::ForcedBreak::No, None, None);
        }
    }

    /// Whether text-wrap-style: balance balances the lines of this context. Lines are only balanced while finding where
    /// they break leaves the rest of the layout alone, so not with block-level boxes among them or when fragmented.
    fn can_optimize_line_breaks(
        &self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        fragmentation: Option<&fragmentation::LineRootFragmentation>,
    ) -> bool {
        let style = self.style(self.containing_block);
        let wrap_style = style.text_wrap_style();
        if !matches!(wrap_style, text_wrap_style::BALANCE | text_wrap_style::PRETTY)
            || style.text_wrap_mode() != text_wrap_mode::WRAP
        {
            return false;
        }
        if self.run.fragmentainer.is_some() || iterator.shares_items() || fragmentation.is_some() {
            return false;
        }
        if !matches!(self.input.available_space.inline_size, AvailableSize::Definite(available) if available > CssPixels::default())
        {
            return false;
        }
        if self.parent.has_line_clamp() {
            return wrap_style == text_wrap_style::BALANCE
                && self.parent.floating_box_count() == 0
                && self
                    .parent
                    .remaining_explicit_clamp_lines()
                    .is_some_and(|lines| lines >= 2)
                && iterator.items().iter().all(|item| item.type_.stays_on_lines());
        }
        // NB: Floats are laid out ahead of the lines, before the floats ahead of them are placed, so not the ones whose
        //     stretch inline size avoids those floats.
        if wrap_style == text_wrap_style::PRETTY && self.parent.floating_box_count() != 0 {
            return false;
        }
        iterator.items().iter().all(|item| {
            item.type_.stays_on_lines()
                || item.type_ == inline_level_iterator::ItemType::Ruby
                || (wrap_style == text_wrap_style::BALANCE
                    && item.type_ == inline_level_iterator::ItemType::FloatingElement
                    && !self.style(item.node).width().is_stretch())
        })
    }

    /// Whether the unbalanced paragraph ends without losing content or showing a block ellipsis.
    fn paragraph_fits_before_clamp(&self, iterator: &inline_level_iterator::InlineLevelIterator) -> bool {
        let Some(remaining_lines) = self.parent.remaining_explicit_clamp_lines() else {
            return false;
        };
        let state = self.state_before_finding_line_breaks();
        let mut line_builder = line_builder::LineBuilder::new_for_finding_line_breaks(self);
        let item_count = iterator.items().len();
        let mut items = iterator.duplicate(0..item_count, item_count);
        let broken = self.break_items_into_lines(
            &mut items,
            &mut line_builder,
            item_count,
            None,
            Some(LineLimit::ClampProbe(remaining_lines)),
            None,
        );
        let mut data = self.line_data_mut();
        let mut lines = data
            .line_boxes
            .iter()
            .filter(|line| line.counts_toward_widows_and_orphans())
            .rev();
        let fits = !broken.stopped_at_line_limit
            && lines.next().is_some_and(|last| {
                let line_count = lines.count() + 1;
                let anchor = last
                    .visible_fragments()
                    .next_back()
                    .map_or(self.containing_block, |fragment| fragment.layout_node);
                line_count < remaining_lines
                    || (line_count == remaining_lines
                        && (self.parent.line_clamp_has_future_content(anchor) != Some(true)
                            || self.block_ellipsis_text().is_none()))
            });
        data.line_boxes.clear();
        drop(data);
        self.restore_state_after_finding_line_breaks(state);
        fits
    }

    /// Lays out the floats among the items of `iterator` ahead of the lines, so that finding where the lines break
    /// can float them beside the lines without laying them out again.
    fn lay_out_floats_ahead_of_lines(&self, iterator: &inline_level_iterator::InlineLevelIterator) {
        for item in iterator.items() {
            if item.type_ == inline_level_iterator::ItemType::FloatingElement {
                let laid_out_float = self.lay_out_float_ahead_of_its_position(item.node);
                self.floats_laid_out_ahead_of_lines
                    .borrow_mut()
                    .insert(item.node, laid_out_float);
            }
        }
    }

    fn lay_out_float_ahead_of_its_position(
        &self,
        node: Node,
    ) -> block_formatting_context::FloatLaidOutAheadOfItsPosition {
        // NB: Every float is sized in cells ahead of its layout, which takes them.
        let cells_of_float_ahead_of_its_layout = Cell::new(used_values::cells_before_sizing(
            &self.pass,
            node,
            self.input.containing_block_constraints,
        ));
        self.parent.lay_out_float_ahead_of_its_position(
            self.run,
            block_formatting_context::ChildSizedHere::ahead_of_its_run(node, &cells_of_float_ahead_of_its_layout),
            self.block_container,
            self.input.clone(),
            self.containing_block_position_in_bfc_root,
        )
    }

    // https://drafts.csswg.org/css-text-4/#valdef-text-wrap-style-balance
    // Line breaks are chosen to balance the remaining (empty) space in each line box, if better balance than auto is
    // possible. This should avoid changing-- and in the case of 5 or fewer lines must not change-- the number of line
    // boxes the block would contain if text-wrap were set to auto.
    // ...
    // The remaining space to consider is that which remains after placing floats and inline content, but before any
    // adjustments due to text justification. Line boxes are balanced when the standard deviation from the average
    // inline-size of the remaining space in each line box is reduced over the block (including lines that end in a
    // forced line break).
    // ...
    // Groups of lines separated by a forced line break are processed separately.
    /// The inline size taken off the available inline size of each line of each group to balance them, if they are
    /// balanced. Leaving each line of a group the same space unused balances the space that remains on them.
    fn wrap_reductions(
        &self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        pretty: bool,
    ) -> Vec<Option<line_builder::WrapReduction>> {
        let items = iterator.items();
        let group_ends: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.type_ == inline_level_iterator::ItemType::ForcedBreak)
            .map(|(index, _)| index)
            .chain(std::iter::once(items.len()))
            .collect();
        let state = self.state_before_finding_line_breaks();
        let mut line_builder = line_builder::LineBuilder::new_for_finding_line_breaks(self);
        let mut reductions = Vec::new();
        let mut group_start = 0;
        for (group_index, &group_end) in group_ends.iter().enumerate() {
            // NB: Breaking the items looks ahead past the forced break after them, as far as the next group reaches.
            let look_ahead_end = group_ends
                .get(group_index + 1)
                .map_or(items.len(), |&next_group_end| (next_group_end + 1).min(items.len()));
            let group = group_start..group_end;
            let reduction = if pretty {
                self.pretty_reduction_of_group(iterator, group, look_ahead_end, &line_builder)
            } else {
                self.balancing_reduction_of_group(iterator, group, look_ahead_end, &line_builder)
                    .map(line_builder::WrapReduction::Group)
            };
            reductions.push(reduction);
            if group_end == items.len() {
                break;
            }
            // NB: Break the group and the forced break after it into lines as balanced, so that the lines of the next
            //     group are tried from where they start.
            line_builder.set_trial_wrap_reduction(reduction);
            let mut group_items = iterator.duplicate(group_start..group_end + 1, look_ahead_end);
            let item_count = group_items.items().len();
            self.break_items_into_lines(&mut group_items, &mut line_builder, item_count, None, None, None);
            group_start = group_end + 1;
        }
        self.line_data_mut().line_boxes.clear();
        self.restore_state_after_finding_line_breaks(state);
        reductions
    }

    fn pretty_reduction_of_group<'builder>(
        &'builder self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        group: std::ops::Range<usize>,
        look_ahead_end: usize,
        line_builder_at_group_start: &line_builder::LineBuilder<'builder, 'context>,
    ) -> Option<line_builder::WrapReduction> {
        let group_state = self.state_before_finding_line_breaks();
        let group_line_start = self.current_line_start.get();
        let group_line = self.line_data().line_boxes.len() - 1;
        let first_changed_line = group_line.saturating_sub(1);
        let original_lines = self.line_data().line_boxes[first_changed_line..].to_vec();
        let mut checkpoints = std::collections::VecDeque::with_capacity(4);
        let mut builder = line_builder_at_group_start.clone();
        builder.set_trial_wrap_reduction(None);
        let mut group_items = iterator.duplicate(group.clone(), look_ahead_end);
        let item_count = group_items.items().len();
        self.break_items_into_lines_with_float_fitting(
            &mut group_items,
            &mut builder,
            item_count,
            None,
            None,
            None,
            InlineItemRunState::new(),
            false,
            Some(&mut checkpoints),
        );
        let (end, [penultimate, last]) = self.last_line_sizes(group_line);
        let line_count = end - group_line;
        let available = self.input.available_space.inline_size.to_px_or_zero();
        let best =
            if line_count >= 2 && last > CssPixels::default() && last * 2 < penultimate && penultimate <= available {
                let index = end - 2;
                // Resume before the penultimate line: an item can both reach that line and check how much fits on it.
                let checkpoint = checkpoints
                    .into_iter()
                    .rfind(|checkpoint| checkpoint.line_index < index);
                let find_line_breaks = |reduction| {
                    if let Some(checkpoint) = &checkpoint {
                        self.resume_pretty_trial(iterator, &group, look_ahead_end, item_count, checkpoint, reduction)
                    } else {
                        let mut data = self.line_data_mut();
                        data.line_boxes.truncate(first_changed_line);
                        data.line_boxes.extend(original_lines.iter().cloned());
                        drop(data);
                        self.restore_state_after_finding_line_breaks(group_state.clone());
                        self.current_line_start.set(group_line_start);
                        let mut builder = line_builder_at_group_start.clone();
                        builder.set_trial_wrap_reduction(Some(reduction));
                        let mut items = iterator.duplicate(group.clone(), look_ahead_end);
                        self.break_items_into_lines(&mut items, &mut builder, item_count, None, None, None);
                        self.last_line_sizes(group_line)
                    }
                };

                let mut low = available - penultimate;
                let mut high = available - last;
                let mut best = None;
                let pixel = CssPixels::from_integer(1);
                while high - low > pixel {
                    let amount = low + (high - low) / 2;
                    let reduction = line_builder::WrapReduction::Line { index, amount };
                    let (new_end, [new_penultimate, new_last]) = find_line_breaks(reduction);
                    if new_end == end && new_last <= last {
                        low = amount;
                    } else {
                        high = amount;
                        if new_end == end
                            && new_penultimate.max(new_last) <= available
                            && new_penultimate.min(new_last) > last
                        {
                            best = Some(reduction);
                        }
                    }
                }
                best
            } else {
                None
            };
        let mut data = self.line_data_mut();
        data.line_boxes.truncate(first_changed_line);
        data.line_boxes.extend(original_lines);
        drop(data);
        self.current_line_start.set(group_line_start);
        self.restore_state_after_finding_line_breaks(group_state);
        best
    }

    fn resume_pretty_trial<'builder>(
        &'builder self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        group: &std::ops::Range<usize>,
        look_ahead_end: usize,
        item_count: usize,
        checkpoint: &PrettyTrialCheckpoint<'builder, 'context>,
        reduction: line_builder::WrapReduction,
    ) -> (usize, [CssPixels; 2]) {
        let mut data = self.line_data_mut();
        data.line_boxes.truncate(checkpoint.line_index.saturating_sub(1));
        data.line_boxes.extend(checkpoint.lines.iter().cloned());
        drop(data);
        self.restore_state_after_finding_line_breaks(checkpoint.state.clone());
        self.current_line_start.set(checkpoint.line_start);
        let mut builder = checkpoint.builder.clone();
        builder.set_trial_wrap_reduction(Some(reduction));
        let mut items = iterator.duplicate(group.start + checkpoint.item_index..group.end, look_ahead_end);
        self.break_items_into_lines_with_float_fitting(
            &mut items,
            &mut builder,
            item_count,
            None,
            None,
            None,
            checkpoint.item_state.clone(),
            false,
            None,
        );
        self.last_line_sizes(checkpoint.line_index)
    }

    fn last_line_sizes(&self, first_line_index: usize) -> (usize, [CssPixels; 2]) {
        let mut data = self.line_data_mut();
        let lines = &mut data.line_boxes;
        let mut end = lines.len();
        while end > first_line_index && lines[end - 1].is_empty() {
            end -= 1;
        }
        let mut sizes = [CssPixels::default(); 2];
        if end - first_line_index >= 2 {
            for (line, size) in lines[end - 2..end].iter_mut().zip(&mut sizes) {
                line.trim_trailing_whitespace();
                *size = line.inline_length;
            }
        }
        (end, sizes)
    }

    /// The inline size taken off the available inline size of each line of the items in `group` to balance them:
    /// found by bisecting down to a pixel, it breaks the items into as many lines as the available inline size does.
    fn balancing_reduction_of_group<'builder>(
        &'builder self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        group: std::ops::Range<usize>,
        look_ahead_end: usize,
        line_builder_at_group_start: &line_builder::LineBuilder<'builder, 'context>,
    ) -> Option<CssPixels> {
        // INTEROP: Only balance up to 6 lines, since each try breaks all of the lines again.
        const MAXIMUM_LINE_COUNT: usize = 6;
        let available_inline_size = self.input.available_space.inline_size.to_px_or_zero();
        // NB: Skip measuring lines for content far too long to balance.
        let content_inline_size = iterator.items()[group.clone()]
            .iter()
            .fold(CssPixels::default(), |sum, item| sum + item.border_box_inline_size());
        if content_inline_size > available_inline_size * (MAXIMUM_LINE_COUNT * 2) {
            return None;
        }
        let find_line_breaks = |reduction| {
            self.find_line_breaks_of_group(
                iterator,
                group.clone(),
                look_ahead_end,
                line_builder_at_group_start,
                Some(line_builder::WrapReduction::Group(reduction)),
            )
        };
        let (line_count, inline_size_of_lines, _) = find_line_breaks(CssPixels::default());
        if line_count <= 1 || line_count > MAXIMUM_LINE_COUNT {
            return None;
        }
        // NB: Bisect between no reduction and one that leaves less than the average line, which is too much unless
        //     lines overflow.
        let mut too_much = available_inline_size - (inline_size_of_lines / line_count).scaled(0.8);
        let mut reduction = CssPixels::default();
        while too_much - reduction > CssPixels::from_integer(1) {
            let candidate = reduction + (too_much - reduction) / 2;
            if find_line_breaks(candidate).0 <= line_count {
                reduction = candidate;
            } else {
                too_much = candidate;
            }
        }
        (reduction > CssPixels::default()).then_some(reduction)
    }

    /// The number of lines of the items in `group`, and the sum of their inline sizes, when `line_builder_at_group_start`
    /// breaks them into lines reduced by `reduction`. The lines and floats of the context are left as they were.
    fn find_line_breaks_of_group<'builder>(
        &'builder self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        group: std::ops::Range<usize>,
        look_ahead_end: usize,
        line_builder_at_group_start: &line_builder::LineBuilder<'builder, 'context>,
        reduction: Option<line_builder::WrapReduction>,
    ) -> (usize, CssPixels, [CssPixels; 2]) {
        let state = self.state_before_finding_line_breaks();
        // NB: The lines of the group start with the current line, and breaking it can change the line before it.
        let first_line_index = self.line_data().line_boxes.len() - 1;
        let first_changed_line_index = first_line_index.saturating_sub(1);
        let lines_before_breaking = self.line_data().line_boxes[first_changed_line_index..].to_vec();
        let mut line_builder = line_builder_at_group_start.clone();
        line_builder.set_trial_wrap_reduction(reduction);
        let mut group_items = iterator.duplicate(group, look_ahead_end);
        let item_count = group_items.items().len();
        self.break_items_into_lines(&mut group_items, &mut line_builder, item_count, None, None, None);
        let mut data = self.line_data_mut();
        let lines = &mut data.line_boxes;
        let mut end = lines.len();
        while end > first_line_index && lines[end - 1].is_empty() {
            end -= 1;
        }
        let inline_size_of_lines = lines[first_line_index..end]
            .iter_mut()
            .fold(CssPixels::default(), |sum, line| {
                line.trim_trailing_whitespace();
                sum + line.inline_length
            });
        let last_line_sizes = if end - first_line_index >= 2 {
            [lines[end - 2].inline_length, lines[end - 1].inline_length]
        } else {
            [CssPixels::default(); 2]
        };
        lines.truncate(first_changed_line_index);
        lines.extend(lines_before_breaking);
        drop(data);
        self.restore_state_after_finding_line_breaks(state);
        (end - first_line_index, inline_size_of_lines, last_line_sizes)
    }

    /// The state of this context and its parent that breaking items into lines changes beyond the lines.
    fn state_before_finding_line_breaks(&self) -> StateBeforeFindingLineBreaks {
        StateBeforeFindingLineBreaks {
            parent: self.parent.state_before_finding_line_breaks(),
            block_axis_float_clearance: self.block_axis_float_clearance.get(),
        }
    }

    /// Restores the state that breaking items into lines changed beyond the lines, only to find where they break.
    fn restore_state_after_finding_line_breaks(&self, state: StateBeforeFindingLineBreaks) {
        self.parent.restore_state_after_finding_line_breaks(state.parent);
        self.block_axis_float_clearance.set(state.block_axis_float_clearance);
    }

    /// Finds the heights that line fitting needs before placing floats or atomic content. Trials stop at block-level
    /// content, whose layout can change the space available to the following lines.
    fn fit_lines_around_floats<'builder>(
        &'builder self,
        iterator: &inline_level_iterator::InlineLevelIterator,
        line_builder: &mut line_builder::LineBuilder<'builder, 'context>,
        item_count: usize,
        pending_resume_offset: Option<usize>,
        item_state: &InlineItemRunState,
        first_formatted_line_only: bool,
    ) {
        let items = iterator.items();
        let segment_has_float = items
            .iter()
            .take_while(|item| item.type_ != inline_level_iterator::ItemType::BlockLevelBox)
            .any(|item| item.type_ == inline_level_iterator::ItemType::FloatingElement);
        if self.parent.floating_box_count() == 0 && !segment_has_float {
            return;
        }
        let first_changed_line = self.line_data().line_boxes.len().saturating_sub(2);
        let saved_lines = self.line_data().line_boxes[first_changed_line..].to_vec();
        let line_start = self.current_line_start.get();
        let mut heights = Vec::new();
        loop {
            let state = self.state_before_finding_line_breaks();
            let mut trial = line_builder.clone();
            trial.set_float_fit_heights(heights.clone(), true);
            let mut trial_items = iterator.duplicate(0..items.len(), items.len());
            self.break_items_into_lines_with_float_fitting(
                &mut trial_items,
                &mut trial,
                item_count,
                pending_resume_offset,
                first_formatted_line_only.then_some(LineLimit::FirstFormattedLine),
                None,
                item_state.clone(),
                true,
                None,
            );
            trial.update_last_line(false);
            let refit = trial.float_refit();
            {
                let mut data = self.line_data_mut();
                data.line_boxes.truncate(first_changed_line);
                data.line_boxes.extend(saved_lines.iter().cloned());
            }
            self.restore_state_after_finding_line_breaks(state);
            self.current_line_start.set(line_start);
            let Some((line_index, height)) = refit else {
                break;
            };
            heights.resize(heights.len().max(line_index + 1), CssPixels::default());
            assert!(height > heights[line_index]);
            heights[line_index] = height;
        }
        line_builder.set_float_fit_heights(heights, false);
    }

    /// Breaks the items left in `iterator` into lines with `line_builder`. `item_count` is the number of items the
    /// iterator started with.
    fn break_items_into_lines<'builder>(
        &'builder self,
        iterator: &mut inline_level_iterator::InlineLevelIterator,
        line_builder: &mut line_builder::LineBuilder<'builder, 'context>,
        item_count: usize,
        pending_resume_offset: Option<usize>,
        line_limit: Option<LineLimit>,
        consumed_item_nodes: Option<Vec<(usize, Node)>>,
    ) -> BrokenLines<'builder, 'context> {
        self.break_items_into_lines_with_float_fitting(
            iterator,
            line_builder,
            item_count,
            pending_resume_offset,
            line_limit,
            consumed_item_nodes,
            InlineItemRunState::new(),
            false,
            None,
        )
    }

    /// While each next space and word fit, neither a soft wrap nor an overflow break can split them.
    /// Include the following space in the fit test too, since with break-spaces it wraps with the
    /// word. Keep building the same fragments without testing each break.
    fn append_fitting_words<'builder>(
        &'builder self,
        iterator: &mut inline_level_iterator::InlineLevelIterator,
        line_builder: &mut line_builder::LineBuilder<'builder, 'context>,
        node: Node,
        style: StyleValues<'_>,
        mut item_index: usize,
    ) {
        let Some(mut remaining) = line_builder.remaining_inline_size_for_soft_wrap() else {
            return;
        };
        while let [space, word, tail @ ..] = iterator.remaining_items() {
            let prepared = iterator.prepared_content();
            let plain_text = |item: &inline_level_iterator::Item| {
                item.node == node
                    && item.type_ == inline_level_iterator::ItemType::Text
                    && item.length_in_node != 0
                    && item.inline_size >= CssPixels::default()
                    && !item.carries_inline_box_edges()
                    && !item.continues_grapheme(prepared)
            };
            if !plain_text(space)
                || !plain_text(word)
                || !space.is_whitespace(self, prepared)
                || space.collapses_into_preceding_space(prepared)
                || word.is_whitespace(self, prepared)
                || word.trailing_whitespace.length_in_code_units != 0
                || space.has_soft_wraps(prepared)
                || remaining - space.inline_size < word.inline_size
                || tail.first().is_some_and(|after| {
                    !plain_text(after)
                        || !after.is_whitespace(self, prepared)
                        || remaining - space.inline_size - word.inline_size < after.inline_size
                })
            {
                break;
            }
            // The break at the space measures only up to the first soft wrap.
            // A prefix shaped on its own can be wider than the whole word.
            if let Some((_, width)) = word.first_soft_wrap_with_width(self, prepared, style)
                && remaining - space.inline_size < width
            {
                break;
            }
            remaining -= space.inline_size;
            remaining -= word.inline_size;
            let mut space = iterator.take_next_item();
            // This space follows a word on the same line, so it survives collapsing.
            if space.is_collapsible_whitespace {
                line_builder.add_struts_of_inline_boxes_around(node, CssPixels::default());
            }
            line_builder.append_text_item(&mut space, iterator.prepared_content(), style);
            let mut word = iterator.take_next_item();
            item_index += 2;
            self.set_current_line_start_offset(item_index, word.offset_in_node);
            line_builder.append_text_item(&mut word, iterator.prepared_content(), style);
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Breaks the items left in `iterator` into lines with `line_builder`. `item_count` is the number of items the
    /// iterator started with.
    fn break_items_into_lines_with_float_fitting<'builder>(
        &'builder self,
        iterator: &mut inline_level_iterator::InlineLevelIterator,
        line_builder: &mut line_builder::LineBuilder<'builder, 'context>,
        item_count: usize,
        mut pending_resume_offset: Option<usize>,
        mut line_limit: Option<LineLimit>,
        mut consumed_item_nodes: Option<Vec<(usize, Node)>>,
        mut item_state: InlineItemRunState,
        float_fit_trial: bool,
        mut pretty_checkpoints: Option<&mut std::collections::VecDeque<PrettyTrialCheckpoint<'builder, 'context>>>,
    ) -> BrokenLines<'builder, 'context> {
        let shares_items = iterator.shares_items();
        let mut absolute_boxes = Vec::new();
        let mut state_at_clamp_point = None;
        let mut items_after_clamp_point = Vec::new();
        let mut stopped_at_line_limit = false;
        let mut interrupting_blocks = Vec::new();
        let mut interrupted_at = None;
        let mut needs_float_fitting = !float_fit_trial;
        let mut trailing_items_without_formatted_line_content = None;
        let has_tabs = !iterator.prepared_content().tab_stops.is_empty();
        // A discarded run still visits every item to verify the result against the general path.
        let can_append_fitting_words = !has_tabs
            && !iterator.has_empty_inline_boxes()
            && !iterator.prepared_content().has_soft_hyphen
            && !self.parent.has_line_clamp()
            && !float_fit_trial
            && line_limit.is_none()
            && consumed_item_nodes.is_none()
            && !self.pass.is_discarded_run();
        let mut last_text_style = None;
        loop {
            if float_fit_trial && line_builder.float_refit().is_some() {
                break;
            }
            if needs_float_fitting {
                needs_float_fitting = false;
                self.fit_lines_around_floats(
                    iterator,
                    line_builder,
                    item_count,
                    pending_resume_offset,
                    &item_state,
                    matches!(line_limit, Some(LineLimit::FirstFormattedLine)),
                );
            }
            if self.stops_at_line_clamp_point(line_builder, &mut state_at_clamp_point) {
                break;
            }
            if line_limit.as_mut().is_some_and(|limit| limit.is_reached(self)) {
                stopped_at_line_limit = true;
                break;
            }
            if let Some(checkpoints) = pretty_checkpoints.as_mut() {
                let data = self.line_data();
                let line_index = data.line_boxes.len() - 1;
                if checkpoints
                    .back()
                    .is_none_or(|checkpoint| checkpoint.line_index != line_index)
                {
                    if checkpoints.len() == 4 {
                        checkpoints.pop_front();
                    }
                    checkpoints.push_back(PrettyTrialCheckpoint {
                        line_index,
                        lines: data.line_boxes[line_index.saturating_sub(1)..].to_vec(),
                        line_start: self.current_line_start.get(),
                        builder: line_builder.clone(),
                        item_index: item_count - iterator.items().len(),
                        item_state: item_state.clone(),
                        state: self.state_before_finding_line_breaks(),
                    });
                }
            }
            if line_limit
                .as_ref()
                .is_some_and(|limit| limit.clamp_probe_is_past_budget(self))
            {
                // A terminal forced break can leave an unused line. Empty-inline struts alone do not keep it;
                // nonzero inline edges are represented in the items.
                stopped_at_line_limit = iterator.items().iter().any(|item| {
                    !(item.is_collapsible_whitespace
                        || item.type_ == inline_level_iterator::ItemType::AbsolutelyPositionedElement)
                        || item.carries_inline_box_edges()
                        || item.bidi_inline_box_edges.is_some()
                });
                break;
            }
            let Some(item_index) = iterator.next_item_index(item_count) else {
                break;
            };
            let mut item = iterator.take_next_item();
            if let Some(consumed_item_nodes) = consumed_item_nodes.as_mut() {
                consumed_item_nodes.push((item_index, item.node));
            }
            // An inline box that holds no in-flow item is on the line that's current when the items reach it. A box
            // after whitespace that can move to a new line for an emergency break waits for that whitespace.
            // NB: The start edges that collapsed whitespace left for the next item come before that item too.
            let pending_leading_edges =
                item_state.leading_margin + item_state.leading_border + item_state.leading_padding;
            // NB: An empty inline box after a tab is placed after where the tab ends on this line, so the tabs move
            //     there before the boxes are.
            let start_edges_before_transfer =
                pending_leading_edges + item.margin_start + item.border_start + item.padding_start;
            if has_tabs {
                line_builder.note_next_content(iterator.prepared_content(), &item);
                item.place_tabs_at_line_position(iterator.prepared_content(), || {
                    line_builder.inline_position_of_next_content() + start_edges_before_transfer
                });
            }
            let mut place_empty_boxes_after_whitespace = false;
            if iterator.has_empty_inline_boxes() {
                for empty_box in iterator.empty_inline_boxes_before_last_item() {
                    line_builder
                        .add_strut_of_empty_inline_box(empty_box.node, pending_leading_edges + empty_box.leading_edges);
                }
                if item.type_ == inline_level_iterator::ItemType::Text
                    && item.is_whitespace(self, iterator.prepared_content())
                {
                    let style = self.style(self.style_source(item.node));
                    place_empty_boxes_after_whitespace = !item.is_collapsible_whitespace
                        && style.white_space_collapse() == white_space_collapse::BREAK_SPACES
                        && self.overflow_break_applies_to_style(style);
                    if !place_empty_boxes_after_whitespace {
                        let preserved_whitespace_inline_size = if item.is_collapsible_whitespace {
                            CssPixels::default()
                        } else {
                            item.inline_extent()
                        };
                        for empty_box in iterator.empty_inline_boxes_after_last_item() {
                            line_builder.add_strut_of_empty_inline_box(
                                empty_box.node,
                                pending_leading_edges + preserved_whitespace_inline_size + empty_box.leading_edges,
                            );
                        }
                    }
                }
            }
            // NB: The inline boxes around whitespace are on this line whether the whitespace stays there, collapses,
            //     or ends up hanging off the end of the line. Under the line-height quirk, the line builder takes
            //     their line height away unless they have a border or padding at their start or end.
            // NB: A line that breaks at collapsed white space breaks after the white space it collapses into. The
            //     inline boxes that end within that white space are on the line before the break, and the ones that go
            //     on past it are on the line after it, so their struts wait for the line to decide whether it breaks.
            let collapses_where_line_can_break = item.is_collapsible_whitespace
                && item.collapses_into_preceding_space(iterator.prepared_content())
                && self.style(self.style_source(item.node)).text_wrap_mode() == text_wrap_mode::WRAP;
            let next_line_content = if collapses_where_line_can_break {
                iterator.next_line_content_node()
            } else {
                None
            };
            let goes_on_past_item = |box_: Node| {
                next_line_content.is_some_and(|next| self.pass.is_ancestor(box_, next, self.containing_block))
            };
            let strut_start_edges = pending_leading_edges + item.margin_start + item.border_start + item.padding_start;
            if item.is_collapsible_whitespace {
                line_builder.add_struts_of_inline_boxes_around_where(item.node, strut_start_edges, |box_| {
                    !collapses_where_line_can_break || !goes_on_past_item(box_)
                });
            }
            let resume_offset = pending_resume_offset.take();
            if let Some(offset_in_node) = resume_offset
                && item.type_ == inline_level_iterator::ItemType::Text
                && offset_in_node > item.offset_in_node
            {
                let style = self.style(self.parent_node(item.node));
                let text_content = self.pass.text_content(item.node);
                item.drop_prefix_before(
                    iterator.prepared_content(),
                    offset_in_node,
                    &text_content.text,
                    style.letter_spacing().to_double() as f32,
                    style.word_spacing().to_double() as f32,
                );
            }
            let has_leading_edges = item_state.leading_margin != CssPixels::default()
                || item_state.leading_border != CssPixels::default()
                || item_state.leading_padding != CssPixels::default();
            if !has_leading_edges || matches!(line_limit, Some(LineLimit::FirstFormattedLine)) {
                self.current_line_start.set(fragmentation::LinePosition {
                    item_index,
                    offset_in_node: item.offset_in_node,
                });
            }
            let can_break_after_previous_overflow_item =
                std::mem::take(&mut item_state.previous_text_item_allows_overflow_break_after);
            let run_fits_after_previous_whitespace = std::mem::take(&mut item_state.whitespace_measured_next_run);
            // https://drafts.csswg.org/css-text-3/#white-space-phase-2
            // "A sequence of collapsible spaces at the beginning of a line is removed."
            let is_at_start_of_line = || {
                self.line_data().line_boxes.last().is_none_or(|line| {
                    line.has_block_level_box
                        || line
                            .fragments
                            .iter()
                            .all(line_box_fragment::LineBoxFragmentData::is_bidi_inline_edge)
                })
            };

            // Carry the leading edges past floats. Usually no preceding item left any
            // edges to transfer. Bidi edges can remain even when the start sides are zero.
            if item.type_ != inline_level_iterator::ItemType::FloatingElement
                && (has_leading_edges
                    || item_state.leading_right_to_left_end_margin != CssPixels::default()
                    || item_state.bidi_leading_edges_on_left != CssPixels::default()
                    || !item_state.bidi_leading_box_edges.is_empty())
            {
                item.margin_start += std::mem::take(&mut item_state.leading_margin);
                item.border_start += std::mem::take(&mut item_state.leading_border);
                item.padding_start += std::mem::take(&mut item_state.leading_padding);
                item.entered_right_to_left_end_margin +=
                    std::mem::take(&mut item_state.leading_right_to_left_end_margin);
                item.bidi_start_edges_on_left += std::mem::take(&mut item_state.bidi_leading_edges_on_left);
                if !item_state.bidi_leading_box_edges.is_empty() {
                    let leading = &mut item.bidi_inline_box_edges.get_or_insert_default().leading;
                    // The carried edges precede this item's own edges in logical order.
                    item_state.bidi_leading_box_edges.append(leading);
                    std::mem::swap(leading, &mut item_state.bidi_leading_box_edges);
                }
            }

            if item.is_collapsible_whitespace
                && (item.collapses_into_preceding_space(iterator.prepared_content()) || is_at_start_of_line())
            {
                // Nested edges from successive discarded items can share one bidi position.
                if !line_builder.append_inline_box_of_collapsed_whitespace(&mut item, iterator.prepared_content()) {
                    // The whitespace disappears, but the inline boxes that end with it still end on this line.
                    item_state.collapsed_whitespace_node = item.node;
                    item_state.leading_margin += item.margin_start;
                    item_state.leading_border += item.border_start;
                    item_state.leading_padding += item.padding_start;
                    item_state.leading_right_to_left_end_margin += item.entered_right_to_left_end_margin;
                    item_state.bidi_leading_edges_on_left += item.bidi_start_edges_on_left;
                    if let Some(edges) = &mut item.bidi_inline_box_edges {
                        item_state.bidi_leading_box_edges.append(&mut edges.leading);
                    }
                    let zero = CssPixels::default();
                    if item.margin_end != zero || item.border_end != zero || item.padding_end != zero {
                        // NB: A box that ends here started on this line, so its start edges come before its end edges.
                        line_builder.append_start_edges_of_collapsed_whitespace(
                            item.node,
                            std::mem::take(&mut item_state.leading_margin),
                            std::mem::take(&mut item_state.leading_border),
                            std::mem::take(&mut item_state.leading_padding),
                        );
                        item_state.bidi_leading_edges_on_left = CssPixels::default();
                        item_state.bidi_leading_box_edges.clear();
                        line_builder.append_end_edges_of_collapsed_whitespace(
                            item.node,
                            item.margin_end,
                            item.border_end,
                            item.padding_end,
                        );
                    }
                }
                if self.style(self.style_source(item.node)).text_wrap_mode() == text_wrap_mode::WRAP {
                    let next_inline_size = iterator.next_inline_run_size(self).unwrap_or_default();
                    if next_inline_size > CssPixels::default() {
                        // NB: The start edges that the white space leaves for the next item go on its line with it.
                        let leading_edges =
                            item_state.leading_margin + item_state.leading_border + item_state.leading_padding;
                        line_builder.prepare_to_append_inline_content();
                        if line_builder.break_if_needed(leading_edges + next_inline_size)
                            && matches!(line_limit, Some(LineLimit::FirstFormattedLine))
                        {
                            self.set_current_line_start_offset(item_index + 1, 0);
                        }
                    }
                }
                if collapses_where_line_can_break {
                    line_builder.add_struts_of_inline_boxes_around_where(
                        item.node,
                        strut_start_edges,
                        goes_on_past_item,
                    );
                }
                continue;
            }

            match item.type_ {
                inline_level_iterator::ItemType::InlineEdge => {
                    if self.stops_at_line_clamp_point(line_builder, &mut state_at_clamp_point) {
                        break;
                    }
                    line_builder.append_inline_edge(&mut item, iterator.prepared_content());
                }
                inline_level_iterator::ItemType::ForcedBreak => {
                    line_builder.append_start_edges_of_collapsed_whitespace(
                        item_state.collapsed_whitespace_node,
                        item.margin_start,
                        item.border_start,
                        item.padding_start,
                    );
                    self.current_line_start.set(fragmentation::LinePosition {
                        item_index: item_index + 1,
                        offset_in_node: 0,
                    });
                    let continuation = iterator.next_unbreakable_run_inline_size(self).map(|inline_size| {
                        if self.style(self.containing_block).text_wrap_mode() == text_wrap_mode::WRAP {
                            return inline_size;
                        }
                        match iterator.next_line_content_item() {
                            // Like the first line of a nowrap block, nowrap text can overflow a line beside a float.
                            Some(next)
                                if next.type_ == inline_level_iterator::ItemType::Text
                                    && self.style(self.parent_node(next.node)).text_wrap_mode()
                                        != text_wrap_mode::WRAP =>
                            {
                                CssPixels::default()
                            }
                            Some(next) if next.type_ == inline_level_iterator::ItemType::Element => iterator
                                .next_unbreakable_run_inline_size_without_preserved_trailing_spaces(self)
                                .unwrap_or_default(),
                            _ => inline_size,
                        }
                    });
                    let position = iterator.forced_break_position(&item);
                    line_builder.add_struts_of_inline_boxes_around(position.node, CssPixels::default());
                    line_builder.set_bidi_paragraph_direction(&item, iterator.prepared_content());
                    line_builder.break_line(line_builder::ForcedBreak::Yes, Some(position), continuation);
                    if !item.node.is_invalid() && self.clear_floating_boxes(item.node) {
                        line_builder.did_introduce_clearance(self.block_axis_float_clearance.get());
                        self.reset_parent_margin_state();
                    }
                }
                inline_level_iterator::ItemType::Ruby => {
                    line_builder.prepare_to_append_inline_content();
                    // https://drafts.csswg.org/css-ruby-1/#line-breaks
                    // Whenever ruby breaks across lines, ruby annotations must stay with their respective ruby bases.
                    // AD-HOC: Keep each pair intact until both levels can be fragmented at matching break points.
                    if item.can_break_before
                        || self
                            .line_data()
                            .line_boxes
                            .last()
                            .is_none_or(|line| self.base_level_is_empty_or_ends_in_whitespace_that_wraps(line))
                    {
                        line_builder.break_if_needed(iterator.unbreakable_run_inline_size(self, &item, false));
                        line_builder.note_soft_wrap_opportunity();
                    }
                    if self.stops_at_line_clamp_point(line_builder, &mut state_at_clamp_point) {
                        break;
                    }
                    if !line_builder.only_finds_line_breaks() {
                        item.for_each_atomic_inline(&mut |node| {
                            let insets = self.compute_inset(node);
                            self.update_placed_atomic_inline(node, |placed| placed.with_in_flow_box_insets(insets));
                        });
                    }
                    line_builder.append_ruby(item.take_ruby_column(), &item, iterator.prepared_content());
                }
                inline_level_iterator::ItemType::Element => {
                    line_builder.prepare_to_append_inline_content();
                    if shares_items || float_fit_trial {
                        let cells = if self.laid_out_atomic_inline(item.node) {
                            self.placed_atomic_inline(item.node).geometry.cells
                        } else {
                            let cells = self.hold_atomic_inline(item.node);
                            self.dimension_box_on_line(item.node, cells).1
                        };
                        item.set_box_cells(cells);
                    }
                    if !line_builder.only_finds_line_breaks() {
                        let insets = self.compute_inset(item.node);
                        self.update_placed_atomic_inline(item.node, |placed_child| {
                            placed_child.with_in_flow_box_insets(insets)
                        });
                    }
                    if item.can_break_before
                        || (line_builder.current_line_is_empty()
                            && self.style(self.containing_block).text_wrap_mode() == text_wrap_mode::WRAP)
                    {
                        // NB: The box goes on the line with whatever can't be broken from it after it, such as a box in
                        //     the same nowrap inline box. A box by itself needs only its advance, which a negative end
                        //     margin reduces.
                        let box_inline_size = item.margin_start + item.border_box_inline_size() + item.margin_end;
                        let needed_inline_size = if iterator.next_line_content_continues_run(self) {
                            iterator
                                .unbreakable_run_inline_size(self, &item, false)
                                .max(box_inline_size)
                        } else {
                            box_inline_size
                        };
                        line_builder.break_if_needed(needed_inline_size);
                        line_builder.note_soft_wrap_opportunity();
                    }
                    if self.stops_at_line_clamp_point(line_builder, &mut state_at_clamp_point) {
                        break;
                    }
                    line_builder.append_box(&mut item, iterator.prepared_content());
                }
                inline_level_iterator::ItemType::BlockLevelBox => {
                    item_state.leading_margin += item.margin_start;
                    item_state.leading_border += item.border_start;
                    item_state.leading_padding += item.padding_start;
                    item_state.leading_right_to_left_end_margin += item.entered_right_to_left_end_margin;
                    item_state.bidi_leading_edges_on_left += item.bidi_start_edges_on_left;
                    if let Some(edges) = &mut item.bidi_inline_box_edges {
                        item_state.bidi_leading_box_edges.append(&mut edges.leading);
                    }
                    // https://drafts.csswg.org/css2/#anonymous-block-level
                    // NB: The inline boxes around the block-level box are broken around it, so they're on the line
                    //     before it and on the line after it.
                    line_builder.add_struts_of_inline_boxes_around(item.node, CssPixels::default());
                    line_builder.finish_current_line_before_block_level_box();
                    if float_fit_trial {
                        break;
                    }
                    needs_float_fitting = true;
                    if self.stops_at_line_clamp_point(line_builder, &mut state_at_clamp_point) {
                        break;
                    }
                    let relative_insets = self.relative_insets_of_inline_ancestors(self.pass.parent(item.node));
                    let fragments_lines = self.fragments_lines.get();
                    let position = fragmentation::LinePosition {
                        item_index,
                        offset_in_node: item.offset_in_node,
                    };
                    let continuation = self
                        .interrupting_child_to_resume
                        .borrow_mut()
                        .take_if(|token| token.node == item.node);
                    if fragments_lines && self.parent.is_early_break_target(item.node) {
                        let line_index = line_builder.line_index_for_block_level_box();
                        interrupted_at = Some((line_index, position, continuation));
                        break;
                    }
                    let outcome = self.parent.layout_interrupting_block_inside_inline_context(
                        self.run,
                        item.node,
                        self.block_container,
                        self.input.clone(),
                        self.containing_block_position_in_bfc_root,
                        line_builder,
                        state_at_clamp_point.is_some(),
                        if relative_insets.found_fragmented_inline_node {
                            FfiCssPixelPoint {
                                x: relative_insets.offset_x,
                                y: relative_insets.offset_y,
                            }
                        } else {
                            FfiCssPixelPoint::default()
                        },
                        fragments_lines,
                        resume_offset.is_some() && continuation.is_none(),
                        continuation,
                    );
                    self.margins_collapse_through_interrupting_blocks
                        .borrow_mut()
                        .insert(item.node, outcome.collapses_through);
                    line_builder.add_struts_of_inline_boxes_around(item.node, CssPixels::default());
                    if fragments_lines {
                        self.line_data_mut().line_boxes[outcome.line_index].start = position;
                        if let Some(placement) = outcome.placement {
                            interrupting_blocks.push((outcome.line_index, placement));
                        }
                        if let Some(continuation) = outcome.continuation {
                            interrupted_at = Some((outcome.line_index, position, Some(continuation)));
                            break;
                        }
                        let next_line = &mut self.line_data_mut().line_boxes[outcome.line_index + 1];
                        next_line.start = fragmentation::LinePosition {
                            item_index: item_index + 1,
                            offset_in_node: 0,
                        };
                    }
                }
                inline_level_iterator::ItemType::AbsolutelyPositionedElement => {
                    if !self.facts(item.node).is_box() {
                        continue;
                    }
                    if state_at_clamp_point.is_some() {
                        items_after_clamp_point.push((item.type_, item.node));
                        continue;
                    }
                    let preceded = item.preceded_by_unattached_inline_start_edges
                        || item.margin_start != CssPixels::default()
                        || item.border_start != CssPixels::default()
                        || item.padding_start != CssPixels::default();
                    line_builder.append_start_edges_of_collapsed_whitespace(
                        item_state.collapsed_whitespace_node,
                        item.margin_start,
                        item.border_start,
                        item.padding_start,
                    );
                    line_builder.append_static_position_marker(item.node, preceded);
                    absolute_boxes.push(item.node);
                }
                inline_level_iterator::ItemType::FloatingElement => {
                    let mut fragment_facts = run_state::FragmentFactsDecidedByParent::default();
                    if state_at_clamp_point.is_some() {
                        fragment_facts.show.hide_after_clamp_point();
                    }
                    let after_last_formatted_line = self.text_box_trim_sides.end
                        && iterator.items().len()
                            <= *trailing_items_without_formatted_line_content
                                .get_or_insert_with(|| iterator.trailing_items_without_formatted_line_content());
                    self.lay_out_float_on_line(
                        &item,
                        item_index,
                        line_builder,
                        after_last_formatted_line,
                        iterator.next_unbreakable_run_inline_size(self).unwrap_or_default(),
                        fragment_facts,
                    );
                }
                inline_level_iterator::ItemType::Text => {
                    line_builder.prepare_to_append_inline_content();
                    // https://drafts.csswg.org/css-text-3/#white-space-phase-2
                    // "each preserved tab is rendered as a horizontal shift that lines up the start edge of the next
                    // glyph with the next tab stop."
                    // NB: Where the item starts on its line decides where its tabs end: on the line it would join, for
                    //     the measurements that decide where the line breaks, and then on the line it does join.
                    // NB: The item's start edges took the leading edges that collapsed whitespace left for it.
                    let start_edges = item.margin_start + item.border_start + item.padding_start;
                    if has_tabs {
                        item.place_tabs_at_line_position(iterator.prepared_content(), || {
                            line_builder.inline_position_of_next_content() + start_edges
                        });
                    }
                    let style = match last_text_style {
                        Some((node, style)) if node == item.node => style,
                        _ => {
                            let style = self.style(self.parent_node(item.node));
                            last_text_style = Some((item.node, style));
                            style
                        }
                    };
                    let mut wrapping_word = false;
                    if style.text_wrap_mode() == text_wrap_mode::WRAP {
                        let hanging_inline_size = if iterator.next_line_content_continues_run(self) {
                            CssPixels::default()
                        } else {
                            item.hanging_ideographic_whitespace_inline_size(style)
                        };
                        let hangs_in_full = hanging_inline_size > CssPixels::default()
                            && item.is_hanging_ideographic_whitespace(style)
                            && !item.carries_inline_box_edges();
                        let is_whitespace = item.is_whitespace(self, iterator.prepared_content());
                        wrapping_word = !is_whitespace && item.trailing_whitespace.length_in_code_units == 0;
                        let line_ends_in_whitespace = || {
                            self.line_data()
                                .line_boxes
                                .last()
                                .is_some_and(|line| line_builder.line_is_empty_or_ends_in_whitespace_that_wraps(line))
                        };
                        let opportunity = if hangs_in_full {
                            TextItemWrapOpportunity::None
                        } else {
                            self.text_item_wrap_opportunity(
                                iterator.prepared_content(),
                                &item,
                                style,
                                is_whitespace,
                                || {
                                    inline_level_iterator::whitespace_and_sequence_inline_size(
                                        self,
                                        iterator.prepared_content(),
                                        &item,
                                        iterator.items(),
                                    )
                                },
                                line_ends_in_whitespace,
                                can_break_after_previous_overflow_item,
                            )
                        };
                        let overflow_break_allowed =
                            !is_whitespace && !hangs_in_full && self.overflow_break_applies_to_style(style);
                        let has_soft_wraps = !hangs_in_full && item.has_soft_wraps(iterator.prepared_content());
                        match opportunity {
                            TextItemWrapOpportunity::BeforeWhitespaceSequence(sequence_inline_size) => {
                                // https://drafts.csswg.org/css-text-3/#white-space-phase-2
                                // "If 'white-space' is set to 'pre-wrap', the UA must (unconditionally) hang this
                                // sequence, unless the sequence is followed by a forced line break"
                                let whitespace_extent = item.inline_extent();
                                if !item.is_collapsible_whitespace {
                                    line_builder.set_hanging_whitespace_inline_size(whitespace_extent);
                                }
                                // NB: The white space ends the line it breaks, and so do the inline boxes that end with it.
                                line_builder.set_end_edges_of_whitespace_at_break(
                                    item.margin_end + item.border_end + item.padding_end,
                                );
                                let broke_line = if iterator
                                    .next_non_whitespace_text_allows_overflow_break(self, item.node, style)
                                {
                                    line_builder.break_if_needed_before_overflow_breakable_item(sequence_inline_size)
                                } else {
                                    // NB: The white space stays at the end of this line, so a line past floats has to
                                    //     fit only what follows it.
                                    let after_whitespace = sequence_inline_size - whitespace_extent;
                                    line_builder
                                        .break_if_needed_sized_by(sequence_inline_size, &mut |_| after_whitespace)
                                };
                                line_builder.set_hanging_whitespace_inline_size(CssPixels::default());
                                line_builder.set_end_edges_of_whitespace_at_break(CssPixels::default());
                                if broke_line {
                                    line_builder.set_trailing_whitespace_on_previous_line(&item);
                                    let next_line_start = fragmentation::LinePosition {
                                        item_index: item_index + 1,
                                        offset_in_node: 0,
                                    };
                                    self.current_line_start.set(next_line_start);
                                    if let Some(line) = self.line_data_mut().line_boxes.last_mut() {
                                        line.start = next_line_start;
                                    }
                                    continue;
                                }
                                item_state.whitespace_measured_next_run = true;
                            }
                            TextItemWrapOpportunity::BeforeText
                            | TextItemWrapOpportunity::AfterOverflowBreakableText => {
                                // Measuring the first segment can require reshaping the word. Even
                                // with soft wraps there is no break before it on an empty line
                                // unobstructed by floats. Splitting inside the word comes below.
                                let measure_run = (has_soft_wraps
                                    || (!is_whitespace && !run_fits_after_previous_whitespace))
                                    && line_builder.can_break_before_next_item();
                                let unbreakable_run_inline_size = if measure_run {
                                    let stop_at_overflow_breakable_text = opportunity
                                        == TextItemWrapOpportunity::AfterOverflowBreakableText
                                        || line_builder.current_line_is_empty();
                                    iterator.unbreakable_text_run_inline_size(
                                        self,
                                        &item,
                                        style,
                                        stop_at_overflow_breakable_text,
                                    )
                                } else {
                                    item.inline_extent() - hanging_inline_size
                                };
                                if overflow_break_allowed {
                                    line_builder
                                        .break_if_needed_before_overflow_breakable_item(unbreakable_run_inline_size);
                                } else {
                                    // NB: Lines past floats start elsewhere, which moves tabs that start the item.
                                    let prepared = iterator.prepared_content();
                                    line_builder.break_if_needed_sized_by(
                                        unbreakable_run_inline_size,
                                        &mut |position| {
                                            unbreakable_run_inline_size - item.inline_size
                                                + item.inline_size_with_tabs_at(prepared, position + start_edges)
                                        },
                                    );
                                }
                                line_builder.note_soft_wrap_opportunity();
                            }
                            TextItemWrapOpportunity::None => {}
                        }
                        // https://drafts.csswg.org/css-text-4/#overflow-wrap-property
                        // A preserved space is also a typographic character unit for emergency wrapping.
                        if opportunity == TextItemWrapOpportunity::None
                            && is_whitespace
                            && style.white_space_collapse() == white_space_collapse::BREAK_SPACES
                            && self.overflow_break_applies_to_style(style)
                            && !item.continues_grapheme(iterator.prepared_content())
                            && !line_builder.current_line_is_empty()
                        {
                            let extent = inline_level_iterator::inline_extent([&item]);
                            if line_builder
                                .remaining_inline_size_for_overflow_break()
                                .is_some_and(|remaining| extent > remaining)
                            {
                                let prepared = iterator.prepared_content();
                                let mut extent_at = |position| {
                                    extent - item.inline_size
                                        + item.inline_size_with_tabs_at(prepared, position + start_edges)
                                };
                                line_builder.break_line_sized_by(
                                    line_builder::ForcedBreak::No,
                                    None,
                                    Some(extent),
                                    Some(&mut extent_at),
                                );
                                if line_limit.as_mut().is_some_and(|limit| limit.is_reached(self)) {
                                    stopped_at_line_limit = true;
                                    break;
                                }
                            }
                        }
                        if overflow_break_allowed || has_soft_wraps {
                            if self.break_overflowing_text_item(
                                line_builder,
                                iterator,
                                &mut item,
                                style,
                                item_index,
                                opportunity != TextItemWrapOpportunity::None,
                                line_limit.as_mut(),
                                &mut state_at_clamp_point,
                            ) {
                                stopped_at_line_limit = true;
                                break;
                            }
                            item_state.previous_text_item_allows_overflow_break_after = overflow_break_allowed;
                        }
                    } else if item.can_break_before
                        || can_break_after_previous_overflow_item
                        || (line_builder.current_line_is_empty()
                            && self.style(self.containing_block).text_wrap_mode() == text_wrap_mode::WRAP)
                    {
                        line_builder.break_if_needed(iterator.unbreakable_text_run_inline_size(
                            self,
                            &item,
                            style,
                            !item.can_break_before,
                        ));
                        line_builder.note_soft_wrap_opportunity();
                    }
                    if LineLimit::first_formatted_line_is_finished(&mut line_limit, self) {
                        stopped_at_line_limit = true;
                        break;
                    }
                    if self.stops_at_line_clamp_point(line_builder, &mut state_at_clamp_point) {
                        break;
                    }
                    if has_tabs {
                        item.place_tabs_at_line_position(iterator.prepared_content(), || {
                            line_builder.inline_position_of_next_content() + start_edges
                        });
                    }
                    line_builder.append_text_item(&mut item, iterator.prepared_content(), style);
                    if place_empty_boxes_after_whitespace {
                        for empty_box in iterator.empty_inline_boxes_after_last_item() {
                            line_builder.add_strut_of_empty_inline_box(empty_box.node, empty_box.leading_edges);
                        }
                    }
                    // The last word leaves the same state as this one, including the opportunity
                    // for a break after overflow-breakable text.
                    // NB: With line-break: anywhere, a preserved space can wrap away from the word before it.
                    if can_append_fitting_words
                        && wrapping_word
                        && iterator.items().len() >= 2
                        && style.line_break() != line_break::ANYWHERE
                    {
                        self.append_fitting_words(iterator, line_builder, item.node, style, item_index);
                    }
                }
            }
        }
        if interrupted_at.is_none()
            && !(stopped_at_line_limit && matches!(line_limit, Some(LineLimit::FirstFormattedLine)))
            && iterator.items().is_empty()
            && !line_limit
                .as_ref()
                .is_some_and(|limit| limit.clamp_probe_is_past_budget(self))
        {
            for empty_box in iterator.empty_inline_boxes_after_last_item() {
                line_builder.add_strut_of_empty_inline_box(
                    empty_box.node,
                    item_state.leading_margin
                        + item_state.leading_border
                        + item_state.leading_padding
                        + empty_box.leading_edges,
                );
            }
            line_builder.append_start_edges_of_collapsed_whitespace(
                item_state.collapsed_whitespace_node,
                item_state.leading_margin,
                item_state.leading_border,
                item_state.leading_padding,
            );
            line_builder.keep_line_of_collapsed_whitespace_edges();
        }
        BrokenLines {
            absolute_boxes,
            state_at_clamp_point,
            items_after_clamp_point,
            stopped_at_line_limit,
            consumed_item_nodes,
            interrupting_blocks,
            interrupted_at,
            item_state,
        }
    }

    fn lay_out_float_on_line(
        &self,
        item: &inline_level_iterator::Item,
        item_index: usize,
        line_builder: &mut line_builder::LineBuilder<'_, '_>,
        after_last_formatted_line: bool,
        next_unbreakable_run: CssPixels,
        fragment_facts: run_state::FragmentFactsDecidedByParent,
    ) {
        line_builder.commit_pending_margin_before_float();
        self.clear_floating_boxes(item.node);
        line_builder.set_unbreakable_run_inline_size_interrupted_by_float(next_unbreakable_run);
        let holds_float_for_start_trim = self.run.fragmentainer.is_none()
            && !self.parent.has_line_clamp()
            && self.style(self.containing_block).writing_mode() == crate::css::css_enums::writing_mode::HORIZONTAL_TB
            && line_builder.note_inline_float(after_last_formatted_line);
        if line_builder.only_finds_line_breaks() {
            if !self.floats_laid_out_ahead_of_lines.borrow().contains_key(&item.node) {
                let laid_out_float = self.lay_out_float_ahead_of_its_position(item.node);
                self.floats_laid_out_ahead_of_lines
                    .borrow_mut()
                    .insert(item.node, laid_out_float);
            }
            let cells = self
                .floats_laid_out_ahead_of_lines
                .borrow()
                .get(&item.node)
                .expect("floats among balanced lines are laid out ahead of them")
                .cells;
            self.parent.add_float_for_finding_line_breaks(
                item.node,
                &cells,
                self.block_container,
                self.input.clone(),
                self.containing_block_position_in_bfc_root,
                line_builder,
                self.fragments_lines.get(),
            );
            return;
        }
        let laid_out_ahead = self.floats_laid_out_ahead_of_lines.borrow_mut().remove(&item.node);
        let laid_out_float = laid_out_ahead.unwrap_or_else(|| self.lay_out_float_ahead_of_its_position(item.node));
        if holds_float_for_start_trim {
            let positioned = self.parent.position_inline_float(
                laid_out_float,
                self.block_container,
                self.input.clone(),
                self.containing_block_position_in_bfc_root,
                line_builder,
            );
            self.floats_pending_start_trim
                .borrow_mut()
                .push((positioned, fragment_facts));
            line_builder.recalculate_available_space();
            return;
        }
        if self.fragments_lines.get() {
            let (positioned, deferred) = self.parent.position_inline_float_in_column(
                laid_out_float,
                self.block_container,
                self.input.clone(),
                self.containing_block_position_in_bfc_root,
                line_builder,
            );
            if deferred {
                self.deferred_float_items.borrow_mut().push((item_index, item.node));
                if let Some(fragments) = self.run.fragments {
                    fragments.discard_unplaced_subtree(item.node, positioned.laid_out_float.fragment_arrival);
                }
            } else {
                self.positioned_floats.borrow_mut().push((item_index, positioned));
            }
            return;
        }
        let (insets, _, _) = self.parent.position_laid_out_float(
            self.run,
            laid_out_float,
            self.block_container,
            self.input.clone(),
            self.containing_block_position_in_bfc_root,
            CssPixels::default(),
            Some(&mut *line_builder),
            fragment_facts,
        );
        self.used_insets_of_floats
            .borrow_mut()
            .insert(item.node, insets.used_insets.unwrap_or_default());
    }

    fn first_line_font(
        &self,
        iterator: &inline_level_iterator::InlineLevelIterator,
    ) -> Option<crate::css::computed_value_views::ComputedValuesView<'context>> {
        if self.parent.has_line_clamp() || !iterator.entered_inline_boxes().is_empty() {
            return None;
        }
        self.pass
            .arena()
            .first_line_style(self.containing_block)
            .filter(|pseudo| {
                pseudo.font() != self.style(self.containing_block).font()
                    && iterator.items().iter().all(|item| {
                        use inline_level_iterator::ItemType;
                        match item.type_ {
                            ItemType::Text => self.parent_node(item.node) == self.containing_block,
                            ItemType::ForcedBreak => true,
                            _ => false,
                        }
                    })
            })
    }

    pub(crate) fn generate_line_boxes(&mut self, mut iterator: inline_level_iterator::InlineLevelIterator) {
        self.fragmented_inlines_in_pre_order = iterator.fragmented_inlines_in_pre_order(self);
        self.line_root_has_continuation.set(false);
        self.ends_column_at_line_break.set(false);
        let fragmentation = self.parent.line_root_fragmentation(self.containing_block);
        let resume = fragmentation.as_ref().and_then(|fragmentation| fragmentation.resume);
        self.fragments_lines
            .set(fragmentation.is_some() && !self.parent.has_line_clamp());
        let facts = self.facts(self.containing_block);
        self.fragment_trim_sides = if self.fragments_lines.get()
            && (facts.lays_out_in_columns()
                || facts.computed_values_view_if_styled().is_some_and(|style| {
                    style.misc_layout().box_decoration_break == crate::css::css_enums::box_decoration_break::CLONE
                })) {
            TextBoxTrimSides::of_style(self.style(self.containing_block))
        } else {
            TextBoxTrimSides::default()
        };
        self.trims_column_end_at_line_break = self.fragments_lines.get() && self.can_trim_column_end_at_line_break();
        if self.fragments_lines.get()
            && !self.fragment_trim_sides.start
            && fragmentation
                .as_ref()
                .is_some_and(|fragmentation| self.trims_start_of_resumed_column(fragmentation))
        {
            self.fragment_trim_sides.start = true;
            self.text_box_trim_sides.start = true;
        }
        self.interrupting_child_to_resume.replace(
            fragmentation
                .as_ref()
                .and_then(|state| state.interrupting_child.clone()),
        );
        let optimizes_line_breaks = self.can_optimize_line_breaks(&iterator, fragmentation.as_ref());
        let first_line_font = (!optimizes_line_breaks && fragmentation.is_none())
            .then(|| self.first_line_font(&iterator))
            .flatten();
        let first_line_items = first_line_font.map(|font| {
            inline_level_iterator::InlineLevelIterator::for_first_line(
                self,
                font,
                inline_level_iterator::AtomicInlineSizing::Layout,
            )
        });
        // NB: A reused first line box keeps the outside marker it was laid out with, and a reused line keeps how
        //     text-box-trim trimmed it.
        let (reused_lines, reused_item_count) = if self.parent.has_line_clamp()
            || first_line_items.is_some()
            || self.text_box_trim_sides.start
            || self.measures_line_end_trim()
            || resume.is_some()
            || optimizes_line_breaks
            || self.parent.pending_outside_marker_line().is_some()
            || self.facts(self.containing_block).is_list_item_box()
        {
            Default::default()
        } else {
            self.parent
                .previous_line_data
                .as_deref()
                .map(|previous| self.reusable_atomic_line_prefix(previous, &iterator))
                .unwrap_or_default()
        };
        {
            let mut data = self.line_data_mut();
            data.line_boxes = reused_lines;
            data.inline_box_pieces.clear();
            data.lines_after_clamp_point_rect = None;
            data.inline_box_rects_after_clamp = None;
        }
        let item_count = iterator.items().len();
        let start_item_index = resume.map_or(reused_item_count, |resume| resume.item_index.min(item_count));
        let shares_items = iterator.shares_items();
        let atomic_inlines = |items: &[inline_level_iterator::Item]| {
            let mut nodes = Vec::new();
            for item in items {
                item.for_each_atomic_inline(&mut |node| nodes.push(node));
            }
            nodes
        };
        let skipped_atomic_inlines = if resume.is_some() && !shares_items {
            atomic_inlines(&iterator.items()[..start_item_index])
        } else {
            Vec::new()
        };
        let pending_resume_offset = resume.map(|resume| resume.offset_in_node);
        self.inline_boxes_continued_from_previous_fragment = {
            let (before, after) = iterator.items().split_at(start_item_index.min(item_count));
            let has_node = |item: &&inline_level_iterator::Item| !item.node.is_invalid();
            let left_fragment = |item: &&inline_level_iterator::Item| {
                has_node(item)
                    && item.type_ != inline_level_iterator::ItemType::ForcedBreak
                    && item.type_ != inline_level_iterator::ItemType::AbsolutelyPositionedElement
                    && !item.is_collapsible_whitespace
            };
            match after.first() {
                Some(item)
                    if self.interrupting_child_to_resume.borrow().is_some()
                        || pending_resume_offset.is_some_and(|offset| offset > item.offset_in_node) =>
                {
                    self.fragmented_inline_ancestors(item.node)
                }
                _ if resume.is_some() => match (before.iter().rev().find(left_fragment), after.iter().find(has_node)) {
                    (Some(before), Some(after)) => self.fragmented_inline_ancestors_spanning(before.node, after.node),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            }
        };
        let resumes_after_forced_break = resume.is_some()
            && start_item_index > 0
            && iterator.items()[start_item_index - 1].type_ == inline_level_iterator::ItemType::ForcedBreak;
        let deferred_floats = fragmentation
            .as_ref()
            .map(|fragmentation| fragmentation.deferred_floats.as_slice())
            .unwrap_or_default();
        let mut float_indices = HashMap::default();
        if !deferred_floats.is_empty() {
            for (index, item) in iterator.items().iter().enumerate() {
                if item.type_ == inline_level_iterator::ItemType::FloatingElement {
                    float_indices.entry(item.node).or_insert(index);
                }
            }
        }
        let resumed_floats: Vec<_> = deferred_floats
            .iter()
            .map(|&node| {
                let index = *float_indices
                    .get(&node)
                    .expect("a deferred float is present in the resumed inline items");
                (index, iterator.items()[index].clone())
            })
            .collect();
        let preceding_break = resumes_after_forced_break.then(|| iterator.items()[start_item_index - 1].node);
        iterator.skip_items(start_item_index);
        // NB: Trials to balance the lines move the start of the current line, so balance before the lines start.
        let wrap_reductions = if optimizes_line_breaks
            && (!self.parent.has_line_clamp() || self.paragraph_fits_before_clamp(&iterator))
        {
            let pretty = self.style(self.containing_block).text_wrap_style() == text_wrap_style::PRETTY;
            if !pretty {
                self.lay_out_floats_ahead_of_lines(&iterator);
            }
            self.wrap_reductions(&iterator, pretty)
        } else {
            Vec::new()
        };
        self.current_line_start.set(fragmentation::LinePosition {
            item_index: start_item_index,
            offset_in_node: pending_resume_offset.unwrap_or_default(),
        });
        let reused_line_count = self.line_data().line_boxes.len();
        let mut line_builder = if let Some(font) = first_line_font {
            line_builder::LineBuilder::new_with_first_line_font(self, font)
        } else if resume.is_some() {
            line_builder::LineBuilder::new_for_continuation(self, resumes_after_forced_break)
        } else if reused_line_count == 0 {
            line_builder::LineBuilder::new(self)
        } else {
            line_builder::LineBuilder::new_after_reused_lines(self)
        };
        line_builder.set_wrap_reductions(wrap_reductions);

        let mut floating_boxes_after_clamp_point = Vec::new();
        let floating_box_count_before_lines = self.parent.floating_box_count();
        let line_limit = fragmentation
            .as_ref()
            .filter(|_| !self.parent.has_line_clamp())
            .and_then(|fragmentation| fragmentation.block_size)
            .filter(|_| self.fragments_lines.get())
            .map(|block_size| {
                LineLimit::Fragmentainer(FragmentainerLineLimit {
                    block_size,
                    widows: self.style(self.containing_block).widows().max(1) as usize,
                    checked_line_count: 0,
                    lines_past_end: 0,
                    minimum_line_block_size: None,
                })
            });
        for (index, item) in resumed_floats {
            self.lay_out_float_on_line(
                &item,
                index,
                &mut line_builder,
                false,
                CssPixels::default(),
                Default::default(),
            );
        }
        if let Some(node) = preceding_break
            && !node.is_invalid()
            && self.clear_floating_boxes(node)
        {
            line_builder.did_introduce_clearance(self.block_axis_float_clearance.get());
            self.reset_parent_margin_state();
        }
        let consumed_item_nodes = (self.run.fragmentainer.is_some()
            && self.run.fragments.is_some()
            && !iterator.entered_inline_boxes().is_empty())
        .then(Vec::new);
        let broken = if let Some(mut first_items) = first_line_items {
            let before_first_line = self.state_before_finding_line_breaks();
            let positions: Vec<_> = first_items
                .items()
                .iter()
                .map(|item| first_items.item_source(item))
                .collect();
            let mut first = self.break_items_into_lines(
                &mut first_items,
                &mut line_builder,
                positions.len(),
                None,
                Some(LineLimit::FirstFormattedLine),
                None,
            );
            let position = self.current_line_start.get();
            if !first.stopped_at_line_limit {
                first
            } else if let Some((index, offset)) = if position.item_index == positions.len() {
                Some((item_count, 0))
            } else {
                positions.get(position.item_index).and_then(|&(type_, node, start)| {
                    iterator.position_for_source(type_, node, position.offset_in_node.max(start))
                })
            } {
                iterator.skip_items(index);
                let start = fragmentation::LinePosition {
                    item_index: index,
                    offset_in_node: offset,
                };
                self.current_line_start.set(start);
                if let Some(line) = self.line_data_mut().line_boxes.last_mut() {
                    line.start = start;
                }
                let mut rest = self.break_items_into_lines_with_float_fitting(
                    &mut iterator,
                    &mut line_builder,
                    item_count,
                    Some(offset),
                    line_limit,
                    consumed_item_nodes,
                    first.item_state,
                    false,
                    None,
                );
                first.absolute_boxes.append(&mut rest.absolute_boxes);
                rest.absolute_boxes = first.absolute_boxes;
                rest
            } else {
                self.restore_state_after_finding_line_breaks(before_first_line);
                self.line_data_mut().line_boxes.clear();
                self.current_line_start.set(fragmentation::LinePosition {
                    item_index: start_item_index,
                    offset_in_node: pending_resume_offset.unwrap_or_default(),
                });
                line_builder = line_builder::LineBuilder::new(self);
                self.break_items_into_lines(
                    &mut iterator,
                    &mut line_builder,
                    item_count,
                    pending_resume_offset,
                    line_limit,
                    consumed_item_nodes,
                )
            }
        } else {
            self.break_items_into_lines(
                &mut iterator,
                &mut line_builder,
                item_count,
                pending_resume_offset,
                line_limit,
                consumed_item_nodes,
            )
        };
        let BrokenLines {
            mut absolute_boxes,
            state_at_clamp_point,
            items_after_clamp_point,
            stopped_at_line_limit,
            consumed_item_nodes,
            interrupting_blocks,
            interrupted_at,
            item_state: _,
        } = broken;

        if let Some(state_at_clamp_point) = state_at_clamp_point {
            line_builder.update_last_line(false);
            for line in &mut self.line_data_mut().line_boxes[state_at_clamp_point.current_line_index..] {
                line.trim_trailing_whitespace();
            }
            let content_inline_size = self.inline_size_of_block_container_holding_lines();
            let mut lines_after_clamp_point_rect = CssPixelRect::default();
            let mut atomic_inlines_after_clamp_point = Vec::new();
            for line in self.line_data().line_boxes[state_at_clamp_point.current_line_index..]
                .iter()
                .filter(|line| !line.is_empty())
            {
                lines_after_clamp_point_rect.unite(line_rect(line, content_inline_size).into());
                for fragment in line.visible_fragments() {
                    let (x, y) = fragment.offset();
                    let relative_insets =
                        self.relative_insets_of_inline_ancestors(self.pass.parent(fragment.layout_node));
                    let position = FfiCssPixelPoint {
                        x: x + relative_insets.offset_x,
                        y: y + relative_insets.offset_y,
                    };
                    // A replaced element counts as atomic even when it's block-level, but a block-level box on a line
                    // interrupted for it was laid out and placed as a block, not as an atomic inline.
                    if fragment.is_atomic_inline && !line.has_block_level_box {
                        atomic_inlines_after_clamp_point.push((fragment.layout_node, position));
                    } else {
                        let (width, height) = fragment.size();
                        lines_after_clamp_point_rect.unite(CssPixelRect::new(position.x, position.y, width, height));
                    }
                }
            }
            {
                let rects = self.collect_clamped_inline_box_rects(state_at_clamp_point.current_line_index);
                let mut data = self.line_data_mut();
                data.lines_after_clamp_point_rect =
                    (!lines_after_clamp_point_rect.is_empty()).then(|| Box::new(lines_after_clamp_point_rect.into()));
                data.inline_box_rects_after_clamp = rects;
                data.line_boxes.truncate(state_at_clamp_point.current_line_index);
                data.line_boxes.push(state_at_clamp_point.current_line);
            }
            line_builder = state_at_clamp_point.line_builder;
            floating_boxes_after_clamp_point = self
                .parent
                .take_floating_boxes_from(state_at_clamp_point.floating_box_count);
            for (node, position) in atomic_inlines_after_clamp_point {
                self.hide_placed_atomic_inline_for_line_clamp(node);
                let fragment_arrival = self.take_atomic_inline_fragment_arrival(node);
                formatting_context::place_child(
                    self.run,
                    node,
                    self.placed_atomic_inline(node),
                    position,
                    None,
                    fragment_arrival,
                );
            }
        }
        if self.parent.line_clamp_reached() {
            let remaining_items = iterator.items().iter().map(|item| (item.type_, item.node));
            for (item_type, node) in items_after_clamp_point.into_iter().chain(remaining_items) {
                if item_type == inline_level_iterator::ItemType::Element {
                    self.hide_atomic_inline(node);
                } else if item_type == inline_level_iterator::ItemType::AbsolutelyPositionedElement
                    && self.facts(node).is_box()
                    && self.line_data().line_boxes.iter().any(|line| {
                        line.visible_fragments().any(|fragment| {
                            self.pass
                                .is_ancestor(self.pass.parent(node), fragment.layout_node, self.containing_block)
                        })
                    })
                {
                    line_builder.append_static_position_marker(node, false);
                    absolute_boxes.push(node);
                }
            }
        }
        if self.parent.has_line_clamp() || !self.bidi_paragraphs.is_empty() {
            line_builder.update_last_line(false);
        }
        let line_count = self.line_data().line_boxes.len();
        for line in &mut self.line_data_mut().line_boxes[reused_line_count..] {
            if !line.bidi_reordered && line.inline_length_before_block_ellipsis.is_none() {
                line.trim_trailing_whitespace();
            }
        }
        if self.text_overflow_applies() {
            for line_index in reused_line_count..line_count {
                if self.line_data().line_boxes[line_index]
                    .inline_length_before_block_ellipsis
                    .is_none()
                {
                    let mut line_data = self.line_data_mut();
                    apply_text_overflow_to_line(&mut line_data.line_boxes[line_index], self);
                }
            }
        }
        if !self.parent.has_line_clamp() {
            line_builder.update_last_line(false);
        }
        self.place_trimmed_start_floats(CssPixels::default());
        let containing_style = self.style(self.containing_block);
        if line_builder::may_justify_lines(containing_style) {
            let line_count = self.line_data().line_boxes.len();
            for index in 0..line_count {
                let uses_last_line_alignment = {
                    let line_data = self.line_data();
                    let line = &line_data.line_boxes[index];
                    line.uses_last_line_alignment.unwrap_or_else(|| {
                        let is_last_line =
                            index + 1 == line_count && line.inline_length_before_block_ellipsis.is_none();
                        is_last_line || line.has_forced_break
                    })
                };
                if line_builder::line_text_align(containing_style, uses_last_line_alignment) != text_align::JUSTIFY {
                    continue;
                }
                apply_to_fragments(
                    containing_style.text_justify(),
                    self.atomic_items_are_right_to_left,
                    &mut self.line_data_mut().line_boxes[index],
                    self,
                );
            }
        }

        if !self.fragment_trim_sides.end
            && !self.trims_column_end_at_line_break
            && self.parent.keeps_column_box_layouts()
            && let Some(last_line) = self.line_data().line_boxes.iter().rfind(|line| !line.is_empty())
        {
            let end_trim = if stopped_at_line_limit || interrupted_at.is_some() {
                CssPixels::default()
            } else {
                self.last_formatted_line_end_trim(&self.line_data().line_boxes)
                    .map_or(CssPixels::default(), |(_, trim)| trim)
            };
            self.parent.note_column_content_block_end(
                self.content_box_position_in_bfc_root().y + last_line.block_end - end_trim,
            );
        }
        let mut lines_are_fragmented = false;
        let mut kept_lines_end = None;
        let mut interrupting_child = None;
        if let Some(fragmentation) = fragmentation {
            let breakable = self.fragments_lines.get();
            let dropped_atomic_inlines = if breakable {
                lines_are_fragmented = true;
                let (dropped_atomic_inlines, next_line_start) =
                    self.keep_lines_of_fragmentainer(&fragmentation, stopped_at_line_limit || interrupted_at.is_some());
                kept_lines_end = next_line_start;
                self.ends_column_at_line_break
                    .set(self.trims_column_end_at_line_break && next_line_start.is_some());
                if let Some((line_index, position, continuation)) = interrupted_at
                    && line_index < self.line_data().line_boxes.len()
                {
                    kept_lines_end = Some(position);
                    if let Some(continuation) = &continuation {
                        self.inline_boxes_continued_in_next_fragment
                            .replace(self.fragmented_inline_ancestors(continuation.node));
                    }
                    interrupting_child = continuation;
                } else if kept_lines_end == fragmentation.resume {
                    interrupting_child = fragmentation.interrupting_child;
                }
                dropped_atomic_inlines
            } else {
                let lines_block_end_in_root = self.content_box_position_in_bfc_root().y
                    + self
                        .line_data()
                        .line_boxes
                        .iter()
                        .rfind(|line| !line.is_empty())
                        .map_or(CssPixels::default(), |line| line.block_end);
                self.parent
                    .note_unbreakable_line_root(self.containing_block, lines_block_end_in_root);
                self.lines_are_unbreakable.set(true);
                Vec::new()
            };
            let unconsumed_atomic_inlines: Vec<Node> =
                if (stopped_at_line_limit || kept_lines_end.is_some()) && !shares_items {
                    atomic_inlines(iterator.items())
                } else {
                    Vec::new()
                };
            if self.run.fragments.is_some() {
                for &node in &skipped_atomic_inlines {
                    self.discard_unplaced_atomic_inline(node);
                }
                for node in dropped_atomic_inlines.into_iter().chain(unconsumed_atomic_inlines) {
                    self.discard_unplaced_atomic_inline(node);
                }
            }
        } else if let Some(last_line) = self.line_data().line_boxes.iter().rfind(|line| !line.is_empty()) {
            let lines_block_end_in_root = self.content_box_position_in_bfc_root().y + last_line.block_end;
            self.parent
                .note_unfragmented_line_root(self.containing_block, lines_block_end_in_root);
        }
        if lines_are_fragmented {
            let kept_line_count = self.line_data().line_boxes.len();
            let mut kept_interruptions = HashSet::default();
            for (line_index, placement) in interrupting_blocks {
                let kept = line_index < kept_line_count;
                if kept {
                    kept_interruptions.insert(placement.node);
                }
                placement.finish(self.run, kept);
            }
            let stop = kept_lines_end.unwrap_or(fragmentation::LinePosition::AFTER_LAST_LINE);
            let positioned_floats = self.positioned_floats.take();
            let kept: HashSet<_> = positioned_floats
                .iter()
                .filter(|(index, _)| *index < stop.item_index)
                .map(|(_, positioned)| positioned.laid_out_float.node)
                .collect();
            self.parent
                .retain_inline_floats(floating_box_count_before_lines, &kept, &kept_interruptions);
            for (index, positioned) in positioned_floats {
                let node = positioned.laid_out_float.node;
                if index < stop.item_index {
                    let (insets, _, _) = self.parent.place_positioned_float(
                        self.run,
                        positioned,
                        self.block_container,
                        Default::default(),
                    );
                    self.used_insets_of_floats
                        .borrow_mut()
                        .insert(node, insets.used_insets.unwrap_or_default());
                } else if let Some(fragments) = self.run.fragments {
                    fragments.discard_unplaced_subtree(node, positioned.laid_out_float.fragment_arrival);
                }
            }
            let deferred: Vec<_> = self
                .deferred_float_items
                .take()
                .into_iter()
                .filter(|&(index, _)| index < stop.item_index)
                .map(|(_, node)| node)
                .collect();
            if kept_lines_end.is_some() || !deferred.is_empty() {
                self.line_root_has_continuation.set(true);
                let stop_token =
                    self.parent
                        .break_line_root_before_line(self.containing_block, stop, deferred, interrupting_child);
                self.fragmentainer_stop_token.replace(stop_token);
            }
        }
        if (self.fragment_trim_sides.end || self.trims_column_end_at_line_break)
            && self.parent.keeps_column_box_layouts()
            && let Some(last_line) = self.line_data().line_boxes.iter().rfind(|line| !line.is_empty())
        {
            let end_trim = if self.fragment_trim_sides.end
                || self.ends_column_at_line_break.get()
                || (self.text_box_trim_sides.end && !self.line_root_has_continuation.get())
            {
                self.last_formatted_line_end_trim(&self.line_data().line_boxes)
                    .map_or(CssPixels::default(), |(_, trim)| trim)
            } else {
                CssPixels::default()
            };
            self.parent.note_column_content_block_end(
                self.content_box_position_in_bfc_root().y + last_line.block_end - end_trim,
            );
        }
        if let Some(consumed_item_nodes) = consumed_item_nodes {
            let present_inline_boxes = lines_are_fragmented.then(|| {
                self.inline_boxes_present_in_lines(
                    iterator.entered_inline_boxes(),
                    &consumed_item_nodes,
                    kept_lines_end,
                    resume.is_none(),
                )
            });
            for &node in iterator.entered_inline_boxes() {
                if present_inline_boxes
                    .as_ref()
                    .is_none_or(|present| present.contains(&node))
                {
                    formatting_context::place_child(
                        self.run,
                        node,
                        self.placed_entered_inline_box(node),
                        FfiCssPixelPoint::default(),
                        None,
                        None,
                    );
                }
            }
        }

        self.place_atomic_inlines();
        self.register_contained_abspos_children(&absolute_boxes, lines_are_fragmented, None);
        // Every piece belongs to an inline box the iterator entered. Without one there are
        // no edges to collect and no inline containing block to find for a positioned box.
        if self.run.fragments.is_some() && !iterator.entered_inline_boxes().is_empty() {
            self.compute_inline_box_pieces();
        }
        line_builder.remove_last_line_if_empty();
        self.parent.append_floating_boxes(floating_boxes_after_clamp_point);
    }

    fn place_atomic_inlines(&self) {
        if self.placed_atomic_inlines.borrow().is_empty() {
            return;
        }
        for (line_index, line) in self.line_data().line_boxes.iter().enumerate() {
            if line.has_block_level_box {
                continue;
            }
            let mirrored_trim_shift = line.mirrored_trim_shift;
            for fragment in &line.fragments {
                if !fragment.is_atomic_inline {
                    continue;
                }
                let (x, y) = fragment.offset();
                // Atomic boxes are painted independently of their line fragments. Apply the inline ancestors'
                // relative insets to their placement as well as to the line data folded below.
                let relative_insets = self.relative_insets_of_inline_ancestors(self.pass.parent(fragment.layout_node));
                let fragment_arrival = self.take_atomic_inline_fragment_arrival(fragment.layout_node);
                let placed_child = self.placed_atomic_inline(fragment.layout_node);
                formatting_context::place_child(
                    self.run,
                    fragment.layout_node,
                    placed_child,
                    FfiCssPixelPoint {
                        x: x + relative_insets.offset_x,
                        y: y + relative_insets.offset_y + mirrored_trim_shift,
                    },
                    Some(used_values::LineBoxFragmentCoordinate {
                        line_box_index: line_index,
                    }),
                    fragment_arrival,
                );
            }
        }
    }

    /// Lay out the markers on an otherwise empty first line, with the usual alignment,
    /// indentation and avoidance of floats. Return the first child after them.
    pub(super) fn place_leading_static_position_markers(self, mut child: Node) -> Node {
        let mut boxes = smallvec::SmallVec::<[Node; 2]>::new();
        while !child.is_invalid() && self.facts(child).is_leading_static_position_marker() {
            boxes.push(child);
            child = self.pass.next_sibling(child);
        }
        self.place_markers_on_empty_line(&boxes);
        child
    }

    fn register_contained_abspos_children(
        &self,
        absolute_boxes: &[Node],
        lines_are_fragmented: bool,
        empty_line_offset: Option<CssPixels>,
    ) {
        if absolute_boxes.is_empty() || self.run.fragments.is_none() {
            return;
        }
        let containing_style = self.style(self.containing_block);
        // Bidi reorders the fragments, but the markers stay in the same order as
        // the boxes. Some markers may be missing after clamping or fragmentation.
        let data = self.line_data();
        let mut markers = data
            .line_boxes
            .iter()
            .flat_map(|line| line.static_position_markers.iter().map(move |marker| (line, marker)))
            .peekable();
        for &box_ in absolute_boxes {
            let mut static_position = abspos_inputs::StaticPositionRect {
                rect: Default::default(),
                inline_alignment: AxisEdge::Start,
                block_alignment: AxisEdge::Start,
                alignment_derives_from_own_computed_values: false,
                inline_safe_fallback: None,
                block_safe_fallback: None,
            };
            let position = empty_line_offset.map(|x| (x, CssPixels::default(), None)).or_else(|| {
                let (line, marker) = markers.next_if(|(_, marker)| marker.box_ == box_)?;
                let (x, y) = marker.offset();
                Some((
                    x,
                    y,
                    marker.preceded_by_in_flow_content.then(|| line.physical_vertical_end()),
                ))
            });
            if let Some((x, y, after_content)) = position {
                if self
                    .facts(box_)
                    .display_before_box_type_transformation_is_block_outside()
                {
                    let inline_size = self.input.containing_block_constraints.inline_basis();
                    static_position.rect.offset.inline_offset = CssPixels::default();
                    static_position.rect.offset.block_offset = after_content.unwrap_or(y);
                    static_position.rect.size.inline_size = inline_size;
                } else {
                    static_position.rect.offset.inline_offset = x;
                    static_position.rect.offset.block_offset = y;
                }
                if containing_style.direction() == direction::RTL {
                    static_position.inline_alignment = AxisEdge::End;
                }
            } else if lines_are_fragmented {
                // Leave this box for a later fragmentainer. Outside fragmentation
                // a box whose marker was clamped keeps the default position.
                continue;
            }
            formatting_context::register_contained_abspos_child(
                &self.pass,
                self.run.fragments,
                self.containing_block,
                box_,
                static_position,
                None,
            );
        }
        debug_assert!(markers.next().is_none(), "static position markers follow box order");
    }

    /// An inline-level absolute box before a block can end up in an anonymous block of its own.
    /// When all the children are such boxes there are no inline edges, struts or breaks to prepare.
    /// Position their markers as on an empty line, including indentation, alignment and floats.
    fn position_children_on_empty_line(&self) -> bool {
        if !self.facts(self.containing_block).is_anonymous()
            || self.run.fragmentainer.is_some()
            || self.parent.has_line_clamp()
            || self.parent.pending_outside_marker_line().is_some()
            || self.text_overflow_applies()
        {
            return false;
        }
        let mut boxes = smallvec::SmallVec::<[Node; 2]>::new();
        for child in self.pass.children(self.containing_block) {
            let facts = self.facts(child);
            if !facts.is_box() || !facts.is_absolutely_positioned() {
                return false;
            }
            boxes.push(child);
        }
        if boxes.is_empty() {
            return false;
        }

        self.place_markers_on_empty_line(&boxes);
        true
    }

    fn place_markers_on_empty_line(&self, boxes: &[Node]) {
        // With only the strut of the block container the first line is also
        // the last, and the indent is its entire advance. Every marker sits
        // there. Record the float read even if no float reaches the line.
        if !self.text_box_trim_sides.start
            && !self.text_box_trim_sides.end
            && !self.facts(self.containing_block).document_in_line_height_quirks_mode()
            && self.parent.pending_outside_marker_line().is_none()
        {
            let style = self.style(self.containing_block);
            let floats = self.intrusion_by_floats_into_containing_block(
                CssPixels::default(),
                style.line_height().max(CssPixels::default()),
            );
            let available = match self.input.available_space.inline_size {
                AvailableSize::Definite(width) => floats.space_left_in(width),
                other => other,
            };
            let indent = TextIndentation::of(style, self.input.containing_block_constraints.inline_basis())
                .indent_of_line(true, false);
            let start = line_builder::aligned_line_start(
                available,
                indent,
                floats.left,
                style.direction(),
                line_builder::line_text_align(style, true),
            );
            let offset = if style.direction() == direction::RTL {
                start
            } else {
                start + indent
            };
            self.register_contained_abspos_children(boxes, false, Some(offset));
            return;
        }

        let mut builder = line_builder::LineBuilder::new(self);
        for &box_ in boxes {
            builder.append_static_position_marker(box_, false);
        }
        builder.update_last_line(false);
        self.register_contained_abspos_children(boxes, false, None);
        builder.remove_last_line_if_empty();
    }

    pub(crate) fn run(&mut self) -> block_formatting_context::ChildrenSummary {
        assert!(self.facts(self.containing_block).children_are_inline());
        if self.position_children_on_empty_line() {
            return block_formatting_context::ChildrenSummary {
                lines: Some(std::mem::take(self.line_data.get_mut())),
                ..Default::default()
            };
        }
        let run = self.run;
        let iterator = match run.fragmentainer.as_ref() {
            Some(fragmentainer) => {
                inline_level_iterator::InlineLevelIterator::new_sharing_items(self, &fragmentainer.inline_items)
            }
            None => inline_level_iterator::InlineLevelIterator::new(self),
        };
        let uses_token_ink_metrics = self.facts(self.containing_block).display().is_math_inside()
            && matches!(
                self.pass.arena().math_layout_kind(self.containing_block),
                math_formatting_context::MathLayoutKind::Token
                    | math_formatting_context::MathLayoutKind::Mtext
                    | math_formatting_context::MathLayoutKind::Mo
            )
            && self
                .pass
                .children(self.containing_block)
                .all(|child| self.facts(child).is_text_node())
            && iterator.contains_only_unbreakable_text(self);
        self.generate_line_boxes(iterator);
        if uses_token_ink_metrics && let [line] = self.line_data.get_mut().line_boxes.as_mut_slice() {
            math_formatting_context::size_token_line_to_ink(line);
        }
        if self.ends_column_at_line_break.get()
            || (self.text_box_trim_sides.end
                && (self.fragment_trim_sides.end || !self.line_root_has_continuation.get()))
        {
            self.trim_block_end_of_last_formatted_line();
        }
        // Every inline box that parents fragments gets a piece.
        if !self.line_data.get_mut().inline_box_pieces.is_empty() {
            self.fold_inline_ancestor_relative_insets_into_line_data();
            self.register_inline_anchor_candidates();
        }
        self.leave_atomic_inlines_without_a_line_unplaced();
        let last_line = self
            .line_data
            .get_mut()
            .line_boxes
            .last()
            .map(line_box::LineBoxData::retained_metrics);
        let containing_style = self.style(self.containing_block);
        let baselines =
            formatting_context::derive_baselines_from_lines(&self.line_data.get_mut().line_boxes, containing_style);
        // https://drafts.csswg.org/css2/#adjoining-margins
        // - no line boxes, no clearance, no padding and no border separate them (Note that certain zero-height line boxes
        //   (see 9.4.2) are ignored for this purpose.)
        // NB: A line box that holds text, or ends with a forced break (not one that holds an interrupting block),
        //     separates them even where it's zero-height, e.g. with a zero font size.
        let has_line_with_text = self.line_data.get_mut().line_boxes.iter().any(|line| {
            (line.has_forced_break && line.block_level_box.is_none())
                || line
                    .fragments
                    .iter()
                    .any(|fragment| fragment.box_cells.is_none() && fragment.text_length_in_code_units > 0)
        });
        block_formatting_context::ChildrenSummary {
            baselines,
            lines: Some(std::mem::take(self.line_data.get_mut())),
            fragmentainer_stop_token: self.fragmentainer_stop_token.take(),
            lines_are_unbreakable: self.lines_are_unbreakable.get(),
            last_line,
            has_child_whose_margins_do_not_collapse_through: has_line_with_text
                || !self.children_let_margins_collapse_through(self.containing_block),
            ..Default::default()
        }
    }

    /// Whether margins collapse through the children of `node`, the containing block or an inline box in it: through
    /// each inline-level box this context holds, and through each block-level box it interrupted its lines for.
    fn children_let_margins_collapse_through(&self, node: Node) -> bool {
        self.pass.children(node).all(|child| {
            let facts = self.facts(child);
            if facts.is_absolutely_positioned() || facts.is_floating() {
                return true;
            }
            // https://drafts.csswg.org/css2/#inline-formatting
            // Line boxes that contain no text, no preserved white space, no inline elements with non-zero margins,
            // padding, or borders or other in-flow content (such as images, inline blocks or inline tables), and do not
            // end with a preserved newline must be treated as zero-height line boxes for the purposes of determining
            // the positions of any elements inside of them, and must be treated as not existing for any other purpose.
            // NB: Only the inline-axis margins, padding, and borders of an inline box count here.
            if !facts.is_box() {
                let Some(sides) = self.entered_inline_box(child) else {
                    return true;
                };
                // NB: The sides of an inline box are relative to the layout frame, whose left and right are the inline
                //     axis in every writing mode.
                let inline_edges = [
                    sides.margin_left,
                    sides.margin_right,
                    sides.border_left,
                    sides.border_right,
                    sides.padding_left,
                    sides.padding_right,
                ];
                return inline_edges.iter().all(|edge| *edge == CssPixels::default())
                    && self.children_let_margins_collapse_through(child);
            }
            let interrupting_block_collapses_through = self
                .margins_collapse_through_interrupting_blocks
                .borrow()
                .get(&child)
                .copied();
            if let Some(collapses_through) = interrupting_block_collapses_through {
                return collapses_through;
            }
            let entered_inline_box = self.entered_inline_box(child);
            if entered_inline_box.is_none() && !self.laid_out_atomic_inline(child) {
                return true;
            }
            // NB: clear applies only to block-level boxes, so no inline-level box introduces clearance.
            block_formatting_context::margins_can_collapse_through_box_itself(facts, false, || match entered_inline_box
            {
                Some(sides) => sides.border_box_block_size(false),
                None => {
                    let atomic_inline = self.placed_atomic_inline(child).geometry.cells;
                    atomic_inline.border_box_block_size(false)
                }
            }) && self.children_let_margins_collapse_through(child)
        })
    }

    fn leave_atomic_inlines_without_a_line_unplaced(&self) {
        let mut unplaced: Vec<_> = self.atomic_inline_fragment_arrivals.take().into_iter().collect();
        unplaced.sort_by(|(left, _), (right, _)| {
            if self.pass.is_before(*left, *right) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });
        for (node, fragment_arrival) in unplaced {
            formatting_context::leave_child_unplaced(self.run, self.placed_atomic_inline(node), Some(fragment_arrival));
        }
    }

    fn collect_clamped_inline_box_rects(
        &self,
        first_line: usize,
    ) -> Option<Box<[inline_content::ClampedInlineBoxRect]>> {
        if self.fragmented_inlines_in_pre_order.is_empty() {
            return None;
        }
        let (pieces, _) = compute(self);
        let data = self.line_data();
        let rects: Vec<_> = pieces
            .into_iter()
            .filter(|piece| piece.line_index as usize >= first_line && !piece.is_geometry_only_placeholder)
            .map(|piece| {
                let mut rect = piece.border_box_rect;
                let relative_insets = self.relative_insets_of_inline_ancestors(piece.node);
                rect.x += relative_insets.offset_x;
                rect.y += relative_insets.offset_y;
                let line = &data.line_boxes[piece.line_index as usize];
                if self.style(self.containing_block).writing_mode() == writing_mode::VERTICAL_LR {
                    rect.y = line.mirrored_block_offset(rect.y, rect.height);
                }
                inline_content::ClampedInlineBoxRect {
                    node: piece.node,
                    rect,
                    box_fragment: 0,
                }
            })
            .collect();
        (!rects.is_empty()).then(|| rects.into_boxed_slice())
    }

    fn compute_inline_box_pieces(&self) {
        let (pieces, inline_containing_block_rect_candidates) = compute(self);
        self.line_data_mut().inline_box_pieces = pieces;
        for candidate in inline_containing_block_rect_candidates {
            let relative_inset_chain = self.relative_insets_of_inline_ancestors(candidate.inline_containing_block);
            let mut rect = candidate.rect;
            rect.x += relative_inset_chain.offset_x;
            rect.y += relative_inset_chain.offset_y;
            if let Some(fragments) = self.run.fragments {
                fragments.register_inline_containing_block_rect(
                    candidate.inline_containing_block,
                    rect,
                    self.containing_block,
                );
            }
        }
    }

    fn register_inline_anchor_candidates(&self) {
        let Some(fragments) = self.run.fragments else {
            return;
        };
        // An inline anchor's border box is the union of its line fragments, including relative positioning.
        // Keep discovery order so that repeated layout runs produce the same propagated candidates.
        let mut candidates = Vec::<(Node, CssPixelRect)>::new();
        let mut indices = HashMap::<Node, usize>::default();
        for piece in &self.line_data().inline_box_pieces {
            if !self.facts(piece.node).is_anchor_candidate() {
                continue;
            }
            let rect = CssPixelRect::from(piece.border_box_rect).translated_by(piece.relpos_delta.into());
            if let Some(&index) = indices.get(&piece.node) {
                candidates[index].1.unite(rect);
            } else {
                indices.insert(piece.node, candidates.len());
                candidates.push((piece.node, rect));
            }
        }
        for (node, rect) in candidates {
            fragments.register_inline_anchor_candidate(node, rect, self.containing_block);
        }
    }

    fn keep_lines_of_fragmentainer(
        &self,
        fragmentation: &fragmentation::LineRootFragmentation,
        stopped_at_line_limit: bool,
    ) -> (Vec<Node>, Option<fragmentation::LinePosition>) {
        let (line_count, last_formatted_line, end_trim) = {
            let data = self.line_data();
            (
                data.line_boxes.len(),
                data.line_boxes
                    .iter()
                    .rposition(|line| line.counts_toward_widows_and_orphans()),
                if stopped_at_line_limit || !self.text_box_trim_sides.end {
                    None
                } else {
                    self.last_formatted_line_end_trim(&data.line_boxes)
                },
            )
        };
        let is_first_fragment = fragmentation.resume.is_none();
        let root_block_offset = self.content_box_position_in_bfc_root().y;
        let mut stop = line_count;
        for index in 0..line_count {
            let (unbreakable_block_size, block_end, is_empty) = {
                let line = &self.line_data().line_boxes[index];
                let outer_end_trim = end_trim
                    .filter(|&(last_formatted_line, _)| index == last_formatted_line)
                    .map_or_else(CssPixels::default, |(_, trim)| trim);
                let trim = if self.fragment_trim_sides.end
                    || (self.trims_column_end_at_line_break
                        && (stopped_at_line_limit || last_formatted_line.is_some_and(|last| index < last)))
                {
                    line.text_box_trim_end().unwrap_or_default()
                } else {
                    outer_end_trim
                };
                let trimmed_end = line.block_end - trim;
                // Balancing measures the run before choosing which lines end a column.
                let unbreakable_end = if fragmentation.block_size.is_none() {
                    line.block_end - outer_end_trim
                } else {
                    trimmed_end
                };
                (
                    (!line.block_level_box.is_some_and(|block| block.can_break_inside))
                        .then_some(unbreakable_end - line.block_start),
                    root_block_offset + trimmed_end,
                    !line.counts_toward_widows_and_orphans(),
                )
            };
            if is_empty {
                continue;
            }
            let exceeds = fragmentation
                .block_size
                .is_some_and(|block_size| block_end > block_size);
            if exceeds && index > 0 {
                self.parent
                    .note_line_for_fragmentation(unbreakable_block_size, block_end, false);
                stop = index;
                break;
            }
            if exceeds {
                if is_first_fragment && fragmentation.fragmentainer_had_content {
                    self.parent.request_early_break_before(self.containing_block);
                }
                self.parent.note_overflowing_content();
            }
            self.parent
                .note_line_for_fragmentation(unbreakable_block_size, block_end, true);
        }
        let breaks_after_block = self.line_data().line_boxes[..stop]
            .last()
            .is_some_and(|line| line.has_block_level_box);
        if stop < line_count && !breaks_after_block {
            let content_lines: Vec<_> = self
                .line_data()
                .line_boxes
                .iter()
                .enumerate()
                .filter_map(|(index, line)| line.counts_toward_widows_and_orphans().then_some(index))
                .collect();
            let kept_content_lines = content_lines.partition_point(|&index| index < stop);
            let style = self.style(self.containing_block);
            // https://drafts.csswg.org/css-break-3/#widows-orphans
            let orphans = style.orphans().max(1) as usize;
            let widows = style.widows().max(1) as usize;
            if kept_content_lines < orphans {
                if is_first_fragment
                    && fragmentation.fragmentainer_had_content
                    && !fragmentation.break_before_is_avoided
                {
                    self.parent.request_early_break_before(self.containing_block);
                } else {
                    self.parent.note_violated_break_avoidance();
                }
            } else if !stopped_at_line_limit && content_lines.len().saturating_sub(kept_content_lines) < widows {
                let lines_keeping_widows = content_lines.len().saturating_sub(widows);
                if lines_keeping_widows >= orphans {
                    stop = content_lines[lines_keeping_widows];
                } else {
                    self.parent.note_violated_break_avoidance();
                }
            }
        }

        *self.inline_boxes_continued_in_next_fragment.borrow_mut() = {
            let data = self.line_data();
            let last_kept = data.line_boxes[..stop]
                .iter()
                .flat_map(|line| line.fragments.iter())
                .rfind(|fragment| !fragment.layout_node.is_invalid());
            let first_dropped = data.line_boxes[stop..]
                .iter()
                .flat_map(|line| line.fragments.iter())
                .find(|fragment| !fragment.layout_node.is_invalid());
            match (last_kept, first_dropped) {
                (Some(last_kept), Some(first_dropped)) => {
                    self.fragmented_inline_ancestors_spanning(last_kept.layout_node, first_dropped.layout_node)
                }
                _ => Vec::new(),
            }
        };
        let mut data = self.line_data_mut();
        let dropped_atomic_inlines = data.line_boxes[stop..]
            .iter()
            .flat_map(|line| line.fragments.iter())
            .filter(|fragment| fragment.is_atomic_inline)
            .map(|fragment| fragment.layout_node)
            .collect();
        let next_line_start = data.line_boxes.get(stop).map(|line| line.start);
        if stop > 0 && data.line_boxes.get(stop).is_some_and(|line| line.has_block_level_box) {
            let markers = std::mem::take(&mut data.line_boxes[stop].static_position_markers);
            data.line_boxes[stop - 1].static_position_markers.extend(markers);
        }
        data.line_boxes.truncate(stop);
        drop(data);
        (dropped_atomic_inlines, next_line_start)
    }

    fn inline_boxes_present_in_lines(
        &self,
        entered_inline_boxes: &[Node],
        consumed_item_nodes: &[(usize, Node)],
        kept_lines_end: Option<fragmentation::LinePosition>,
        is_first_fragment: bool,
    ) -> HashSet<Node> {
        let mut present: HashSet<Node> = self
            .inline_boxes_continued_from_previous_fragment
            .iter()
            .chain(self.inline_boxes_continued_in_next_fragment.borrow().iter())
            .copied()
            .collect();
        let kept_item_nodes = consumed_item_nodes
            .iter()
            .filter(|(item_index, _)| {
                kept_lines_end.is_none_or(|end| {
                    *item_index < end.item_index || (*item_index == end.item_index && end.offset_in_node > 0)
                })
            })
            .map(|(_, node)| *node);
        let data = self.line_data();
        let nodes_on_lines = data.line_boxes.iter().flat_map(|line| {
            line.fragments
                .iter()
                .map(|fragment| fragment.layout_node)
                .chain(line.static_position_markers.iter().map(|marker| marker.box_))
        });
        let childless_inline_boxes = entered_inline_boxes
            .iter()
            .copied()
            .filter(|node| is_first_fragment && self.pass.first_child(*node).is_invalid());
        present.extend(childless_inline_boxes.clone());
        let mut walked = HashSet::<Node>::default();
        for node in kept_item_nodes
            .chain(nodes_on_lines)
            .chain(childless_inline_boxes)
            .filter(|node| !node.is_invalid())
        {
            let mut ancestor = if self.facts(node).is_fragmented_inline() {
                node
            } else {
                self.pass.parent(node)
            };
            while !ancestor.is_invalid() && ancestor != self.containing_block && walked.insert(ancestor) {
                present.insert(ancestor);
                ancestor = self.pass.parent(ancestor);
            }
        }
        present
    }

    /// Runs after all line post-processing and after atomic-inline placement,
    /// so everything that reads static offsets has already read them.
    fn fold_inline_ancestor_relative_insets_into_line_data(&self) {
        let mut data = self.line_data_mut();
        let mut accumulated_relative_offset_by_chain_start = HashMap::<Node, FfiCssPixelPoint>::default();
        let mut accumulated_relative_offset_from = |first_ancestor: Node| -> FfiCssPixelPoint {
            *accumulated_relative_offset_by_chain_start
                .entry(first_ancestor)
                .or_insert_with(|| {
                    let chain = self.relative_insets_of_inline_ancestors(first_ancestor);
                    FfiCssPixelPoint {
                        x: chain.offset_x,
                        y: chain.offset_y,
                    }
                })
        };
        for line in &mut data.line_boxes {
            // NB: Fragments that text-overflow elided keep their shift too, since the elided content still extends
            //     the scrollable overflow.
            for fragment in &mut line.fragments {
                let first_ancestor = if self.facts(fragment.layout_node).is_fragmented_inline() {
                    fragment.layout_node
                } else {
                    self.pass.parent(fragment.layout_node)
                };
                fragment.relpos_delta = accumulated_relative_offset_from(first_ancestor);
            }
        }
        for piece in &mut data.inline_box_pieces {
            piece.relpos_delta = accumulated_relative_offset_from(piece.node);
        }
    }
}

/// The state of an inline formatting context and its parent that breaking items into lines changes beyond the lines.
#[derive(Clone)]
struct StateBeforeFindingLineBreaks {
    parent: block_formatting_context::StateBeforeFindingLineBreaks,
    block_axis_float_clearance: CssPixels,
}

#[derive(Clone, Default)]
struct InlineItemRunState {
    leading_margin: CssPixels,
    leading_border: CssPixels,
    leading_padding: CssPixels,
    leading_right_to_left_end_margin: CssPixels,
    bidi_leading_edges_on_left: CssPixels,
    bidi_leading_box_edges: Vec<bidi::InlineBoxEdge>,
    collapsed_whitespace_node: Node,
    previous_text_item_allows_overflow_break_after: bool,
    whitespace_measured_next_run: bool,
}

impl InlineItemRunState {
    fn new() -> Self {
        Self {
            collapsed_whitespace_node: NodeSlotId::INVALID,
            ..Default::default()
        }
    }
}

struct PrettyTrialCheckpoint<'builder, 'context> {
    line_index: usize,
    lines: Vec<line_box::LineBoxData>,
    line_start: fragmentation::LinePosition,
    builder: line_builder::LineBuilder<'builder, 'context>,
    item_index: usize,
    item_state: InlineItemRunState,
    state: StateBeforeFindingLineBreaks,
}

/// What breaking the items into lines left to finish once the lines are built.
struct BrokenLines<'builder, 'context> {
    absolute_boxes: Vec<Node>,
    state_at_clamp_point: Option<LineBuildingState<'builder, 'context>>,
    items_after_clamp_point: Vec<(inline_level_iterator::ItemType, Node)>,
    stopped_at_line_limit: bool,
    consumed_item_nodes: Option<Vec<(usize, Node)>>,
    interrupting_blocks: Vec<(usize, Box<super::block_formatting_context::DeferredInterruption>)>,
    interrupted_at: Option<(
        usize,
        fragmentation::LinePosition,
        Option<std::rc::Rc<fragmentation::BlockBreakToken>>,
    )>,
    item_state: InlineItemRunState,
}

struct LineBuildingState<'builder, 'context> {
    line_builder: line_builder::LineBuilder<'builder, 'context>,
    current_line_index: usize,
    current_line: line_box::LineBoxData,
    floating_box_count: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpaceUsedByFloats {
    pub left: CssPixels,
    pub right: CssPixels,
}

impl SpaceUsedByFloats {
    pub(super) fn intrudes(self) -> bool {
        self.left > CssPixels::default() || self.right > CssPixels::default()
    }

    pub(super) fn space_left_in(self, width: CssPixels) -> AvailableSize {
        AvailableSize::definite(width - self.left - self.right)
    }
}

fn breaks_between_graphemes(style: StyleValues<'_>) -> bool {
    style.overflow_wrap() == overflow_wrap::ANYWHERE || style.word_break() == word_break::BREAK_WORD
}

#[derive(Clone, Copy, Default)]
pub(crate) struct TextIndentation {
    inline_size: CssPixels,
    hanging: bool,
    each_line: bool,
}

impl TextIndentation {
    fn of(style: StyleValues<'_>, inline_basis: CssPixels) -> Self {
        Self {
            inline_size: style.text_indent().to_px(inline_basis),
            hanging: style.text_indent_hanging(),
            each_line: style.text_indent_each_line(),
        }
    }

    pub(crate) fn indent_of_line(self, is_first_line: bool, follows_forced_break: bool) -> CssPixels {
        let indents = is_first_line || (self.each_line && follows_forced_break);
        if indents != self.hanging {
            self.inline_size
        } else {
            CssPixels::default()
        }
    }
}

#[derive(Clone, Copy, Default)]
struct FloatsBesideLine {
    side_of_latest_float_is_left: Option<bool>,
    clear_of_first_float: u8,
    inline_size_of_floats_since_latest_clearance: CssPixels,
    largest_inline_size_of_floats_before_a_clearance: CssPixels,
    inline_size_of_floats_before_first_clearance: Option<CssPixels>,
}

impl FloatsBesideLine {
    fn is_empty(&self) -> bool {
        self.side_of_latest_float_is_left.is_none()
    }

    fn place(&mut self, floats_to_the_left: bool, clear: u8, margin_box_inline_size: CssPixels) {
        let clears_latest_float = match self.side_of_latest_float_is_left {
            Some(true) => intrinsic_sizing::clears_left_floats(clear),
            Some(false) => intrinsic_sizing::clears_right_floats(clear),
            None => {
                self.clear_of_first_float = clear;
                false
            }
        };
        if clears_latest_float {
            let inline_size_of_cleared_floats = std::mem::take(&mut self.inline_size_of_floats_since_latest_clearance);
            self.largest_inline_size_of_floats_before_a_clearance = self
                .largest_inline_size_of_floats_before_a_clearance
                .max(inline_size_of_cleared_floats);
            self.inline_size_of_floats_before_first_clearance
                .get_or_insert(inline_size_of_cleared_floats);
        }
        self.inline_size_of_floats_since_latest_clearance += margin_box_inline_size.max(CssPixels::default());
        self.side_of_latest_float_is_left = Some(floats_to_the_left);
    }

    fn largest_inline_size_beside_one_line(&self) -> CssPixels {
        self.largest_inline_size_of_floats_before_a_clearance
            .max(self.inline_size_of_floats_since_latest_clearance)
    }

    fn beside_first_line(&self, inline_size_of_content: CssPixels) -> FirstLineMaxContent {
        FirstLineMaxContent {
            inline_size_of_content,
            inline_size_of_floats_before_first_clearance: self
                .inline_size_of_floats_before_first_clearance
                .unwrap_or(self.inline_size_of_floats_since_latest_clearance),
            clear_of_first_float: self.clear_of_first_float,
        }
    }
}

#[derive(Default)]
struct LinesWithoutLineBoxes<const MIN_CONTENT: bool> {
    text_indentation: TextIndentation,
    greatest_inline_size: CssPixels,
    first_line: Option<FirstLineMaxContent>,
    inline_size: CssPixels,
    has_fragments: bool,
    has_unattached_inline_box_edges: bool,
    ends_in_whitespace: bool,
    trailing_whitespace_wraps: bool,
    trailing_whitespace_inline_size: CssPixels,
    follows_forced_break: bool,
    floats_beside_line: FloatsBesideLine,
}

impl<const MIN_CONTENT: bool> LinesWithoutLineBoxes<MIN_CONTENT> {
    fn indented_by(text_indentation: TextIndentation) -> Self {
        Self {
            text_indentation,
            ..Self::default()
        }
    }

    pub(super) fn append_atomic_inline(&mut self, border_box_inline_size: CssPixels, can_break_before: bool) {
        if can_break_before && self.breaks_before_next_fragment() {
            self.finish();
        }
        self.append(border_box_inline_size, false, CssPixels::default());
    }

    pub(super) fn finish_measurement(mut self) -> CssPixels {
        self.finish();
        self.greatest_inline_size
    }

    fn finish_measurement_and_first_line(mut self) -> (CssPixels, FirstLineMaxContent) {
        self.finish();
        (self.greatest_inline_size, self.first_line.unwrap_or_default())
    }

    fn is_empty_or_ends_in_whitespace(&self) -> bool {
        !self.has_fragments || self.ends_in_whitespace
    }

    fn is_empty_or_ends_in_whitespace_that_wraps(&self) -> bool {
        !self.has_fragments || (self.ends_in_whitespace && self.trailing_whitespace_wraps)
    }

    fn prevent_wrap_after_trailing_whitespace(&mut self) {
        self.trailing_whitespace_wraps = false;
    }

    fn breaks_before_next_fragment(&self) -> bool {
        MIN_CONTENT && self.has_fragments
    }

    fn start_line_if_empty(&mut self) {
        if !self.has_fragments {
            self.inline_size = self.inline_position_of_next_content();
        }
    }

    fn inline_position_of_next_content(&self) -> CssPixels {
        if self.has_fragments {
            self.inline_size
        } else {
            self.inline_size
                + self
                    .text_indentation
                    .indent_of_line(self.first_line.is_none(), self.follows_forced_break)
        }
    }

    fn append(
        &mut self,
        border_box_inline_size: CssPixels,
        ends_in_whitespace: bool,
        trailing_whitespace_inline_size: CssPixels,
    ) {
        self.start_line_if_empty();
        self.inline_size += border_box_inline_size;
        self.has_fragments = true;
        self.ends_in_whitespace = ends_in_whitespace;
        self.trailing_whitespace_wraps = true;
        // NB: Adjacent all-space chunks form one trailing sequence, including across inline boundaries.
        if ends_in_whitespace && border_box_inline_size == trailing_whitespace_inline_size {
            self.trailing_whitespace_inline_size += trailing_whitespace_inline_size;
        } else {
            self.trailing_whitespace_inline_size = trailing_whitespace_inline_size;
        }
    }

    fn append_edges_of_collapsed_whitespace(&mut self, margin: CssPixels, border: CssPixels, padding: CssPixels) {
        self.inline_size += margin + border + padding;
        self.has_unattached_inline_box_edges |= [margin, border, padding]
            .iter()
            .any(|edge| *edge != CssPixels::default());
    }

    fn append_unattached_inline_edge(&mut self, advance: CssPixels) {
        self.inline_size += advance;
        self.has_unattached_inline_box_edges = true;
    }

    fn note_line(&mut self, inline_size: CssPixels) {
        let floats_beside_line = std::mem::take(&mut self.floats_beside_line);
        self.greatest_inline_size = self
            .greatest_inline_size
            .max(inline_size + floats_beside_line.largest_inline_size_beside_one_line());
        self.first_line
            .get_or_insert(floats_beside_line.beside_first_line(inline_size.max(CssPixels::default())));
        self.inline_size = CssPixels::default();
        self.has_fragments = false;
        self.has_unattached_inline_box_edges = false;
        self.ends_in_whitespace = false;
        self.trailing_whitespace_inline_size = CssPixels::default();
    }

    fn finish(&mut self) {
        if self.has_unattached_inline_box_edges {
            self.start_line_if_empty();
        }
        if self.has_fragments || self.has_unattached_inline_box_edges || !self.floats_beside_line.is_empty() {
            self.note_line(self.inline_size - self.trailing_whitespace_inline_size);
            self.follows_forced_break = false;
        }
    }

    fn place_float_beside_line(&mut self, floats_to_the_left: bool, clear: u8, margin_box_inline_size: CssPixels) {
        self.floats_beside_line
            .place(floats_to_the_left, clear, margin_box_inline_size);
    }

    fn note_float_on_line_of_its_own(&mut self, margin_box_inline_size: CssPixels) {
        self.greatest_inline_size = self.greatest_inline_size.max(margin_box_inline_size);
    }

    fn force_break(&mut self) {
        self.start_line_if_empty();
        self.note_line(self.inline_size - self.trailing_whitespace_inline_size);
        self.follows_forced_break = true;
    }

    fn append_block_level_box(&mut self, margin_box_inline_size: CssPixels) {
        self.finish();
        self.first_line.get_or_insert_default();
        self.note_line(margin_box_inline_size);
        self.follows_forced_break = false;
    }
}

struct ContentSizingLines<const MIN_CONTENT: bool> {
    lines: LinesWithoutLineBoxes<MIN_CONTENT>,
    pending_start_margin: CssPixels,
    pending_start_border: CssPixels,
    pending_start_padding: CssPixels,
    previous_text_item_breaks_between_graphemes: bool,
}

impl<const MIN_CONTENT: bool> ContentSizingLines<MIN_CONTENT> {
    fn new(text_indentation: TextIndentation) -> Self {
        Self {
            lines: LinesWithoutLineBoxes::indented_by(text_indentation),
            pending_start_margin: CssPixels::default(),
            pending_start_border: CssPixels::default(),
            pending_start_padding: CssPixels::default(),
            previous_text_item_breaks_between_graphemes: false,
        }
    }

    fn append(
        &mut self,
        context: &InlineFormattingContext<'_>,
        items: &[inline_level_iterator::Item],
        prepared: &prepared_inline_content::PreparedInlineContent,
        index: usize,
        text_style: Option<&StyleValues<'_>>,
    ) {
        let item = &items[index];
        if item.type_ == inline_level_iterator::ItemType::FloatingElement {
            self.append_float(context, item);
            return;
        }
        let remaining_items = &items[index + 1..];
        let whitespace_sequence = || {
            inline_level_iterator::can_break_before_whitespace(context, prepared, item, remaining_items).then_some(())
        };
        let previous_text_item_breaks_between_graphemes =
            std::mem::take(&mut self.previous_text_item_breaks_between_graphemes);
        if item.is_collapsible_whitespace
            && (item.collapses_into_preceding_space(prepared) || !self.lines.has_fragments)
        {
            let line_is_empty_or_ends_in_whitespace = self.lines.is_empty_or_ends_in_whitespace();
            self.lines
                .append_edges_of_collapsed_whitespace(item.margin_end, item.border_end, item.padding_end);
            if self.lines.breaks_before_next_fragment()
                && matches!(
                    context.text_item_wrap_opportunity(
                        prepared,
                        item,
                        *text_style.expect("a text item has a style"),
                        true,
                        whitespace_sequence,
                        || line_is_empty_or_ends_in_whitespace,
                        false,
                    ),
                    TextItemWrapOpportunity::BeforeWhitespaceSequence(_)
                )
            {
                self.lines.finish();
            }
            self.pending_start_margin += item.margin_start;
            self.pending_start_border += item.border_start;
            self.pending_start_padding += item.padding_start;
            return;
        }
        let content_inline_size = if MIN_CONTENT {
            item.min_content_inline_size().unwrap_or(item.inline_size)
        } else {
            item.inline_size
        };
        if item.type_ == inline_level_iterator::ItemType::BlockLevelBox {
            self.lines.append_block_level_box(line_box::inline_advance(
                item.margin_start,
                item.border_start + item.padding_start,
                content_inline_size,
                item.padding_end + item.border_end,
                item.margin_end,
            ));
            return;
        }

        // Text can only have edges from an inline box. This includes any
        // pending start edges carried over from collapsed whitespace.
        let (margin_start, border_start, padding_start, border_box_inline_size) =
            if prepared.box_events.is_empty() && item.type_ == inline_level_iterator::ItemType::Text {
                let zero = CssPixels::default();
                (zero, zero, zero, content_inline_size)
            } else {
                let margin_start = item.margin_start + std::mem::take(&mut self.pending_start_margin);
                let border_start = item.border_start + std::mem::take(&mut self.pending_start_border);
                let padding_start = item.padding_start + std::mem::take(&mut self.pending_start_padding);
                let border_box_inline_size = line_box::inline_advance(
                    margin_start,
                    border_start + padding_start,
                    content_inline_size,
                    item.padding_end + item.border_end,
                    item.margin_end,
                );

                (margin_start, border_start, padding_start, border_box_inline_size)
            };
        match item.type_ {
            inline_level_iterator::ItemType::ForcedBreak => {
                self.lines
                    .append_edges_of_collapsed_whitespace(margin_start, border_start, padding_start);
                self.lines.force_break();
            }
            inline_level_iterator::ItemType::InlineEdge => {
                if prepared.empty_inline_bidi_position(item.node).is_some() {
                    self.lines.append_unattached_inline_edge(border_box_inline_size);
                } else {
                    self.lines.append(border_box_inline_size, false, CssPixels::default());
                }
            }
            inline_level_iterator::ItemType::Element | inline_level_iterator::ItemType::Ruby => {
                self.lines
                    .append_atomic_inline(border_box_inline_size, item.can_break_before);
            }
            // An absolutely positioned box only takes a static position, which comes after the pending inline edges.
            inline_level_iterator::ItemType::AbsolutelyPositionedElement => {
                self.lines
                    .append_edges_of_collapsed_whitespace(margin_start, border_start, padding_start);
            }
            inline_level_iterator::ItemType::BlockLevelBox | inline_level_iterator::ItemType::FloatingElement => {
                unreachable!(
                    "content sizing places floats beside lines and sizes block-level boxes as lines of their own"
                )
            }
            inline_level_iterator::ItemType::Text => {
                let style = *text_style.expect("a text item has a style");
                // https://drafts.csswg.org/css-text-3/#hanging
                // Glyphs that conditionally hang are not taken into account when computing min-content sizes
                // and any sizes derived thereof, but they are taken into account for max-content sizes and any sizes
                // derived thereof.
                let trailing_whitespace_inline_size = if matches!(
                    style.white_space_collapse(),
                    white_space_collapse::COLLAPSE | white_space_collapse::PRESERVE_BREAKS
                ) || (MIN_CONTENT
                    && style.white_space_collapse() == white_space_collapse::PRESERVE
                    && style.text_wrap_mode() == text_wrap_mode::WRAP)
                {
                    // NB: An ideographic space at the end hangs, but it still counts toward the intrinsic sizes.
                    item.trailing_whitespace.ascii_inline_size
                } else {
                    CssPixels::default()
                };
                // Max-content never takes a soft wrap. Whether the text ends in space matters only
                // when the entire advance can join a preceding sequence of trailing whitespace.
                if !MIN_CONTENT {
                    let joins_trailing_whitespace = border_box_inline_size == trailing_whitespace_inline_size
                        && ((style.text_wrap_mode() == text_wrap_mode::WRAP && item.is_whitespace(context, prepared))
                            || item.ends_in_ascii_space(context));
                    self.lines.append(
                        border_box_inline_size,
                        joins_trailing_whitespace,
                        trailing_whitespace_inline_size,
                    );
                    return;
                }
                // Min-content breaks at every soft wrap opportunity. Where the next content can
                // start a line, a soft hyphen at the end of this item adds a visible hyphen.
                let breaks_after_item = || inline_level_iterator::starts_line_content(remaining_items.iter());
                if style.text_wrap_mode() == text_wrap_mode::WRAP {
                    let is_whitespace = item.is_whitespace(context, prepared);
                    let breaks_text_between_graphemes = !is_whitespace && breaks_between_graphemes(style);
                    let opportunity = if self.lines.breaks_before_next_fragment() {
                        let can_break_after_previous_grapheme_broken_item =
                            previous_text_item_breaks_between_graphemes && !breaks_text_between_graphemes;
                        context.text_item_wrap_opportunity(
                            prepared,
                            item,
                            style,
                            is_whitespace,
                            whitespace_sequence,
                            || {
                                self.lines.is_empty_or_ends_in_whitespace_that_wraps()
                                    || can_break_after_previous_grapheme_broken_item
                            },
                            false,
                        )
                    } else {
                        TextItemWrapOpportunity::None
                    };
                    if is_whitespace {
                        if matches!(opportunity, TextItemWrapOpportunity::BeforeWhitespaceSequence(_)) {
                            self.lines.finish();
                            return;
                        }
                        let breaks_before_whitespace = opportunity == TextItemWrapOpportunity::BeforeText
                            || (self.lines.breaks_before_next_fragment()
                                && style.white_space_collapse() == white_space_collapse::BREAK_SPACES
                                && breaks_between_graphemes(style)
                                && !item.continues_grapheme(prepared));
                        let border_box_inline_size = if breaks_before_whitespace {
                            self.lines.finish();
                            let start_edges = margin_start + border_start + padding_start;
                            let tab_inline_size = item.inline_size_with_tabs_at(
                                prepared,
                                self.lines.inline_position_of_next_content() + start_edges,
                            );
                            border_box_inline_size - item.inline_size + tab_inline_size
                        } else {
                            border_box_inline_size
                        };
                        self.lines
                            .append(border_box_inline_size, true, trailing_whitespace_inline_size);
                        return;
                    }
                    if breaks_text_between_graphemes && MIN_CONTENT {
                        self.previous_text_item_breaks_between_graphemes = true;
                        self.append_text_broken_between_graphemes(
                            context,
                            item,
                            prepared,
                            style,
                            margin_start,
                            border_start + padding_start,
                            trailing_whitespace_inline_size,
                        );
                        return;
                    }
                    if opportunity == TextItemWrapOpportunity::BeforeText {
                        self.lines.finish();
                    }
                    if item.has_soft_wraps(prepared) {
                        let text = context.pass.text_content(item.node);
                        let sizes = item.soft_wrap_segment_inline_sizes(
                            prepared,
                            &text.text,
                            style.letter_spacing().to_double() as f32,
                            style.word_spacing().to_double() as f32,
                            inline_level_iterator::soft_hyphen_hyphenates(style),
                            breaks_after_item(),
                        );
                        let last_index = sizes.len() - 1;
                        for (index, size) in sizes.into_iter().enumerate() {
                            let leading = if index == 0 {
                                margin_start + border_start + padding_start
                            } else {
                                CssPixels::default()
                            };
                            let trailing = if index == last_index {
                                item.padding_end + item.border_end + item.margin_end
                            } else {
                                CssPixels::default()
                            };
                            self.lines
                                .append(leading + size + trailing, false, CssPixels::default());
                            if index != last_index {
                                self.lines.finish();
                            }
                        }
                        return;
                    }
                } else if self.lines.breaks_before_next_fragment()
                    && (item.can_break_before || previous_text_item_breaks_between_graphemes)
                {
                    self.lines.finish();
                }
                let hyphen = if prepared.has_soft_hyphen && breaks_after_item() {
                    inline_level_iterator::hyphen_inline_size_after(context, prepared, item)
                } else {
                    CssPixels::default()
                };
                self.lines.append(
                    border_box_inline_size + hyphen,
                    item.ends_in_ascii_space(context),
                    trailing_whitespace_inline_size,
                );
                if style.text_wrap_mode() != text_wrap_mode::WRAP {
                    self.lines.prevent_wrap_after_trailing_whitespace();
                }
            }
        }
    }

    fn append_pending_start_edges(&mut self) {
        self.lines.append_edges_of_collapsed_whitespace(
            std::mem::take(&mut self.pending_start_margin),
            std::mem::take(&mut self.pending_start_border),
            std::mem::take(&mut self.pending_start_padding),
        );
    }

    fn append_float(&mut self, context: &InlineFormattingContext<'_>, item: &inline_level_iterator::Item) {
        let margin_box_inline_size = |content_inline_size| {
            line_box::inline_advance(
                item.margin_start,
                item.border_start + item.padding_start,
                content_inline_size,
                item.padding_end + item.border_end,
                item.margin_end,
            )
        };
        if MIN_CONTENT {
            self.lines.note_float_on_line_of_its_own(margin_box_inline_size(
                item.min_content_inline_size().unwrap_or(item.inline_size),
            ));
            return;
        }
        let style = context.style(item.node);
        let containing_style = context.style(context.containing_block);
        self.lines.place_float_beside_line(
            containing_style.resolve_float_side(style.float_()) == float::LEFT,
            containing_style.resolve_clear_side(style.clear()),
            margin_box_inline_size(item.inline_size),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn append_text_broken_between_graphemes(
        &mut self,
        context: &InlineFormattingContext<'_>,
        item: &inline_level_iterator::Item,
        prepared: &prepared_inline_content::PreparedInlineContent,
        style: StyleValues<'_>,
        margin_start: CssPixels,
        border_and_padding_start: CssPixels,
        trailing_whitespace_inline_size: CssPixels,
    ) {
        let text_content = context.pass.text_content(item.node);
        let cluster_inline_sizes = context.pass.with_grapheme_segmenter(item.node, |grapheme_segmenter| {
            item.grapheme_cluster_inline_sizes(
                prepared,
                &text_content.text,
                grapheme_segmenter,
                style.letter_spacing().to_double() as f32,
                style.word_spacing().to_double() as f32,
            )
        });
        let border_and_padding_end = item.padding_end + item.border_end;
        if !item.continues_grapheme(prepared)
            && border_and_padding_start + item.inline_size + border_and_padding_end > CssPixels::default()
        {
            self.lines.finish();
        }
        let last_cluster_index = cluster_inline_sizes.len() - 1;
        for (index, cluster_inline_size) in cluster_inline_sizes.into_iter().enumerate() {
            let leading = if index == 0 {
                margin_start + border_and_padding_start
            } else {
                CssPixels::default()
            };
            if index < last_cluster_index {
                self.lines
                    .append(leading + cluster_inline_size, false, CssPixels::default());
                self.lines.finish();
            } else {
                self.lines.append(
                    leading + cluster_inline_size + border_and_padding_end + item.margin_end,
                    item.ends_in_ascii_space(context),
                    trailing_whitespace_inline_size,
                );
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextItemWrapOpportunity<Sequence> {
    None,
    BeforeWhitespaceSequence(Sequence),
    BeforeText,
    AfterOverflowBreakableText,
}

pub(crate) fn line_physical_horizontal_extent(line: &line_box::LineBoxData) -> CssPixels {
    if let Some(ellipsis) = line.fragments.last().filter(|fragment| fragment.is_block_ellipsis) {
        return line.inline_length - ellipsis.inline_length;
    }
    line.inline_length
}

// https://drafts.csswg.org/css-overflow-3/#ellipsing-details
// Ellipsing only affects rendering and must not affect layout
// NB: So the content that text-overflow elided still extends the scrollable overflow. This is where the line's content
//     would be without the ellipsis: overflowing its line box from the inline start edge.
pub(crate) fn elided_content_rect(line: &line_box::LineBoxData) -> Option<FfiCssPixelRect> {
    let elision = line.text_overflow_elision?;
    let inline_length = elision.inline_length;
    let ellipsis_index = line
        .fragments
        .iter()
        .position(|fragment| fragment.has_text_overflow_ellipsis)?;
    let fragment = &line.fragments[ellipsis_index];
    let line_box_inline_start = match elision.origin {
        line_box::TextOverflowOrigin::LineBoxStart(inline_start) => inline_start,
        line_box::TextOverflowOrigin::CutFragmentStart(inline_offset) => fragment.inline_offset - inline_offset,
    };
    let content_inline_start = if line.direction == direction::RTL {
        line_box_inline_start + line.original_available_inline_size.to_px_or_zero() - inline_length
    } else {
        line_box_inline_start
    };
    let content_inline_shift = if elision.ellipsis_fragment_inline_length_lost_on_left.is_some() {
        CssPixels::default()
    } else {
        content_inline_start - line_box_inline_start
    };
    let to_rect = |inline_start, block_start, inline_size, block_size, relpos_delta: FfiCssPixelPoint| {
        let (x, y) = geometry::to_physical(line.writing_mode, inline_start, block_start);
        let (width, height) = geometry::to_physical(line.writing_mode, inline_size, block_size);
        CssPixelRect {
            x: x + relpos_delta.x,
            y: y + relpos_delta.y,
            width,
            height,
        }
    };
    let mut rect = to_rect(
        content_inline_start,
        fragment.block_offset,
        inline_length,
        fragment.block_length,
        FfiCssPixelPoint::default(),
    );
    // NB: Like the fragments that were not elided, each elided fragment's content moves with its own relative
    //     positioning, so unite the elided content of each one where it would be without the ellipsis.
    for (index, elided) in line.fragments.iter().enumerate().filter(|(index, fragment)| {
        !fragment.is_text_overflow_ellipsis && (*index == ellipsis_index || fragment.is_fully_truncated)
    }) {
        let (inline_start, inline_size) = if index == ellipsis_index {
            (
                elided.inline_offset - elision.ellipsis_fragment_inline_length_lost_on_left.unwrap_or_default(),
                elision.ellipsis_fragment_inline_length,
            )
        } else {
            (elided.inline_offset, elided.inline_length)
        };
        rect.unite(to_rect(
            inline_start + content_inline_shift,
            elided.block_offset,
            inline_size,
            elided.block_length,
            elided.relpos_delta,
        ));
    }
    Some(rect.into())
}

pub(crate) fn line_rect(line: &line_box::LineBoxData, content_inline_size: CssPixels) -> FfiCssPixelRect {
    let mut rect = None::<FfiCssPixelRect>;
    let mut include = |x, y, width, height| {
        if width <= CssPixels::default() || height <= CssPixels::default() {
            return;
        }
        rect = Some(if let Some(rect) = rect {
            let right = (rect.x + rect.width).max(x + width);
            let bottom = (rect.y + rect.height).max(y + height);
            let x = rect.x.min(x);
            let y = rect.y.min(y);
            FfiCssPixelRect {
                x,
                y,
                width: right - x,
                height: bottom - y,
            }
        } else {
            FfiCssPixelRect { x, y, width, height }
        });
    };
    for fragment in line.visible_fragments() {
        let (x, y) = fragment.offset();
        let (width, height) = fragment.size();
        include(x, y, width, height);
    }
    let Some(mut rect) = rect else {
        return FfiCssPixelRect {
            x: CssPixels::default(),
            y: line.physical_vertical_end() - line.physical_vertical_extent(),
            width: content_inline_size,
            height: line.physical_vertical_extent(),
        };
    };
    rect.y = line.physical_vertical_end() - line.physical_vertical_extent();
    rect.height = line.physical_vertical_extent();
    rect
}
