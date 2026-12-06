/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::computed_value_views::ComputedValuesView;
use crate::css::css_enums::{overflow, overflow_anchor, positioning, writing_mode};
use crate::css::css_pixels::{CssPixelPoint, CssPixelRect, CssPixels};
use crate::css::style::tree::StyleNodeID;
use crate::layout::LayoutNodeArena;
use crate::layout::node_data::{NodeKind, NodeSlotId};
use crate::layout::node_facts;
use crate::painting::paint_read::{GeometryRead, PaintRead, PaintRow};
use crate::painting::visual_context::node_values;
use crate::painting::{paintable_geometry, scroll_snap, style_queries, text_fragment};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Scroller {
    Viewport,
    Element(StyleNodeID),
}

impl Scroller {
    fn row(self, arena: &LayoutNodeArena) -> NodeSlotId {
        match self {
            Self::Viewport => arena.layout_root(),
            Self::Element(element) => arena.bound_row(element),
        }
    }

    fn style(self, rows: &impl PaintRead, scroller: NodeSlotId) -> Option<ComputedValuesView<'_>> {
        let source = match self {
            Self::Viewport => style_queries::document_element_box_under(rows, scroller)?,
            Self::Element(_) => scroller,
        };
        rows.node_style_if_live(source)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockStart {
    Top,
    Left,
    Right,
}

impl BlockStart {
    fn of(style: ComputedValuesView<'_>) -> Self {
        if style.writing_mode() == writing_mode::HORIZONTAL_TB {
            Self::Top
        } else if style.block_axis_is_reverse() {
            Self::Right
        } else {
            Self::Left
        }
    }

    fn position(self, rect: CssPixelRect) -> CssPixels {
        match self {
            Self::Top => rect.top(),
            Self::Left => rect.left(),
            Self::Right => rect.right(),
        }
    }

    fn offset(self, point: CssPixelPoint) -> CssPixels {
        match self {
            Self::Top => point.y,
            Self::Left | Self::Right => point.x,
        }
    }

    fn adjust(self, mut offset: CssPixelPoint, movement: CssPixels) -> CssPixelPoint {
        match self {
            Self::Top => offset.y += movement,
            Self::Left | Self::Right => offset.x += movement,
        }
        offset
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AnchorSnapshot {
    pub(crate) scroller: Scroller,
    anchor: StyleNodeID,
    block_start: BlockStart,
    block_position: CssPixels,
    block_offset: CssPixels,
}

pub(crate) struct AnchorAdjustment {
    pub(crate) slot: NodeSlotId,
    pub(crate) previous_offset: CssPixelPoint,
    pub(crate) offset: CssPixelPoint,
}

pub(crate) fn capture(arena: &LayoutNodeArena, focused_editable: Option<StyleNodeID>) -> Vec<AnchorSnapshot> {
    let rows = arena.paintable_rows();
    std::iter::once(arena.layout_root())
        .chain(arena.scrolled_element_rows())
        .filter_map(|scroller| {
            let offset = arena.row_scroll_offset(scroller);
            if offset == CssPixelPoint::default() || !rows.paintable_row_is_populated(scroller) {
                return None;
            }
            let scroller_identity = if rows.node_kind_if_live(scroller) == Some(NodeKind::Viewport) {
                Scroller::Viewport
            } else {
                Scroller::Element(arena.dom_node_style_node(scroller)?)
            };
            let style = scroller_identity.style(&rows, scroller)?;
            let block_start = BlockStart::of(style);
            let block_offset = block_start.offset(offset);
            let snap_axes = scroll_snap::snap_axes_of_scroll_container(&rows, scroller);
            if !style_queries::is_scroll_container(&rows, scroller)
                || block_offset == CssPixels::default()
                || style.overflow_anchor() == overflow_anchor::NONE
                || match block_start {
                    BlockStart::Top => snap_axes.y,
                    BlockStart::Left | BlockStart::Right => snap_axes.x,
                }
            {
                return None;
            }
            let scrollport = paintable_geometry::absolute_padding_box_rect(&rows, scroller);
            let viewing_region = scroll_snap::scroll_snapport_rect(&rows, scroller, scrollport).translated_by(offset);
            if let Some(pending) = arena
                .pending_scroll_anchors
                .get(&scroller_identity)
                .filter(|pending| pending.block_start == block_start && pending.block_offset == block_offset)
            {
                return Some(*pending);
            }
            let preferred = focused_editable.map(|element| arena.bound_row(element)).filter(|&row| {
                belongs_to_scroller(&rows, scroller, row)
                    && candidate_rect(&rows, row)
                        .is_some_and(|rect| clip_candidate_rect(&rows, scroller, row, rect).intersects(viewing_region))
            });
            let (anchor, rect) = select_anchor(arena, &rows, scroller, preferred, viewing_region)?;
            Some(AnchorSnapshot {
                scroller: scroller_identity,
                anchor,
                block_start,
                block_position: block_start.position(rect) - block_start.position(scrollport),
                block_offset,
            })
        })
        .collect()
}

impl AnchorSnapshot {
    pub(crate) fn adjustment(self, arena: &LayoutNodeArena, rows: &impl PaintRead) -> Option<AnchorAdjustment> {
        let scroller = self.scroller.row(arena);
        let anchor = arena.bound_row(self.anchor);
        let previous_offset = arena.row_scroll_offset(scroller);
        if !rows.paintable_row_is_populated(scroller)
            || !style_queries::is_scroll_container(rows, scroller)
            || self.block_start.offset(previous_offset) != self.block_offset
            || BlockStart::of(self.scroller.style(rows, scroller)?) != self.block_start
            || !belongs_to_scroller(rows, scroller, anchor)
            || has_suppression_trigger(arena, rows, self.scroller, scroller, anchor)
        {
            return None;
        }
        let rect = candidate_rect(rows, anchor)?;
        let scrollport = paintable_geometry::absolute_padding_box_rect(rows, scroller);
        let movement = self.block_start.position(rect) - self.block_start.position(scrollport) - self.block_position;
        Some(AnchorAdjustment {
            slot: scroller,
            previous_offset,
            offset: self.block_start.adjust(previous_offset, movement),
        })
    }
}

// https://drafts.csswg.org/css-scroll-anchoring-1/#suppression-triggers
pub(crate) fn is_suppression_style_change(old: ComputedValuesView<'_>, new: ComputedValuesView<'_>) -> bool {
    let (old_box, new_box) = (old.surround(), new.surround());
    let (old_transform, new_transform) = (old.transform(), new.transform());
    old.position() != new.position()
        || old_box.inset != new_box.inset
        || old_box.top_anchor_inset != new_box.top_anchor_inset
        || old_box.right_anchor_inset != new_box.right_anchor_inset
        || old_box.bottom_anchor_inset != new_box.bottom_anchor_inset
        || old_box.left_anchor_inset != new_box.left_anchor_inset
        || old_box.margin != new_box.margin
        || old_box.padding != new_box.padding
        || old.sizing() != new.sizing()
        || old_transform.transformations != new_transform.transformations
        || old_transform.translate != new_transform.translate
        || old_transform.rotate != new_transform.rotate
        || old_transform.scale != new_transform.scale
}

fn has_suppression_trigger(
    arena: &LayoutNodeArena,
    rows: &impl PaintRead,
    scroller_identity: Scroller,
    scroller: NodeSlotId,
    anchor: NodeSlotId,
) -> bool {
    if match scroller_identity {
        Scroller::Viewport => !arena.scroll_anchor_out_of_flow_changes.is_empty(),
        Scroller::Element(scroller) => arena.scroll_anchor_out_of_flow_changes.iter().any(|&element| {
            std::iter::successors(arena.flat_tree_parent(element), |&node| arena.flat_tree_parent(node))
                .any(|node| node == scroller)
        }),
    } {
        return true;
    }
    let mut node = anchor;
    loop {
        if arena
            .dom_node_style_node(node)
            .is_some_and(|id| arena.scroll_anchor_style_changes.contains(&id))
        {
            return true;
        }
        if node == scroller {
            return false;
        }
        let Some(parent) = rows.node_parent_if_live(node) else {
            return false;
        };
        node = parent;
    }
}

fn excludes_subtree(rows: &impl PaintRead, scroller: NodeSlotId, node: NodeSlotId) -> bool {
    rows.node_style_if_live(node).is_some_and(|style| {
        let position = node_facts::node_position(Some(style));
        style.overflow_anchor() == overflow_anchor::NONE
            || matches!(position, positioning::FIXED | positioning::STICKY)
            || (position == positioning::ABSOLUTE
                && rows
                    .node_containing_block_if_live(node)
                    .is_some_and(|block| !rows.is_inclusive_ancestor_of(scroller, block)))
            || style_queries::has_css_transform(rows, node, style)
    })
}

fn separates_anchor_candidates(rows: &impl PaintRead, node: NodeSlotId) -> bool {
    style_queries::is_scroll_container(rows, node) && paintable_geometry::has_scrollable_overflow(rows, node)
}

fn belongs_to_scroller(rows: &impl PaintRead, scroller: NodeSlotId, mut node: NodeSlotId) -> bool {
    if node == scroller || excludes_subtree(rows, scroller, node) {
        return false;
    }
    while let Some(parent) = rows.node_parent_if_live(node) {
        if parent == scroller {
            return true;
        }
        if separates_anchor_candidates(rows, parent) || excludes_subtree(rows, scroller, parent) {
            return false;
        }
        node = parent;
    }
    false
}

fn candidate_rect(rows: &impl PaintRead, node: NodeSlotId) -> Option<CssPixelRect> {
    let kind = rows.node_kind_if_live(node)?;
    let rect = if node_facts::kind_is_text(kind) {
        let mut bounds = CssPixelRect::default();
        text_fragment::for_each_fragment_of_nodes(rows, rows.text_fragments(node).as_slice(), |_, _, fragment| {
            bounds.unite(text_fragment::absolute_rect(rows, fragment));
            true
        });
        bounds
    } else if rows.paintable_row_is_populated(node) {
        let (visible_x, visible_y) = rows.node_style_if_live(node).map_or((true, true), |style| {
            if (style.effects().clip_is_rect && style.is_absolutely_positioned())
                || style_queries::has_paint_containment(rows, node, style)
            {
                return (false, false);
            }
            (
                style.overflow_x() == overflow::VISIBLE,
                style.overflow_y() == overflow::VISIBLE,
            )
        });
        if (visible_x || visible_y)
            && let Some(mut rect) = paintable_geometry::scrollable_overflow_rect(rows, node)
        {
            if !visible_x || !visible_y {
                let border_box = paintable_geometry::absolute_border_box_rect(rows, node);
                if !visible_x {
                    rect.x = border_box.x;
                    rect.width = border_box.width;
                }
                if !visible_y {
                    rect.y = border_box.y;
                    rect.height = border_box.height;
                }
            }
            rect
        } else {
            paintable_geometry::absolute_border_box_rect(rows, node)
        }
    } else {
        return None;
    };
    (!rect.is_empty()).then_some(rect)
}

fn clip_candidate_rect(
    rows: &impl PaintRead,
    scroller: NodeSlotId,
    node: NodeSlotId,
    mut rect: CssPixelRect,
) -> CssPixelRect {
    let mut container = rows.node_containing_block_if_live(node);
    while let Some(block) = container.filter(|&block| block != scroller && rows.paintable_row_is_populated(block)) {
        if let Some(clip) = node_values::overflow_clip_rect(rows, block) {
            rect = rect.intersected(clip);
            if rect.is_empty() {
                break;
            }
        }
        container = rows.node_containing_block_if_live(block);
    }
    rect
}

fn select_anchor(
    arena: &LayoutNodeArena,
    rows: &impl PaintRead,
    scroller: NodeSlotId,
    preferred: Option<NodeSlotId>,
    region: CssPixelRect,
) -> Option<(StyleNodeID, CssPixelRect)> {
    // https://drafts.csswg.org/css-scroll-anchoring-1/#candidate-examination
    enum Visit {
        Examine(NodeSlotId, bool),
        Fallback(StyleNodeID, CssPixelRect),
    }
    let mut pending = vec![match preferred {
        Some(preferred) => Visit::Examine(preferred, false),
        None => Visit::Examine(rows.node_first_child_if_live(scroller)?, true),
    }];
    while let Some(visit) = pending.pop() {
        let node = match visit {
            Visit::Examine(node, siblings) => {
                if siblings && let Some(sibling) = rows.node_next_sibling_if_live(node) {
                    pending.push(Visit::Examine(sibling, true));
                }
                node
            }
            Visit::Fallback(anchor, rect) => return Some((anchor, rect)),
        };
        if excludes_subtree(rows, scroller, node) {
            continue;
        }
        let non_atomic_inline = rows.node(node).is_some_and(|row| row.is_fragmented_inline());
        if !non_atomic_inline && let Some(rect) = candidate_rect(rows, node) {
            if !rect.intersects(region) {
                continue;
            }
            if let Some(anchor) = arena.dom_node_style_node(node) {
                let visible_rect = clip_candidate_rect(rows, scroller, node, rect);
                if visible_rect.intersects(region) {
                    if region.contains_rect(rect) {
                        return Some((anchor, rect));
                    }
                    pending.push(Visit::Fallback(anchor, rect));
                }
            }
        }
        if !separates_anchor_candidates(rows, node)
            && let Some(child) = rows.node_first_child_if_live(node)
        {
            pending.push(Visit::Examine(child, true));
        }
    }
    None
}
