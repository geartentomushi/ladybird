/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use super::*;

pub(super) fn can_reserve_classic_scrollbar_gutters(style: ComputedValuesView<'_>, data: &NodeData) -> bool {
    let kind = data.kind.get();
    !matches!(kind, NodeKind::FrameSetBox | NodeKind::SVGMarkerBox)
        && !node_facts::has_flag(data, NodeFlag::IsDocumentElement)
        && node_facts::kind_is_box(kind)
        && !node_facts::kind_is_replaced_box(kind)
        && !node_facts::kind_is_non_devolvable_widget(kind)
        && style.misc_interaction().scrollbar_width != crate::css::css_enums::scrollbar_width::NONE
}

pub(super) fn classic_scrollbar_gutters(
    arena: &LayoutNodeArena,
    node: Node,
    style: ComputedValuesView<'_>,
    data: &NodeData,
) -> geometry::Sides {
    let gutters = uncapped_classic_scrollbar_gutters(arena, node, style, data);
    if data.kind.get() == NodeKind::Viewport || gutters == geometry::Sides::default() {
        return gutters;
    }
    StyleValues::new(style)
        .with_scrollbar_gutters(gutters)
        .cap_scrollbar_gutters(ContainingBlockConstraints::default(), None)
        .scrollbar_gutters
}

fn uncapped_classic_scrollbar_gutters(
    arena: &LayoutNodeArena,
    node: Node,
    style: ComputedValuesView<'_>,
    data: &NodeData,
) -> geometry::Sides {
    let auto = arena.classic_auto_scrollbars.get(&node).copied().unwrap_or_default();
    classic_scrollbar_gutters_with_stability(arena, style, data, style.misc_interaction().scrollbar_gutter, auto)
}

pub(super) fn classic_scrollbar_only_gutters(
    arena: &LayoutNodeArena,
    node: Node,
    style: ComputedValuesView<'_>,
    data: &NodeData,
) -> geometry::Sides {
    let auto = arena
        .viewport_auto_scrollbars_in_final_overflow
        .or_else(|| arena.classic_auto_scrollbars.get(&node).copied())
        .unwrap_or_default();
    classic_scrollbar_gutters_with_stability(arena, style, data, 0, auto)
}

fn classic_scrollbar_gutters_with_stability(
    arena: &LayoutNodeArena,
    style: ComputedValuesView<'_>,
    data: &NodeData,
    gutter: u8,
    auto: crate::painting::chrome_geometry::PhysicalAxes,
) -> geometry::Sides {
    let thickness = arena.classic_scrollbar_thickness;
    if thickness == CssPixels::default() || !can_reserve_classic_scrollbar_gutters(style, data) {
        return geometry::Sides::default();
    }

    let frame = geometry::Frame::of(style.writing_mode());
    let (overflow_inline, overflow_block, auto_inline, auto_block) = if frame.is_transposed() {
        (style.overflow_y(), style.overflow_x(), auto.vertical, auto.horizontal)
    } else {
        (style.overflow_x(), style.overflow_y(), auto.horizontal, auto.vertical)
    };
    if data.kind.get() == NodeKind::Viewport {
        let mut sides = geometry::Sides::default();
        let vertical_scrollbar =
            style.overflow_y() == overflow::SCROLL || (style.overflow_y() == overflow::AUTO && auto.vertical);
        let horizontal_scrollbar =
            style.overflow_x() == overflow::SCROLL || (style.overflow_x() == overflow::AUTO && auto.horizontal);
        let inline_edge_gutter = gutter != 0 && matches!(overflow_block, overflow::AUTO | overflow::HIDDEN);
        let both_inline_edges =
            gutter == 2 && matches!(overflow_block, overflow::AUTO | overflow::HIDDEN | overflow::SCROLL);
        if vertical_scrollbar || (!frame.is_transposed() && inline_edge_gutter) {
            sides.right = thickness;
        }
        if !frame.is_transposed() && both_inline_edges {
            sides.left = thickness;
        }
        if horizontal_scrollbar || (frame.is_transposed() && inline_edge_gutter) {
            sides.bottom = thickness;
        }
        if frame.is_transposed() && both_inline_edges {
            sides.top = thickness;
        }
        return sides;
    }
    let inline_edge_gutter = overflow_block == overflow::SCROLL
        || (overflow_block == overflow::AUTO && auto_block)
        || (gutter != 0 && matches!(overflow_block, overflow::AUTO | overflow::HIDDEN));
    let mut sides = geometry::Sides::default();
    if inline_edge_gutter {
        let is_rtl = style.direction() == direction::RTL;
        // The engine stores stable and stable both-edges as 1 and 2.
        if is_rtl || gutter == 2 {
            sides.left = thickness;
        }
        if !is_rtl || gutter == 2 {
            sides.right = thickness;
        }
    }
    if overflow_inline == overflow::SCROLL || (overflow_inline == overflow::AUTO && auto_inline) {
        sides.bottom = thickness;
    }
    sides.in_frame(frame, geometry::Frame::PHYSICAL)
}

pub(super) fn cap_scrollbar_gutter_axis(start: &mut CssPixels, end: &mut CssPixels, available: CssPixels) {
    let zero = CssPixels::default();
    let available = available.max(zero);
    let per_edge = if *start != zero && *end != zero {
        available / 2
    } else {
        available
    };
    *start = (*start).min(per_edge);
    *end = (*end).min(per_edge);
}

pub(super) fn textarea_classic_scrollbar_inline_adjustment(
    arena: &LayoutNodeArena,
    node: Node,
    style: ComputedValuesView<'_>,
    data: &NodeData,
) -> CssPixels {
    if !can_reserve_classic_scrollbar_gutters(style, data) {
        return CssPixels::default();
    }
    let frame = geometry::Frame::of(style.writing_mode());
    let overflow_block = if frame.is_transposed() {
        style.overflow_x()
    } else {
        style.overflow_y()
    };
    // The textarea effective width includes one scrollbar even if auto overflow does not need one.
    // Layout already counts any actual gutters as padding, so adjust only by the difference.
    let allowance = if matches!(overflow_block, overflow::AUTO | overflow::SCROLL) {
        arena.classic_scrollbar_thickness
    } else {
        CssPixels::default()
    };
    let gutters = classic_scrollbar_gutters(arena, node, style, data).in_frame(geometry::Frame::PHYSICAL, frame);
    allowance - gutters.left - gutters.right
}

/// A resolved px-or-auto inset produced by anchor resolution. It takes
/// precedence over every style read and reports
/// contains_anchor_function() == false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResolvedInsetOverride {
    Auto,
    Pixels(CssPixels),
}

#[derive(Clone, Copy)]
pub(crate) enum InsetValue<'a> {
    FromStyle(&'a ComputedLengthPercentageOrAuto),
    BareAnchor(&'a crate::css::style_value::StyleValueData),
    Resolved(ResolvedInsetOverride),
}

impl<'a> InsetValue<'a> {
    pub(crate) fn auto_value() -> Self {
        Self::Resolved(ResolvedInsetOverride::Auto)
    }

    pub(crate) fn is_auto(self) -> bool {
        match self {
            Self::FromStyle(value) => value.is_auto(),
            Self::BareAnchor(_) => false,
            Self::Resolved(resolved) => matches!(resolved, ResolvedInsetOverride::Auto),
        }
    }

    pub(crate) fn to_px(self, reference: CssPixels) -> CssPixels {
        match self {
            Self::FromStyle(value) => value.to_px(reference),
            Self::BareAnchor(wrapper) => resolve_calc_to_px(std::ptr::from_ref(wrapper).cast(), reference),
            Self::Resolved(ResolvedInsetOverride::Auto) => CssPixels::default(),
            Self::Resolved(ResolvedInsetOverride::Pixels(px)) => px,
        }
    }

    pub(crate) fn contains_percentage(self) -> bool {
        match self {
            Self::FromStyle(value) => value.contains_percentage(),
            Self::BareAnchor(_) | Self::Resolved(_) => false,
        }
    }

    pub(crate) fn contains_anchor_function(self) -> bool {
        match self {
            Self::FromStyle(value) => value
                .length_percentage()
                .is_some_and(|length_percentage| length_percentage.contains_anchor_function()),
            Self::BareAnchor(_) => true,
            Self::Resolved(_) => false,
        }
    }

    pub(crate) fn style_value(self) -> Option<&'a crate::css::style_value::StyleValueData> {
        match self {
            Self::FromStyle(value) => value.length_percentage().map(|value| value.style_value()),
            Self::BareAnchor(wrapper) => Some(wrapper),
            Self::Resolved(_) => None,
        }
    }
}

/// A sizing property whose computed value holds anchor-size() functions, as the abspos engine resolved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResolvedSizeOverride {
    Length(CssPixels),
    Keyword(ComputedSizeKind),
}

/// The sizing and margin properties of one positioned box whose computed values hold anchor-size() functions, with
/// those functions resolved by the abspos engine. A property without one stays None and reads from style, as does a
/// sizing property whose anchor-size() functions all resolve to their fallback values. Margins also carry the zero that
/// auto resolves to in the axes a position area or anchor-center aligns the box in.
/// NB: The properties are those of the frame the box is laid out in, as style reads see them there.
/// https://drafts.csswg.org/css-anchor-position-1/#anchor-size-fn
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ResolvedAnchorSizes {
    pub(crate) width: Option<ResolvedSizeOverride>,
    pub(crate) min_width: Option<ResolvedSizeOverride>,
    pub(crate) max_width: Option<ResolvedSizeOverride>,
    pub(crate) height: Option<ResolvedSizeOverride>,
    pub(crate) min_height: Option<ResolvedSizeOverride>,
    pub(crate) max_height: Option<ResolvedSizeOverride>,
    pub(crate) margin_top: Option<CssPixels>,
    pub(crate) margin_right: Option<CssPixels>,
    pub(crate) margin_bottom: Option<CssPixels>,
    pub(crate) margin_left: Option<CssPixels>,
}

impl ResolvedAnchorSizes {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The computed values `ResolvedAnchorSizes` stands for, which style reads borrow.
#[derive(Default)]
pub(crate) struct AnchorResolvedValues {
    width: Option<ComputedSize>,
    min_width: Option<ComputedSize>,
    max_width: Option<ComputedSize>,
    height: Option<ComputedSize>,
    min_height: Option<ComputedSize>,
    max_height: Option<ComputedSize>,
    margin_top: Option<ComputedLengthPercentageOrAuto>,
    margin_right: Option<ComputedLengthPercentageOrAuto>,
    margin_bottom: Option<ComputedLengthPercentageOrAuto>,
    margin_left: Option<ComputedLengthPercentageOrAuto>,
    /// The frame the box is laid out in, whose sides and axes the values are those of.
    frame: geometry::Frame,
}

impl std::fmt::Debug for AnchorResolvedValues {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("AnchorResolvedValues").finish_non_exhaustive()
    }
}

impl AnchorResolvedValues {
    pub(crate) fn new(resolved: &ResolvedAnchorSizes, frame: geometry::Frame) -> Self {
        let size = |value: Option<ResolvedSizeOverride>| {
            value.map(|value| match value {
                ResolvedSizeOverride::Length(px) => ComputedSize::new(
                    ComputedSizeKind::Length,
                    ComputedStyleValueHandle::length(px.to_double()),
                ),
                ResolvedSizeOverride::Keyword(kind) => ComputedSize::keyword(kind),
            })
        };
        let margin = |value: Option<CssPixels>| {
            value.map(|px| ComputedLengthPercentageOrAuto::new(false, ComputedStyleValueHandle::length(px.to_double())))
        };
        Self {
            width: size(resolved.width),
            min_width: size(resolved.min_width),
            max_width: size(resolved.max_width),
            height: size(resolved.height),
            min_height: size(resolved.min_height),
            max_height: size(resolved.max_height),
            margin_top: margin(resolved.margin_top),
            margin_right: margin(resolved.margin_right),
            margin_bottom: margin(resolved.margin_bottom),
            margin_left: margin(resolved.margin_left),
            frame,
        }
    }
}

/// A padding read: the style's, or zero for a non-devolvable widget.
#[derive(Clone, Copy)]
pub(crate) enum PaddingValue<'a> {
    FromStyle(&'a ComputedLengthPercentageOrAuto, CssPixels),
    Zero,
}

impl PaddingValue<'_> {
    pub(crate) fn to_px(self, reference: CssPixels) -> CssPixels {
        match self {
            Self::FromStyle(value, gutter) => value.to_px(reference) + gutter,
            Self::Zero => CssPixels::default(),
        }
    }

    pub(crate) fn contains_percentage(self) -> bool {
        match self {
            Self::FromStyle(value, _) => value.contains_percentage(),
            Self::Zero => false,
        }
    }
}

/// The layout pass view of a node's computed style: the pure payload view
/// plus the resolved anchor insets the abspos engine threads to the four
/// inset reads of the box it is placing, the line builder's vertical-align
/// keyword substitution, and the padding and border widths a non-devolvable
/// widget drops. Every other read derefs to ComputedValuesView.
#[derive(Clone, Copy)]
pub(crate) struct StyleValues<'a> {
    style: ComputedValuesView<'a>,
    font_override: Option<ComputedValuesView<'a>>,
    resolved_anchor_insets: Option<&'a formatting_context::ResolvedAnchorInsets>,
    anchor_resolved_values: Option<&'a AnchorResolvedValues>,
    vertical_align_override: Option<u8>,
    is_non_devolvable_widget: bool,
    scrollbar_gutters: geometry::Sides,
    frame: geometry::Frame,
}

impl<'a> std::ops::Deref for StyleValues<'a> {
    type Target = ComputedValuesView<'a>;

    fn deref(&self) -> &ComputedValuesView<'a> {
        &self.style
    }
}

impl<'a> StyleValues<'a> {
    #[inline]
    pub(crate) fn new(payloads: ComputedValuesView<'a>) -> Self {
        Self {
            style: payloads,
            font_override: None,
            resolved_anchor_insets: None,
            anchor_resolved_values: None,
            vertical_align_override: None,
            is_non_devolvable_widget: false,
            scrollbar_gutters: geometry::Sides::default(),
            frame: geometry::Frame::PHYSICAL,
        }
    }

    pub(super) fn with_font(mut self, override_style: ComputedValuesView<'a>) -> Self {
        self.font_override = Some(override_style);
        self
    }

    pub(super) fn uses_first_line_font(self) -> bool {
        self.font_override.is_some()
    }

    fn font_style(self) -> ComputedValuesView<'a> {
        self.font_override.unwrap_or(self.style)
    }

    pub(crate) fn font(self) -> &'a crate::css::computed_values::FontValues {
        self.font_style().font()
    }

    pub(crate) fn line_height(self) -> CssPixels {
        self.font_style().line_height()
    }

    pub(crate) fn line_height_is_normal(self) -> bool {
        self.font_style().line_height_is_normal()
    }

    pub(crate) fn first_available_font(self) -> libgfx_rust::font::FontHandle {
        self.font_style().first_available_font()
    }

    pub(crate) fn font_ascent(self) -> f32 {
        self.font_style().font_ascent()
    }

    pub(crate) fn font_descent(self) -> f32 {
        self.font_style().font_descent()
    }

    pub(crate) fn font_x_height(self) -> f32 {
        self.font_style().font_x_height()
    }

    pub(crate) fn font_variant_emoji(self) -> u8 {
        self.font_style().font_variant_emoji()
    }

    pub(crate) fn frozen_font_list(self) -> &'a libgfx_rust::font::FrozenFontList {
        self.font_style().frozen_font_list()
    }

    pub(crate) fn frozen_font_list_ref(self) -> std::sync::Arc<libgfx_rust::font::FrozenFontList> {
        self.font_style().frozen_font_list_ref()
    }

    #[inline]
    pub(crate) fn for_node(pass: &LayoutPass<'a>, node: Node) -> Self {
        let (data, style) = pass.row_and_style(node);
        Self::for_layout_box(
            pass,
            node,
            data,
            style.expect("styled node must publish its style container before layout"),
        )
    }

    pub(super) fn for_layout_box(
        pass: &LayoutPass<'a>,
        node: Node,
        data: &NodeData,
        style: ComputedValuesView<'a>,
    ) -> Self {
        let mut values = StyleValues::new(style).for_kind(data.kind.get()).in_frame(pass.frame);
        values.scrollbar_gutters = classic_scrollbar_gutters(pass.arena(), node, style, data);
        values
    }

    pub(super) fn resolve_scrollbar_gutters(
        self,
        pass: &LayoutPass<'_>,
        node: Node,
        constraints: ContainingBlockConstraints,
        flex_main_size: Option<(bool, Option<CssPixels>)>,
    ) -> Self {
        if pass.arena().classic_scrollbar_thickness == CssPixels::default() {
            return self;
        }
        let row = pass.arena().data(node);
        let gutters = uncapped_classic_scrollbar_gutters(pass.arena(), node, self.style, row);
        let values = self.with_scrollbar_gutters(gutters);
        if row.kind.get() == NodeKind::Viewport || gutters == geometry::Sides::default() {
            return values;
        }
        values.cap_scrollbar_gutters(constraints, flex_main_size)
    }

    /// Caps the reservations in the sizing frame. A flex main size replaces the preferred size in that axis.
    fn cap_scrollbar_gutters(
        self,
        constraints: ContainingBlockConstraints,
        flex_main_size: Option<(bool, Option<CssPixels>)>,
    ) -> Self {
        let mut gutters = self.scrollbar_gutters();
        let without_gutters = self.with_scrollbar_gutters(geometry::Sides::default());
        let zero = CssPixels::default();
        let resolve = |size: &ComputedSize, basis: Option<CssPixels>| {
            (size.is_length_percentage() && (!size.contains_percentage() || basis.is_some()))
                .then(|| size.to_px(basis.unwrap_or_default()))
        };
        let cap = |start: &mut CssPixels, end: &mut CssPixels, inline: bool| {
            if *start == zero && *end == zero {
                return;
            }
            let (size, min, max, basis, border, padding_start, padding_end) = if inline {
                (
                    self.width(),
                    self.min_width(),
                    self.max_width(),
                    constraints.percentage_basis_inline_size,
                    self.border_left_width() + self.border_right_width(),
                    without_gutters.padding_left(),
                    without_gutters.padding_right(),
                )
            } else {
                (
                    self.height(),
                    self.min_height(),
                    self.max_height(),
                    constraints.percentage_basis_block_size,
                    self.border_top_width() + self.border_bottom_width(),
                    without_gutters.padding_top(),
                    without_gutters.padding_bottom(),
                )
            };
            let preferred_size = match flex_main_size {
                Some((main_is_inline, main_size)) if main_is_inline == inline => main_size,
                _ => resolve(size, basis),
            };
            let Some(mut available) = preferred_size else {
                return;
            };
            if let Some(maximum) = resolve(max, basis) {
                available = available.min(maximum);
            }
            if !min.is_auto() {
                let Some(minimum) = resolve(min, basis) else {
                    return;
                };
                available = available.max(minimum);
            }
            if self.box_sizing() == box_sizing::BORDER_BOX {
                available -= border;
                for padding in [padding_start, padding_end] {
                    if !padding.contains_percentage() || constraints.percentage_basis_inline_size.is_some() {
                        available -= padding.to_px(constraints.inline_basis());
                    }
                }
            }
            cap_scrollbar_gutter_axis(start, end, available);
        };
        cap(&mut gutters.left, &mut gutters.right, true);
        cap(&mut gutters.top, &mut gutters.bottom, false);
        self.with_scrollbar_gutters(gutters.in_frame(self.frame, geometry::Frame::PHYSICAL))
    }

    pub(super) fn with_scrollbar_gutters(mut self, physical_gutters: geometry::Sides) -> Self {
        self.scrollbar_gutters = physical_gutters;
        self
    }

    pub(super) fn with_used_scrollbar_gutters(self, cells: &used_values::RootInputCells) -> Self {
        match cells.scrollbar_gutters.get() {
            Some(gutters) => self.with_scrollbar_gutters(gutters),
            None => self,
        }
    }

    pub(super) fn physical_scrollbar_gutters(self) -> geometry::Sides {
        self.scrollbar_gutters
    }

    pub(crate) fn scrollbar_gutters(self) -> geometry::Sides {
        self.scrollbar_gutters.in_frame(geometry::Frame::PHYSICAL, self.frame)
    }

    /// The view as seen from `frame`, whose sides and axes the box's sizes and box model properties are read in.
    #[inline]
    pub(crate) fn in_frame(mut self, frame: geometry::Frame) -> Self {
        self.frame = frame;
        self
    }

    #[inline]
    fn physical(self, side: geometry::Side) -> geometry::Side {
        if self.frame.is_physical() {
            return side;
        }
        self.frame.physical_side(side)
    }

    /// `physical`, unless the frame is transposed and so reads the value of the other physical axis, `transposed`.
    #[inline]
    fn physical_or_transposed<T>(self, physical: T, transposed: T) -> T {
        if self.frame.is_transposed() {
            transposed
        } else {
            physical
        }
    }

    /// Whether the inline-start side is the frame's right side rather than its left side.
    #[inline]
    pub(crate) fn inline_axis_is_reverse(self) -> bool {
        if self.frame.is_physical() {
            return self.style.inline_axis_is_reverse();
        }
        // NB: The left side of a frame is the line-left side, which is inline-start in ltr text.
        self.direction() == direction::RTL
    }

    pub(crate) fn direction(self) -> u8 {
        self.style.used_direction()
    }

    fn inline_start_is_right_for_floats(self) -> bool {
        self.writing_mode() == writing_mode::HORIZONTAL_TB && self.direction() == direction::RTL
    }

    pub(super) fn resolve_float_side(self, value: u8) -> u8 {
        match value {
            float::INLINE_START if self.inline_start_is_right_for_floats() => float::RIGHT,
            float::INLINE_END if self.inline_start_is_right_for_floats() => float::LEFT,
            float::INLINE_START => float::LEFT,
            float::INLINE_END => float::RIGHT,
            _ => value,
        }
    }

    pub(super) fn resolve_clear_side(self, value: u8) -> u8 {
        match value {
            clear::INLINE_START if self.inline_start_is_right_for_floats() => clear::RIGHT,
            clear::INLINE_END if self.inline_start_is_right_for_floats() => clear::LEFT,
            clear::INLINE_START => clear::LEFT,
            clear::INLINE_END => clear::RIGHT,
            _ => value,
        }
    }

    /// Whether the block-start side is the frame's bottom side rather than its top side.
    #[inline]
    pub(crate) fn block_axis_is_reverse(self) -> bool {
        if self.frame.is_physical() {
            return self.style.block_axis_is_reverse();
        }
        false
    }

    #[inline]
    pub(crate) fn unresolved_width(self) -> &'a ComputedSize {
        self.physical_or_transposed(self.style.width(), self.style.height())
    }

    #[inline]
    pub(crate) fn unresolved_height(self) -> &'a ComputedSize {
        self.physical_or_transposed(self.style.height(), self.style.width())
    }

    #[inline]
    pub(crate) fn unresolved_min_width(self) -> &'a ComputedSize {
        self.physical_or_transposed(self.style.min_width(), self.style.min_height())
    }

    #[inline]
    pub(crate) fn unresolved_min_height(self) -> &'a ComputedSize {
        self.physical_or_transposed(self.style.min_height(), self.style.min_width())
    }

    #[inline]
    pub(crate) fn unresolved_max_width(self) -> &'a ComputedSize {
        self.physical_or_transposed(self.style.max_width(), self.style.max_height())
    }

    #[inline]
    pub(crate) fn unresolved_max_height(self) -> &'a ComputedSize {
        self.physical_or_transposed(self.style.max_height(), self.style.max_width())
    }

    /// The preferred aspect ratio as a width to height fraction in the frame.
    #[inline]
    pub(crate) fn css_preferred_aspect_ratio(self) -> (CssPixels, CssPixels) {
        let (numerator, denominator) = self.style.css_preferred_aspect_ratio();
        if self.frame.is_transposed() {
            (denominator, numerator)
        } else {
            (numerator, denominator)
        }
    }

    #[inline]
    pub(crate) fn border_spacing_horizontal(self) -> CssPixels {
        self.physical_or_transposed(
            self.style.border_spacing_horizontal(),
            self.style.border_spacing_vertical(),
        )
    }

    #[inline]
    pub(crate) fn border_spacing_vertical(self) -> CssPixels {
        self.physical_or_transposed(
            self.style.border_spacing_vertical(),
            self.style.border_spacing_horizontal(),
        )
    }

    #[inline]
    fn physical_margin(self, side: geometry::Side) -> &'a ComputedLengthPercentageOrAuto {
        match side {
            geometry::Side::Top => self.style.margin_top(),
            geometry::Side::Right => self.style.margin_right(),
            geometry::Side::Bottom => self.style.margin_bottom(),
            geometry::Side::Left => self.style.margin_left(),
        }
    }

    #[inline]
    pub(crate) fn unresolved_margin_top(self) -> &'a ComputedLengthPercentageOrAuto {
        self.physical_margin(self.physical(geometry::Side::Top))
    }

    #[inline]
    pub(crate) fn unresolved_margin_right(self) -> &'a ComputedLengthPercentageOrAuto {
        self.physical_margin(self.physical(geometry::Side::Right))
    }

    #[inline]
    pub(crate) fn unresolved_margin_bottom(self) -> &'a ComputedLengthPercentageOrAuto {
        self.physical_margin(self.physical(geometry::Side::Bottom))
    }

    #[inline]
    pub(crate) fn unresolved_margin_left(self) -> &'a ComputedLengthPercentageOrAuto {
        self.physical_margin(self.physical(geometry::Side::Left))
    }

    #[inline]
    fn physical_border(self, side: geometry::Side) -> (CssPixels, u8, u32) {
        match side {
            geometry::Side::Top => (
                self.style.border_top_width(),
                self.style.border_top_style(),
                self.style.border_top_color(),
            ),
            geometry::Side::Right => (
                self.style.border_right_width(),
                self.style.border_right_style(),
                self.style.border_right_color(),
            ),
            geometry::Side::Bottom => (
                self.style.border_bottom_width(),
                self.style.border_bottom_style(),
                self.style.border_bottom_color(),
            ),
            geometry::Side::Left => (
                self.style.border_left_width(),
                self.style.border_left_style(),
                self.style.border_left_color(),
            ),
        }
    }

    #[inline]
    pub(crate) fn border_top_style(self) -> u8 {
        self.physical_border(self.physical(geometry::Side::Top)).1
    }

    #[inline]
    pub(crate) fn border_right_style(self) -> u8 {
        self.physical_border(self.physical(geometry::Side::Right)).1
    }

    #[inline]
    pub(crate) fn border_bottom_style(self) -> u8 {
        self.physical_border(self.physical(geometry::Side::Bottom)).1
    }

    #[inline]
    pub(crate) fn border_left_style(self) -> u8 {
        self.physical_border(self.physical(geometry::Side::Left)).1
    }

    #[inline]
    pub(crate) fn border_top_color(self) -> u32 {
        self.physical_border(self.physical(geometry::Side::Top)).2
    }

    #[inline]
    pub(crate) fn border_right_color(self) -> u32 {
        self.physical_border(self.physical(geometry::Side::Right)).2
    }

    #[inline]
    pub(crate) fn border_bottom_color(self) -> u32 {
        self.physical_border(self.physical(geometry::Side::Bottom)).2
    }

    #[inline]
    pub(crate) fn border_left_color(self) -> u32 {
        self.physical_border(self.physical(geometry::Side::Left)).2
    }

    /// The view for a box of `kind`. A non-devolvable widget is drawn natively to fill its box, so author padding and
    /// borders don't apply to it.
    #[inline]
    pub(crate) fn for_kind(mut self, kind: NodeKind) -> Self {
        self.is_non_devolvable_widget = node_facts::kind_is_non_devolvable_widget(kind);
        self
    }

    pub(crate) fn with_resolved_insets(
        mut self,
        resolved: Option<&'a formatting_context::ResolvedAnchorInsets>,
    ) -> Self {
        self.resolved_anchor_insets = resolved;
        self
    }

    pub(crate) fn with_anchor_resolved_values(mut self, resolved: Option<&'a AnchorResolvedValues>) -> Self {
        // FIXME: Map the resolved values into the frame of a box that lays out its contents in another writing mode
        //        than its containing block, rather than reading its computed values there.
        self.anchor_resolved_values = resolved.filter(|resolved| resolved.frame == self.frame);
        self
    }

    pub(crate) fn width(self) -> &'a ComputedSize {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.width.as_ref())
            .unwrap_or_else(|| unresolvable_anchor_size_or(self.unresolved_width(), auto_computed_size()))
    }

    pub(crate) fn min_width(self) -> &'a ComputedSize {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.min_width.as_ref())
            .unwrap_or_else(|| unresolvable_anchor_size_or(self.unresolved_min_width(), auto_computed_size()))
    }

    pub(crate) fn max_width(self) -> &'a ComputedSize {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.max_width.as_ref())
            .unwrap_or_else(|| unresolvable_anchor_size_or(self.unresolved_max_width(), none_computed_size()))
    }

    pub(crate) fn height(self) -> &'a ComputedSize {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.height.as_ref())
            .unwrap_or_else(|| unresolvable_anchor_size_or(self.unresolved_height(), auto_computed_size()))
    }

    /// Whether the box is a table row, row group or cell, whose 'min-height' and 'max-height' are ignored.
    // NB: "In CSS 2.1, the effect of 'min-height' and 'max-height' on tables, inline tables, table cells, table rows,
    //     and row groups is undefined." https://www.w3.org/TR/CSS22/visudet.html#min-max-heights
    // INTEROP: Other engines ignore them on table cells, rows and row groups.
    fn ignores_min_and_max_height(self) -> bool {
        let display = self.display();
        display.is_table_cell() || display.is_table_row() || display.is_table_row_group_kind()
    }

    pub(crate) fn min_height(self) -> &'a ComputedSize {
        if self.ignores_min_and_max_height() {
            return auto_computed_size();
        }
        self.anchor_resolved_values
            .and_then(|resolved| resolved.min_height.as_ref())
            .unwrap_or_else(|| unresolvable_anchor_size_or(self.unresolved_min_height(), auto_computed_size()))
    }

    pub(crate) fn max_height(self) -> &'a ComputedSize {
        if self.ignores_min_and_max_height() {
            return none_computed_size();
        }
        self.anchor_resolved_values
            .and_then(|resolved| resolved.max_height.as_ref())
            .unwrap_or_else(|| unresolvable_anchor_size_or(self.unresolved_max_height(), none_computed_size()))
    }

    pub(crate) fn margin_top(self) -> &'a ComputedLengthPercentageOrAuto {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.margin_top.as_ref())
            .unwrap_or_else(|| self.unresolved_margin_top())
    }

    pub(crate) fn margin_right(self) -> &'a ComputedLengthPercentageOrAuto {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.margin_right.as_ref())
            .unwrap_or_else(|| self.unresolved_margin_right())
    }

    pub(crate) fn margin_bottom(self) -> &'a ComputedLengthPercentageOrAuto {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.margin_bottom.as_ref())
            .unwrap_or_else(|| self.unresolved_margin_bottom())
    }

    pub(crate) fn margin_left(self) -> &'a ComputedLengthPercentageOrAuto {
        self.anchor_resolved_values
            .and_then(|resolved| resolved.margin_left.as_ref())
            .unwrap_or_else(|| self.unresolved_margin_left())
    }

    fn bare_anchor_wrapper(self, physical_side: geometry::Side) -> Option<&'a crate::css::style_value::StyleValueData> {
        let values = self.style.surround();
        let handle = match physical_side {
            geometry::Side::Top => &values.top_anchor_inset_wrapper,
            geometry::Side::Right => &values.right_anchor_inset_wrapper,
            geometry::Side::Bottom => &values.bottom_anchor_inset_wrapper,
            geometry::Side::Left => &values.left_anchor_inset_wrapper,
        };
        // SAFETY: The node's style group payload retains the wrapper for the
        // view's lifetime.
        unsafe {
            handle
                .pointer
                .cast::<crate::css::style_value::StyleValueData>()
                .as_ref()
        }
    }

    fn inset_value(self, side: geometry::Side) -> InsetValue<'a> {
        // NB: The abspos engine resolves anchor functions per side of the frame it lays the box out in.
        if let Some(resolved) = self.resolved_anchor_insets.and_then(|insets| insets.override_for(side)) {
            return InsetValue::Resolved(resolved);
        }
        let physical_side = self.physical(side);
        if let Some(wrapper) = self.bare_anchor_wrapper(physical_side) {
            return InsetValue::BareAnchor(wrapper);
        }
        let values = self.style.surround();
        InsetValue::FromStyle(match physical_side {
            geometry::Side::Top => &values.inset.top,
            geometry::Side::Right => &values.inset.right,
            geometry::Side::Bottom => &values.inset.bottom,
            geometry::Side::Left => &values.inset.left,
        })
    }

    pub(crate) fn inset_top(self) -> InsetValue<'a> {
        self.inset_value(geometry::Side::Top)
    }

    pub(crate) fn inset_right(self) -> InsetValue<'a> {
        self.inset_value(geometry::Side::Right)
    }

    pub(crate) fn inset_bottom(self) -> InsetValue<'a> {
        self.inset_value(geometry::Side::Bottom)
    }

    pub(crate) fn inset_left(self) -> InsetValue<'a> {
        self.inset_value(geometry::Side::Left)
    }

    // AD-HOC: CSS UI only says a non-devolvable widget keeps its native appearance whatever its border; it doesn't say
    //         the border takes no room, nor anything about padding. A native control fills its box, so its border
    //         widths and its padding read as zero.
    fn padding_unless_non_devolvable(
        self,
        padding: &'a ComputedLengthPercentageOrAuto,
        gutter: CssPixels,
    ) -> PaddingValue<'a> {
        if self.is_non_devolvable_widget {
            PaddingValue::Zero
        } else {
            PaddingValue::FromStyle(padding, gutter)
        }
    }

    fn border_width_unless_non_devolvable(self, width: CssPixels) -> CssPixels {
        if self.is_non_devolvable_widget {
            CssPixels::default()
        } else {
            width
        }
    }

    #[inline]
    fn physical_padding(self, side: geometry::Side) -> PaddingValue<'a> {
        let gutters = self.scrollbar_gutters;
        let (padding, gutter) = match side {
            geometry::Side::Top => (self.style.padding_top(), gutters.top),
            geometry::Side::Right => (self.style.padding_right(), gutters.right),
            geometry::Side::Bottom => (self.style.padding_bottom(), gutters.bottom),
            geometry::Side::Left => (self.style.padding_left(), gutters.left),
        };
        self.padding_unless_non_devolvable(padding, gutter)
    }

    #[inline]
    pub(crate) fn padding_top(self) -> PaddingValue<'a> {
        self.physical_padding(self.physical(geometry::Side::Top))
    }

    #[inline]
    pub(crate) fn padding_right(self) -> PaddingValue<'a> {
        self.physical_padding(self.physical(geometry::Side::Right))
    }

    #[inline]
    pub(crate) fn padding_bottom(self) -> PaddingValue<'a> {
        self.physical_padding(self.physical(geometry::Side::Bottom))
    }

    #[inline]
    pub(crate) fn padding_left(self) -> PaddingValue<'a> {
        self.physical_padding(self.physical(geometry::Side::Left))
    }

    #[inline]
    pub(crate) fn border_top_width(self) -> CssPixels {
        self.border_width_unless_non_devolvable(self.physical_border(self.physical(geometry::Side::Top)).0)
    }

    #[inline]
    pub(crate) fn border_right_width(self) -> CssPixels {
        self.border_width_unless_non_devolvable(self.physical_border(self.physical(geometry::Side::Right)).0)
    }

    #[inline]
    pub(crate) fn border_bottom_width(self) -> CssPixels {
        self.border_width_unless_non_devolvable(self.physical_border(self.physical(geometry::Side::Bottom)).0)
    }

    #[inline]
    pub(crate) fn border_left_width(self) -> CssPixels {
        self.border_width_unless_non_devolvable(self.physical_border(self.physical(geometry::Side::Left)).0)
    }

    pub(crate) fn with_vertical_align_keyword(mut self, keyword: u8) -> Self {
        self.vertical_align_override = Some(keyword);
        self
    }

    pub(crate) fn vertical_align_is_keyword(self) -> bool {
        self.vertical_align_override.is_some() || self.style.box_values().vertical_align.is_keyword
    }

    pub(crate) fn vertical_align_keyword(self) -> u8 {
        self.vertical_align_override
            .unwrap_or_else(|| self.style.box_values().vertical_align.keyword)
    }
}

/// `size`, or `initial` when `size` holds an anchor function that is unresolvable and has no fallback value.
/// https://drafts.csswg.org/css-anchor-position-1/#anchor-size-resolution
/// If no fallback value is specified, it makes the declaration referencing it invalid at computed-value time.
/// NB: Outside of the resolutions the abspos engine installs, an anchor function is unresolvable.
fn unresolvable_anchor_size_or<'a>(size: &'a ComputedSize, initial: &'static ComputedSize) -> &'a ComputedSize {
    if !size.contains_anchor_function() {
        return size;
    }
    let mut percentage_basis = CssPixels::default();
    // SAFETY: The callback context is the percentage basis, live for this synchronous resolution.
    let resolved = unsafe {
        resolve_calc_with_external_resolutions(
            size.length_percentage().calculated_pointer(),
            percentage_basis,
            (&raw mut percentage_basis).cast(),
            Some(resolve_unresolvable_anchor_function),
        )
    };
    if resolved.resolved { size } else { initial }
}

/// A px calc node, holding one reference for the external-resolution snapshot that releases it.
pub(crate) fn calc_node_create_px_dimension(value: f64) -> *const c_void {
    crate::css::calc::calc_node_create_numeric_dimension(
        formatting_context::CALC_NUMERIC_KIND_LENGTH,
        value,
        crate::css::style_compute::px_length_unit(),
    )
    .cast()
}

/// The calc node the fallback value of an unresolvable anchor() or anchor-size() function resolves to, or null when
/// it has none. Nested anchor functions resolve through `resolve_non_math_function`.
/// https://drafts.csswg.org/css-anchor-position-1/#anchor-resolution
///
/// # Safety
/// `callback_context` must be what `resolve_non_math_function` expects, and stay live for the resolution.
pub(crate) unsafe fn anchor_function_fallback_node(
    fallback_value: &crate::css::style_value::RetainedStyleValueData,
    percentage_basis: CssPixels,
    callback_context: *mut c_void,
    resolve_non_math_function: unsafe extern "C" fn(*mut c_void, *const c_void) -> *const c_void,
) -> *const c_void {
    use crate::css::style_value::StyleValueData;
    match fallback_value.optional_data() {
        None => std::ptr::null(),
        Some(StyleValueData::Length { value, unit }) => {
            // Computed anchor() fallbacks hold absolute lengths only; relative
            // units carry NaN canonical ratios.
            let ratio = crate::css::style_compute::LENGTH_UNIT_CANONICAL_PX_RATIOS[*unit as usize];
            assert!(ratio.is_finite());
            calc_node_create_px_dimension(CssPixels::nearest_value_for(*value * ratio).to_double())
        }
        Some(StyleValueData::Percentage { value }) => {
            calc_node_create_px_dimension(percentage_basis.to_double() * (value / 100.0))
        }
        Some(StyleValueData::Calculated { .. }) => {
            // SAFETY: The anchor function shell retains the fallback calculation for
            // this synchronous resolution.
            let resolved = unsafe {
                resolve_calc_with_external_resolutions(
                    fallback_value.pointer().cast(),
                    percentage_basis,
                    callback_context,
                    Some(resolve_non_math_function),
                )
            };
            if !resolved.resolved {
                return std::ptr::null();
            }
            calc_node_create_px_dimension(resolved.value)
        }
        // SAFETY: The outer anchor function shell retains the nested one for this synchronous resolution.
        Some(StyleValueData::Anchor { .. } | StyleValueData::AnchorSize { .. }) => unsafe {
            resolve_non_math_function(callback_context, fallback_value.pointer().cast())
        },
        Some(_) => {
            unreachable!("anchor function fallback must be a length, percentage, calculation or anchor function")
        }
    }
}

/// Resolves an anchor() or anchor-size() function outside the abspos engine, where it is unresolvable and resolves
/// to its fallback value. The callback context is the percentage basis.
unsafe extern "C" fn resolve_unresolvable_anchor_function(context: *mut c_void, shell: *const c_void) -> *const c_void {
    use crate::css::style_value::StyleValueData;
    // SAFETY: The context is the percentage basis resolve_calc_with_unresolvable_anchor_functions passes.
    let percentage_basis = unsafe { *context.cast::<CssPixels>() };
    // SAFETY: `shell` is the live style value the calc core's non-math-function node retains.
    match unsafe { &*shell.cast::<StyleValueData>() }.anchor_name_and_fallback() {
        Some((_, _, fallback_value)) => unsafe {
            anchor_function_fallback_node(
                fallback_value,
                percentage_basis,
                context,
                resolve_unresolvable_anchor_function,
            )
        },
        None => std::ptr::null(),
    }
}

/// Resolves `calculated`, whose anchor functions are unresolvable, to px. A function without a fallback value makes
/// the declaration invalid at computed-value time, which this approximates as zero.
pub(crate) fn resolve_calc_with_unresolvable_anchor_functions(
    calculated: *const c_void,
    percentage_basis: CssPixels,
) -> f64 {
    resolve_calc_with_unresolvable_anchor_functions_if_valid(calculated, percentage_basis).unwrap_or(0.0)
}

/// Resolves `calculated`, whose anchor functions are unresolvable, to px, or to none where a function without a
/// fallback value makes the declaration invalid at computed-value time.
pub(crate) fn resolve_calc_with_unresolvable_anchor_functions_if_valid(
    calculated: *const c_void,
    mut percentage_basis: CssPixels,
) -> Option<f64> {
    // SAFETY: The callback context is the percentage basis, live for this synchronous resolution.
    let resolved = unsafe {
        resolve_calc_with_external_resolutions(
            calculated,
            percentage_basis,
            (&raw mut percentage_basis).cast(),
            Some(resolve_unresolvable_anchor_function),
        )
    };
    resolved.resolved.then_some(resolved.value)
}

pub(crate) unsafe fn resolve_calc_with_external_resolutions(
    calculated: *const c_void,
    percentage_basis: CssPixels,
    callback_context: *mut c_void,
    resolve_non_math_function: Option<unsafe extern "C" fn(*mut c_void, *const c_void) -> *const c_void>,
) -> crate::css::calc::FfiResolvedCalc {
    use crate::css::calc::{
        CalcExternalResolutionKind, CalcNode, calc_root_from_calculated, collect_external_resolutions,
        resolve_calculated,
    };

    let context = px_calc_resolution_context(percentage_basis);
    let root = unsafe { &*calc_root_from_calculated(calculated) };
    let mut externals = Vec::new();
    collect_external_resolutions(root, &mut externals);
    if let Some(resolve_non_math_function) = resolve_non_math_function {
        for resolution in &mut externals {
            if resolution.kind == CalcExternalResolutionKind::NonMathFunction {
                let node = unsafe { resolve_non_math_function(callback_context, resolution.source.pointer().cast()) }
                    .cast::<CalcNode>();
                // SAFETY: The resolver hands back one reference to each node it resolves.
                resolution.resolved_node = (!node.is_null()).then(|| unsafe { std::sync::Arc::from_raw(node) });
            }
        }
    }
    resolve_calculated(
        unsafe { &*calculated.cast::<crate::css::style_value::StyleValueData>() },
        &context,
        &externals,
        true,
    )
}
