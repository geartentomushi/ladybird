/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::css_pixels::{CssPixelRect, CssPixels};
use crate::css::style_value::StyleValueData;
use crate::layout::node_data::{NodeKind, NodeSlotId};
use crate::layout::svg_formatting_context::css_pixel_rect_of;
use crate::painting::node_painting;
use crate::painting::paint_read::PaintRead;
use crate::painting::paintable_geometry;
use crate::painting::style_queries;
use libgfx_rust::matrix::multiply_affine;
use libgfx_rust::{AffineTransform, FloatRect, MaskKind, WindingRule};

pub(crate) fn first_child_paintable_of_kind(
    arena: &impl PaintRead,
    paintable: NodeSlotId,
    kind: NodeKind,
) -> Option<NodeSlotId> {
    let node = arena
        .children(paintable)
        .find(|&node| arena.node_kind_if_live(node) == Some(kind))?;
    arena.paintable_row_is_populated(node).then_some(node)
}

/// The transform from objectBoundingBox content units of `resource_box`, a mask, clip path or pattern box, to the user
/// space of the element it was laid out for.
pub(crate) fn object_bounding_box_content_units_transform(
    arena: &impl PaintRead,
    resource_box: NodeSlotId,
) -> AffineTransform {
    let bounding_box = css_pixel_rect_of(
        paintable_geometry::committed_object_bounding_box_of_svg_resource_target(arena, resource_box)
            .unwrap_or_default(),
    );
    AffineTransform {
        values: [
            bounding_box.width.to_float(),
            0.0,
            0.0,
            bounding_box.height.to_float(),
            bounding_box.x.to_float(),
            bounding_box.y.to_float(),
        ],
    }
}

/// The masking area of the mask that `target` references, in the target's user space, as layout resolved it. A mask
/// layer with an empty area clips the target away entirely.
pub(crate) fn mask_area(arena: &impl PaintRead, target: NodeSlotId) -> Option<CssPixelRect> {
    if !arena
        .node_kind_if_live(target)
        .is_some_and(node_painting::supports_svg_masking)
    {
        return None;
    }
    let mask_box = first_child_paintable_of_kind(arena, target, NodeKind::SVGMaskBox)?;
    if !mask_layer_indices(arena, mask_box).is_empty() {
        return None;
    }
    paintable_geometry::committed_svg_mask_area_in_target_user_space(arena, mask_box).map(css_pixel_rect_of)
}

pub(crate) fn mask_layer_indices(arena: &impl PaintRead, mask_box: NodeSlotId) -> std::sync::Arc<[usize]> {
    arena
        .with_committed_fragment_link(mask_box, |link| {
            link.and_then(|link| link.fragment.svg()?.mask_layer_indices.clone())
        })
        .unwrap_or_default()
}

pub(crate) fn layered_mask_resources(
    arena: &impl PaintRead,
    target: NodeSlotId,
) -> impl Iterator<Item = (NodeSlotId, std::sync::Arc<[usize]>)> + '_ {
    arena.children(target).filter_map(|resource| {
        if arena.node_kind_if_live(resource) != Some(NodeKind::SVGMaskBox) {
            return None;
        }
        let indices = mask_layer_indices(arena, resource);
        (!indices.is_empty()).then_some((resource, indices))
    })
}

pub(crate) fn mask_resource_area(
    arena: &impl PaintRead,
    target: NodeSlotId,
    resource: NodeSlotId,
) -> Option<CssPixelRect> {
    let area =
        paintable_geometry::committed_svg_mask_area_in_target_user_space(arena, resource).map(css_pixel_rect_of)?;
    if arena
        .node_kind_if_live(target)
        .is_some_and(style_queries::kind_is_svg_element_box)
    {
        return Some(area);
    }
    Some(area.translated_by(paintable_geometry::absolute_border_box_rect(arena, target).location()))
}

fn committed_local_transform(arena: &impl PaintRead, slot: NodeSlotId) -> AffineTransform {
    paintable_geometry::committed_svg_geometry(arena, slot)
        .map_or_else(AffineTransform::identity, |geometry| geometry.local_transform.into())
}

/// https://drafts.csswg.org/css-masking-1/#ClipPathElement
/// If a child element is made invisible by display or visibility it does not contribute to the
/// clipping path.
fn contributes_to_clip_path(arena: &impl PaintRead, node: NodeSlotId) -> bool {
    arena.node_style_if_live(node).is_some_and(|style| {
        style.visibility() == crate::css::css_enums::visibility::VISIBLE && !style.display().is_none()
    })
}

struct ClipPathBoundingBox {
    min_x: CssPixels,
    min_y: CssPixels,
    max_x: CssPixels,
    max_y: CssPixels,
    has_points: bool,
}

impl ClipPathBoundingBox {
    fn add_rect(&mut self, rect: CssPixelRect) {
        self.add_point(rect.x, rect.y);
        self.add_point(rect.right(), rect.bottom());
    }

    fn add_point(&mut self, x: CssPixels, y: CssPixels) {
        if !self.has_points {
            self.min_x = x;
            self.min_y = y;
            self.max_x = x;
            self.max_y = y;
            self.has_points = true;
            return;
        }
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }
}

/// https://drafts.csswg.org/css-masking-1/#ClipPathElement
/// When the clipPath element contains multiple child elements, the silhouettes of the child
/// elements are logically OR'd together to create a single silhouette which is then used to
/// restrict the region onto which paint can be applied.
fn svg_clip_path_geometry_bounds(
    arena: &impl PaintRead,
    node: NodeSlotId,
    additional_transform: AffineTransform,
    is_inside_text: bool,
) -> Option<CssPixelRect> {
    let kind = arena.node_kind_if_live(node)?;
    let style = arena.node_style_if_live(node)?;
    let is_visible = style.visibility() == crate::css::css_enums::visibility::VISIBLE;
    let is_text = matches!(kind, NodeKind::SVGTextBox | NodeKind::SVGTextPathBox);
    // A hidden span within contributing text can have visible descendants.
    if style.display().is_none() || !(is_visible || (is_inside_text && is_text)) {
        return None;
    }
    let mut bounding_box = ClipPathBoundingBox {
        min_x: CssPixels::default(),
        min_y: CssPixels::default(),
        max_x: CssPixels::default(),
        max_y: CssPixels::default(),
        has_points: false,
    };
    if is_visible && node_painting::is_svg_path(kind) {
        let path = paintable_geometry::committed_svg_path(arena, node)?;
        if kind == NodeKind::SVGGeometryBox || !path.is_empty() {
            let [x, y, width, height] = path.copy_transformed(additional_transform.values).bounding_box();
            let bounds = css_pixel_rect_of(FloatRect::new(x, y, width, height));
            if kind == NodeKind::SVGGeometryBox {
                return Some(bounds);
            }
            bounding_box.add_rect(bounds);
        }
    }
    for child_node in arena.children(node) {
        let Some(child_kind) = arena.node_kind_if_live(child_node) else {
            continue;
        };
        if crate::layout::node_facts::kind_is_svg_resource_box(child_kind) {
            continue;
        }
        if !arena.paintable_row_is_populated(child_node) || !node_painting::is_svg(child_kind) {
            continue;
        }
        let child_transform = multiply_affine(additional_transform, committed_local_transform(arena, child_node));
        let Some(child_bounds) = svg_clip_path_geometry_bounds(arena, child_node, child_transform, is_text) else {
            continue;
        };
        bounding_box.add_rect(child_bounds);
    }
    if !bounding_box.has_points {
        return None;
    }
    Some(CssPixelRect::new(
        bounding_box.min_x,
        bounding_box.min_y,
        bounding_box.max_x - bounding_box.min_x,
        bounding_box.max_y - bounding_box.min_y,
    ))
}

// An empty clipping path completely clips away the element that had the clip-path property applied.
pub(crate) fn clip_area(arena: &impl PaintRead, target: NodeSlotId) -> Option<CssPixelRect> {
    if !arena
        .node_kind_if_live(target)
        .is_some_and(node_painting::supports_svg_masking)
    {
        return None;
    }
    let clip_box = first_child_paintable_of_kind(arena, target, NodeKind::SVGClipBox)?;
    let mut clip_path_transform = committed_local_transform(arena, clip_box);
    if paintable_geometry::committed_svg_resource_content_units_are_object_bounding_box(arena, clip_box) {
        clip_path_transform = multiply_affine(
            object_bounding_box_content_units_transform(arena, clip_box),
            clip_path_transform,
        );
    }
    Some(svg_clip_path_geometry_bounds(arena, clip_box, clip_path_transform, false).unwrap_or_default())
}

fn css_box_clip_path_box(arena: &impl PaintRead, target: NodeSlotId) -> Option<(NodeSlotId, AffineTransform)> {
    if arena
        .node_kind_if_live(target)
        .is_none_or(style_queries::kind_is_svg_element_box)
    {
        return None;
    }
    let clip_box = first_child_paintable_of_kind(arena, target, NodeKind::SVGClipBox)?;
    let clip_path_transform = multiply_affine(
        css_box_clip_path_content_transform(arena, target, clip_box),
        committed_local_transform(arena, clip_box),
    );
    Some((clip_box, clip_path_transform))
}

pub(crate) fn css_box_clip_path_content_transform(
    arena: &impl PaintRead,
    target: NodeSlotId,
    clip_box: NodeSlotId,
) -> AffineTransform {
    let zoom = arena
        .node_style_if_live(target)
        .map_or(1.0, |style| style.effective_zoom());
    let user_space_to_css_box = AffineTransform::identity().scaled(zoom, zoom);
    if paintable_geometry::committed_svg_resource_content_units_are_object_bounding_box(arena, clip_box) {
        return multiply_affine(
            user_space_to_css_box,
            object_bounding_box_content_units_transform(arena, clip_box),
        );
    }
    user_space_to_css_box
}

fn lone_shape_of_clip_path(arena: &impl PaintRead, clip_box: NodeSlotId) -> Option<NodeSlotId> {
    // NB: A clipping path that is clipped itself is more than its shape.
    if arena
        .node_style_if_live(clip_box)
        .is_some_and(|style| style_queries::clip_path_has_value(style.mask()))
    {
        return None;
    }
    let mut contributing_children = arena.children(clip_box).filter(|&child| {
        arena.paintable_row_is_populated(child)
            && arena.node_kind_if_live(child).is_some_and(node_painting::is_svg)
            && contributes_to_clip_path(arena, child)
    });
    let (Some(shape), None) = (contributing_children.next(), contributing_children.next()) else {
        return None;
    };
    (arena.node_kind_if_live(shape) == Some(NodeKind::SVGGeometryBox)
        && paintable_geometry::committed_svg_path(arena, shape).is_some()
        && arena
            .node_style_if_live(shape)
            .is_some_and(|style| !style_queries::clip_path_has_value(style.mask())))
    .then_some(shape)
}

/// The clipping path of the `<clipPath>` that `target`, a CSS box, references, where it is the silhouette of a single
/// shape.
pub(crate) fn css_box_clip_path_of_lone_shape(
    arena: &impl PaintRead,
    target: NodeSlotId,
) -> Option<(libgfx_rust::path::Path, WindingRule)> {
    let (clip_box, clip_path_transform) = css_box_clip_path_box(arena, target)?;
    let shape = lone_shape_of_clip_path(arena, clip_box)?;
    let path = paintable_geometry::committed_svg_path(arena, shape)?;
    let style = arena.node_style_if_live(shape)?;
    let transform = multiply_affine(clip_path_transform, committed_local_transform(arena, shape));
    let winding_rule = if style.inherited_svg().clip_rule == crate::css::css_enums::fill_rule::EVENODD {
        WindingRule::EvenOdd
    } else {
        WindingRule::Nonzero
    };
    Some((path.copy_transformed(transform.values), winding_rule))
}

/// The area, in the user space of `target`, of the content of the `<clipPath>` that `target`, a CSS box, references,
/// where the clipping path is recorded as a mask.
// FIXME: A clipping path that is recorded as a mask does not limit hit testing.
pub(crate) fn css_box_clip_path_mask_area(arena: &impl PaintRead, target: NodeSlotId) -> Option<CssPixelRect> {
    let (clip_box, clip_path_transform) = css_box_clip_path_box(arena, target)?;
    if lone_shape_of_clip_path(arena, clip_box).is_some() {
        return None;
    }
    Some(svg_clip_path_geometry_bounds(arena, clip_box, clip_path_transform, false).unwrap_or_default())
}

pub(crate) fn mask_kind(arena: &impl PaintRead, target: NodeSlotId) -> MaskKind {
    let Some(mask_box) = first_child_paintable_of_kind(arena, target, NodeKind::SVGMaskBox) else {
        return MaskKind::Alpha;
    };
    arena
        .node_style_if_live(target)
        .and_then(|style| style_queries::handle_value(&style.mask().mask_mode))
        .and_then(|mode| style_queries::comma_items(mode).first().copied())
        .and_then(mask_mode_override)
        .unwrap_or_else(|| mask_resource_kind(arena, mask_box))
}

pub(crate) fn mask_mode_override(value: &StyleValueData) -> Option<MaskKind> {
    use crate::css::css_enums::keyword;
    match value {
        StyleValueData::Keyword {
            keyword: keyword::ALPHA,
        } => Some(MaskKind::Alpha),
        StyleValueData::Keyword {
            keyword: keyword::LUMINANCE,
        } => Some(MaskKind::Luminance),
        _ => None,
    }
}

pub(crate) fn mask_resource_kind(arena: &impl PaintRead, mask_box: NodeSlotId) -> MaskKind {
    use crate::css::css_enums::keyword;
    let Some(style) = arena.node_style_if_live(mask_box) else {
        return MaskKind::Alpha;
    };
    match style_queries::handle_value(&style.mask().mask_type) {
        Some(StyleValueData::Keyword { keyword }) if *keyword == keyword::LUMINANCE => MaskKind::Luminance,
        _ => MaskKind::Alpha,
    }
}
