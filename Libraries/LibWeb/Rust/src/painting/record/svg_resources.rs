/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::css_pixels::{CssPixelRect, CssPixels};
use crate::layout::fragment_tree::SvgMarkerPlacement;
use crate::layout::geometry::{Frame, Side};
use crate::layout::node_data::{NodeKind, NodeSlotId};
use crate::painting::display_list::builder::PendingInlineClip;
use crate::painting::display_list::commands::ContextRef;
use crate::painting::display_list::recorder::{IsolatedGroupEffects, OpenRecorderGroup};
use crate::painting::paint_read::{GeometryRead, PaintRead};
use crate::painting::paintable_data::FfiPixelBox;
use crate::painting::paintable_geometry;
use crate::painting::record::order_tree::ProducerKind;
use crate::painting::record::paint::svg::SvgContextPaint;
use crate::painting::record::trace::{Action, Observer, Operation};
use crate::painting::record::{PaintPhase, PaintRecorder};
use crate::painting::visual_context::build::{
    BoxFacts, compute_svg_viewport_transform_data, foreign_object_content_transform_data, svg_viewport_transform_of,
};
use crate::painting::visual_context::node_values::border_radii_data;
use crate::painting::visual_context::{ClipData, EffectNodeData, EffectNodeIndex, MaskData, MaskLayerOrigin};
use libgfx_rust::path::Path;
use libgfx_rust::{AffineTransform, CompositingAndBlendingOperator, FloatPoint, FloatRect, MaskKind, multiply_affine};
use smallvec::SmallVec;

const MAX_LAYERED_MASK_RECORDINGS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MaskLayerSet {
    CssAndSvg,
    SvgTraversal,
}

#[derive(Clone, Copy)]
pub(crate) struct SvgResourceWalk {
    pub enclosing_context: ContextRef,
    pub draws_clip_path_geometry: bool,
    // The rect of the recording's space, outside any group recorded under a transform, that whatever consumes the
    // resource clips it to: the mask region or the pattern tile. Clipping the resource's groups to it bounds their
    // ink, filters included, without changing what they draw.
    pub consumer_clip_rect: FloatRect,
}

fn affine_of_matrix(matrix: libgfx_rust::FloatMatrix4x4) -> AffineTransform {
    matrix.extract_2d_affine()
}

// Both spaces record in user units scaled by the device pixel ratio. That scale cancels out of the linear part.
pub(super) fn scale_affine_for_device_pixels(mut transform: AffineTransform, device_scale: f32) -> AffineTransform {
    transform.values[4] *= device_scale;
    transform.values[5] *= device_scale;
    transform
}

fn transformed_rect_clip(transform: AffineTransform, rect: FloatRect, clip: &ClipData) -> PendingInlineClip {
    if transform.b() == 0.0 && transform.c() == 0.0 {
        let mapped = transform.map_rect(rect);
        let mut corner_radii = clip.corner_radii;
        let scale_x = transform.a().abs();
        let scale_y = transform.d().abs();
        let mut has_corner_radii = false;
        for corner in [
            &mut corner_radii.top_left,
            &mut corner_radii.top_right,
            &mut corner_radii.bottom_right,
            &mut corner_radii.bottom_left,
        ] {
            corner.horizontal_radius = (corner.horizontal_radius as f32 * scale_x).round() as i32;
            corner.vertical_radius = (corner.vertical_radius as f32 * scale_y).round() as i32;
            has_corner_radii |= corner.horizontal_radius != 0 || corner.vertical_radius != 0;
        }
        if !has_corner_radii {
            return PendingInlineClip::intersecting_float_rect(mapped);
        }
        return PendingInlineClip::intersecting_rounded_rect(mapped, corner_radii);
    }
    PendingInlineClip::intersecting_path(
        &transformed_rect_path(transform, rect),
        libgfx_rust::WindingRule::Nonzero,
    )
}

fn transformed_rect_path(transform: AffineTransform, rect: FloatRect) -> Path {
    let corners = [
        FloatPoint { x: rect.x, y: rect.y },
        FloatPoint {
            x: rect.x + rect.width,
            y: rect.y,
        },
        FloatPoint {
            x: rect.x + rect.width,
            y: rect.y + rect.height,
        },
        FloatPoint {
            x: rect.x,
            y: rect.y + rect.height,
        },
    ]
    .map(|corner| transform.map_point(corner));
    let mut path = Path::new();
    path.move_to(corners[0]);
    for corner in &corners[1..] {
        path.line_to(*corner);
    }
    path.close();
    path
}

fn transformed_int_rect_clip(transform: AffineTransform, rect: libgfx_rust::IntRect) -> PendingInlineClip {
    transformed_float_rect_clip(transform, rect.to_float())
}

pub(crate) fn transformed_float_rect_clip(transform: AffineTransform, rect: FloatRect) -> PendingInlineClip {
    if transform.b() == 0.0 && transform.c() == 0.0 {
        return PendingInlineClip::intersecting_float_rect(transform.map_rect(rect));
    }
    PendingInlineClip::intersecting_path(
        &transformed_rect_path(transform, rect),
        libgfx_rust::WindingRule::Nonzero,
    )
}

impl<O: Observer> PaintRecorder<'_, O> {
    /// The masks the visual context update gave `paintable` that are in `set`, each with the effect node that
    /// composites its content, outermost first.
    fn mask_effects_of(&self, paintable: NodeSlotId, set: MaskLayerSet) -> SmallVec<[(EffectNodeIndex, MaskData); 3]> {
        let Some(tree) = self.paint_state.visual_context_tree.as_deref() else {
            return SmallVec::new();
        };
        let include_css_layers = set == MaskLayerSet::CssAndSvg
            || self
                .source
                .node_kind_if_live(paintable)
                .is_some_and(crate::painting::node_painting::is_svg);
        self.source
            .with_paintable_visual_context_node_handles(paintable, |handles| {
                handles
                    .shared_effects()
                    .iter()
                    .filter_map(|effect| match &tree.effect_nodes[effect.0 as usize].data {
                        EffectNodeData::Mask(mask)
                            if include_css_layers || mask.origin != MaskLayerOrigin::CssMaskLayers =>
                        {
                            Some((*effect, *mask))
                        }
                        _ => None,
                    })
                    .collect()
            })
    }

    /// Declares the content of the masks of `paintable` that are in `set`. Returns whether an SVG mask or clip path
    /// that covers no area leaves nothing of an SVG box, whose masks then declare no content.
    pub(crate) fn declare_mask_contents(&mut self, paintable: NodeSlotId, set: MaskLayerSet) -> bool {
        let masks = self.mask_effects_of(paintable, set);
        if set == MaskLayerSet::SvgTraversal && masks.iter().any(|(_, mask)| mask.rect.is_empty()) {
            return true;
        }
        for (effect, mask) in masks {
            let group = self.recorder.begin_mask_content();
            match mask.origin {
                MaskLayerOrigin::CssMaskLayers => {
                    self.trace_paint(Operation::Named(Some(paintable), "css-mask"), |this| {
                        this.paint_css_mask_layers(paintable, mask.rect);
                    });
                }
                MaskLayerOrigin::SvgMask | MaskLayerOrigin::SvgClip => {
                    self.record_referenced_svg_mask_or_clip_content(
                        paintable,
                        mask.origin,
                        AffineTransform::identity(),
                        mask.rect.to_float(),
                    );
                }
            }
            self.recorder.finish_mask_content(group, effect, mask.rect);
        }
        false
    }

    // The referenced mask or clip path is laid out as a resource subtree below the element
    // referencing it, so a change inside it reaches the element as descendant damage.
    pub(crate) fn paints_svg_mask_or_clip_resource_subtree(&self, paintable: NodeSlotId) -> bool {
        self.first_child_paintable_of_kind(paintable, NodeKind::SVGMaskBox)
            .is_some()
            || self
                .first_child_paintable_of_kind(paintable, NodeKind::SVGClipBox)
                .is_some()
    }

    fn first_child_paintable_of_kind(&self, paintable: NodeSlotId, kind: NodeKind) -> Option<NodeSlotId> {
        crate::painting::svg_masking::first_child_paintable_of_kind(self.source, paintable, kind)
    }

    fn record_referenced_svg_mask_or_clip_content(
        &mut self,
        target: NodeSlotId,
        origin: MaskLayerOrigin,
        target_to_enclosing_space: AffineTransform,
        consumer_clip_rect: FloatRect,
    ) {
        let (resource_kind, draws_clip_path_geometry, producer) = match origin {
            MaskLayerOrigin::SvgMask => (NodeKind::SVGMaskBox, false, "svg-mask"),
            MaskLayerOrigin::SvgClip => (NodeKind::SVGClipBox, true, "svg-clip"),
            MaskLayerOrigin::CssMaskLayers => unreachable!("CSS mask layers are painted, not walked"),
        };
        let Some(resource_box) = self.first_child_paintable_of_kind(target, resource_kind) else {
            return;
        };
        self.record_svg_mask_or_clip_box(
            target,
            resource_box,
            target_to_enclosing_space,
            consumer_clip_rect,
            draws_clip_path_geometry,
            producer,
        );
    }

    pub(crate) fn record_layered_svg_mask(
        &mut self,
        target: NodeSlotId,
        resource_box: NodeSlotId,
        clip_rect: FloatRect,
    ) {
        self.record_svg_mask_or_clip_box(
            target,
            resource_box,
            self.recorder
                .ambient_inline_transform()
                .unwrap_or_else(AffineTransform::identity),
            clip_rect,
            false,
            "svg-mask",
        );
    }

    fn svg_mask_needs_recording(&self, target: NodeSlotId, resource: NodeSlotId) -> bool {
        crate::painting::svg_masking::mask_resource_area(self.source, target, resource)
            .is_some_and(|area| !self.converter.enclosing_device_rect(area).is_empty())
    }

    fn svg_mask_recording_cost(&mut self, resource: NodeSlotId) -> usize {
        if let Some(&cost) = self.svg_mask_recording_costs.get(&resource) {
            return cost;
        }
        let cost = (1 + self.descendant_svg_mask_recording_cost(resource, true)).min(MAX_LAYERED_MASK_RECORDINGS + 1);
        self.svg_mask_recording_costs.insert(resource, cost);
        cost
    }

    fn descendant_svg_mask_recording_cost(&mut self, target: NodeSlotId, includes_layered_masks: bool) -> usize {
        let source = self.source;
        let mut cost = 0usize;
        for child in source.children(target) {
            let child_cost = match source.node_kind_if_live(child) {
                Some(NodeKind::SVGMaskBox) => {
                    let indices = crate::painting::svg_masking::mask_layer_indices(source, child);
                    if (!includes_layered_masks && !indices.is_empty()) || !self.svg_mask_needs_recording(target, child)
                    {
                        continue;
                    }
                    self.svg_mask_recording_cost(child).saturating_mul(indices.len().max(1))
                }
                Some(NodeKind::SVGClipBox) => self.descendant_svg_mask_recording_cost(child, false),
                _ => self.descendant_svg_mask_recording_cost(child, includes_layered_masks),
            };
            cost = cost.saturating_add(child_cost);
            if cost > MAX_LAYERED_MASK_RECORDINGS {
                return MAX_LAYERED_MASK_RECORDINGS + 1;
            }
        }
        cost
    }

    fn record_first_local_svg_mask(
        &mut self,
        target: NodeSlotId,
        resource: NodeSlotId,
        mode_override: Option<MaskKind>,
        effect_rect: libgfx_rust::IntRect,
    ) {
        let area = crate::painting::svg_masking::mask_resource_area(self.source, target, resource).unwrap_or_default();
        let rect = self.converter.enclosing_device_rect(area);
        let transform = self
            .recorder
            .ambient_inline_transform()
            .unwrap_or_else(AffineTransform::identity);
        if rect.is_empty() {
            self.recorder.fill_rect_with_compositing_and_blending_operator(
                effect_rect,
                libgfx_rust::Color(0),
                CompositingAndBlendingOperator::Normal,
                crate::painting::force_dark::ForceDarkRole::None,
            );
            return;
        }
        self.record_with_inline_clips(&[transformed_int_rect_clip(transform, rect)], |this| {
            let mut group = this.recorder.begin_isolated_group();
            this.recorder.fill_rect(
                rect,
                libgfx_rust::Color(0xffffffff),
                crate::painting::force_dark::ForceDarkRole::None,
            );
            this.recorder.begin_group_mask(&mut group);
            this.recorder.fill_rect_with_compositing_and_blending_operator(
                rect,
                libgfx_rust::Color(0),
                CompositingAndBlendingOperator::Normal,
                crate::painting::force_dark::ForceDarkRole::None,
            );
            this.record_layered_svg_mask(target, resource, transform.map_rect(rect.to_float()));
            this.recorder.finish_isolated_group(
                group,
                transform.map_rect(rect.to_float()),
                CompositingAndBlendingOperator::Normal,
                mode_override
                    .unwrap_or_else(|| crate::painting::svg_masking::mask_resource_kind(this.source, resource)),
            );
        });
    }

    fn record_svg_mask_or_clip_box(
        &mut self,
        target: NodeSlotId,
        resource_box: NodeSlotId,
        target_to_enclosing_space: AffineTransform,
        consumer_clip_rect: FloatRect,
        draws_clip_path_geometry: bool,
        producer: &'static str,
    ) {
        let content_units_object_bbox =
            crate::painting::paintable_geometry::committed_svg_resource_content_units_are_object_bounding_box(
                self.source,
                resource_box,
            );
        let target_is_css_box = crate::painting::style_queries::is_clipped_as_css_box(self.source, target);
        let mut content_units_transform_in_recorded_space = if target_is_css_box && draws_clip_path_geometry {
            crate::painting::svg_masking::css_box_clip_path_content_transform(self.source, target, resource_box)
        } else if content_units_object_bbox {
            crate::painting::svg_masking::object_bounding_box_content_units_transform(self.source, resource_box)
        } else {
            AffineTransform::identity()
        };
        let device_scale = self.inputs.device_pixels_per_css_pixel as f32;
        content_units_transform_in_recorded_space =
            scale_affine_for_device_pixels(content_units_transform_in_recorded_space, device_scale);
        let mut target_to_enclosing_space = target_to_enclosing_space;
        if target_is_css_box {
            // A CSS box records in absolute layout pixels.
            let origin = crate::painting::paintable_geometry::absolute_border_box_rect(self.source, target).location();
            target_to_enclosing_space = multiply_affine(
                target_to_enclosing_space,
                AffineTransform {
                    values: [
                        1.0,
                        0.0,
                        0.0,
                        1.0,
                        origin.x.to_float() * device_scale,
                        origin.y.to_float() * device_scale,
                    ],
                },
            );
        }
        let root_transform = multiply_affine(target_to_enclosing_space, content_units_transform_in_recorded_space);
        // A mask's output is coverage rather than color anyone sees, and a luminance mask's lightness is its alpha,
        // so force-dark stays out of it. Patterns keep it: they render as page content.
        let suspended_force_dark = self.recorder.suspend_force_dark();
        self.trace_paint(Operation::Named(Some(target), producer), |this| {
            this.walk_svg_resource(
                resource_box,
                root_transform,
                true,
                draws_clip_path_geometry,
                consumer_clip_rect,
            );
        });
        self.recorder.restore_force_dark(suspended_force_dark);
    }

    fn paint_css_mask_layers(&mut self, paintable: NodeSlotId, effect_rect: libgfx_rust::IntRect) {
        let layout_arena = self.source;
        let style = layout_arena
            .node_style_if_live(paintable)
            .expect("the mask recording target holds a live layout node");
        let is_root_element = crate::painting::style_queries::node_is_root_element(layout_arena, paintable);
        let is_svg = layout_arena
            .node_kind_if_live(paintable)
            .is_some_and(crate::painting::node_painting::is_svg);
        if layout_arena.node_kind_if_live(paintable) == Some(NodeKind::InlineNode)
            && !crate::painting::style_queries::has_unclipped_mask_layer(style.mask())
            && !crate::painting::style_queries::mask_border_has_image(style.mask())
        {
            let suspended_force_dark = self.recorder.suspend_force_dark();
            crate::painting::record::paint::inline_box::paint_mask_layers(self, paintable);
            self.recorder.restore_force_dark(suspended_force_dark);
            return;
        }
        let resolved = crate::painting::record::paint::background_resolution::resolve_mask_layers(
            self,
            paintable,
            style,
            effect_rect,
        );
        let mask = style.mask();
        if !is_svg
            && !is_root_element
            && layout_arena
                .node_kind_if_live(paintable)
                .is_some_and(crate::layout::node_facts::kind_is_box)
            && paintable_geometry::fragment_count(layout_arena, paintable) > 1
            && !crate::painting::style_queries::has_unclipped_mask_layer(mask)
            && !crate::painting::style_queries::mask_references_fragment_url(mask)
            && !crate::painting::style_queries::mask_border_has_image(mask)
            && resolved.layered_mask_bounds.is_none()
        {
            let suspended_force_dark = self.recorder.suspend_force_dark();
            self.paint_fragmented_box_mask(paintable, style);
            self.recorder.restore_force_dark(suspended_force_dark);
            return;
        }
        // SVG ignores a single unavailable mask image, but an unavailable layer still contributes
        // transparent black when it is composited with other layers.
        if is_svg && matches!(resolved.layers.as_slice(), [layer] if layer.image_is_unavailable) {
            let rect = self.converter.enclosing_device_rect(resolved.background_rect);
            self.recorder.fill_rect(
                rect,
                libgfx_rust::Color(0xffffffff),
                crate::painting::force_dark::ForceDarkRole::None,
            );
            return;
        }
        let mut resources = resolved
            .layers
            .iter()
            .filter_map(|layer| layer.mask_resource.map(|resource| (resource, layer.mask_mode_override)));
        let fallback_mask = resources.next().filter(|&first_mask| {
            self.record_first_local_masks_only
                || std::iter::once(first_mask)
                    .chain(resources)
                    .try_fold(0, |cost, (resource, _)| {
                        let cost = if self.svg_mask_needs_recording(paintable, resource) {
                            cost + self.svg_mask_recording_cost(resource)
                        } else {
                            cost
                        };
                        (cost <= MAX_LAYERED_MASK_RECORDINGS).then_some(cost)
                    })
                    .is_none()
        });
        // A mask's output is coverage rather than color anyone sees, and a luminance mask's lightness is its alpha,
        // so force-dark stays out of it.
        let suspended_force_dark = self.recorder.suspend_force_dark();
        if let Some((first_mask, mode_override)) = fallback_mask {
            let previous = std::mem::replace(&mut self.record_first_local_masks_only, true);
            self.record_first_local_svg_mask(paintable, first_mask, mode_override, effect_rect);
            self.record_first_local_masks_only = previous;
        } else {
            // FIXME: Respect `image-rendering` here.
            let inputs = crate::painting::record::paint::background_resolution::BackgroundPaintInputs {
                part: crate::painting::visual_context::BackgroundPart::Box,
                resolved,
                // https://drafts.csswg.org/css-backgrounds-3/#corner-clipping
                // Although border images are not affected by border-radius, other effects that clip painting or event
                // handling to the border, padding, or content edge must clip to their respective curves.
                border_radii: border_radii_data(style, layout_arena, paintable),
                image_rendering: crate::css::css_enums::image_rendering::AUTO,
                is_root_element,
                visible_device_rect: None,
                border_fragment: None,
                fragment: None,
            };
            crate::painting::record::paint::background::paint_resolved_background(self, paintable, &inputs);
        }
        if !is_svg && crate::painting::style_queries::mask_border_has_image(style.mask()) {
            self.paint_mask_border(paintable, style);
        }
        self.recorder.restore_force_dark(suspended_force_dark);
    }

    fn paint_fragmented_box_mask(
        &mut self,
        paintable: NodeSlotId,
        style: crate::css::computed_value_views::ComputedValuesView<'_>,
    ) {
        use crate::painting::record::paint::{background, background_resolution, border};
        let source = self.source;
        let frame = Frame::of(style.writing_mode());
        let slice = style.misc_layout().box_decoration_break == crate::css::css_enums::box_decoration_break::SLICE;
        let rects = paintable_geometry::absolute_border_box_rects_of_fragments(source, paintable);
        let sides = |index| {
            (
                paintable_geometry::committed_fragment_padding(source, paintable, index),
                paintable_geometry::committed_fragment_border(source, paintable, index),
            )
        };
        let sizes = |rect: CssPixelRect| {
            if frame.is_physical() {
                (rect.width, rect.height)
            } else {
                (rect.height, rect.width)
            }
        };
        let (inline_size, block_size, slice_edges) = if slice {
            let (inline_size, block_size) = rects.iter().copied().map(sizes).fold(
                (CssPixels::default(), CssPixels::default()),
                |(max_inline, total_block), (inline, block)| (max_inline.max(inline), total_block + block),
            );
            let (first_padding, first_border) = sides(0);
            let (last_padding, last_border) = sides(rects.len() - 1);
            let with_block_end = |mut first: FfiPixelBox, last: FfiPixelBox| {
                match frame.physical_side(Side::Bottom) {
                    Side::Top => first.top = last.top,
                    Side::Right => first.right = last.right,
                    Side::Bottom => first.bottom = last.bottom,
                    Side::Left => first.left = last.left,
                }
                first
            };
            (
                inline_size,
                block_size,
                (
                    with_block_end(first_padding, last_padding),
                    with_block_end(first_border, last_border),
                ),
            )
        } else {
            Default::default()
        };
        let mut block_offset = CssPixels::default();
        for (index, fragment_rect) in rects.into_iter().enumerate() {
            let (fragment_inline, fragment_block) = sizes(fragment_rect);
            let (positioning_rect, edges) = if slice {
                let inline_shift = if style.inline_axis_is_reverse() {
                    fragment_inline - inline_size
                } else {
                    CssPixels::default()
                };
                let block_shift = if frame.vertical_axis_is_reversed() {
                    block_offset + fragment_block - block_size
                } else {
                    -block_offset
                };
                let rect = if frame.is_physical() {
                    CssPixelRect::new(
                        fragment_rect.x + inline_shift,
                        fragment_rect.y + block_shift,
                        inline_size,
                        block_size,
                    )
                } else {
                    CssPixelRect::new(
                        fragment_rect.x + block_shift,
                        fragment_rect.y + inline_shift,
                        block_size,
                        inline_size,
                    )
                };
                (rect, slice_edges)
            } else {
                (fragment_rect, sides(index))
            };
            block_offset += fragment_block;
            if fragment_rect.is_empty() {
                continue;
            }
            let resolved =
                background_resolution::resolve_clipped_box_mask_layers(self, paintable, style, positioning_rect, edges);
            let border_radii = crate::painting::visual_context::node_values::piece_border_radii_data(
                style,
                positioning_rect.width,
                positioning_rect.height,
                border::ALL_PIECE_EDGES,
            );
            let clip = self.converter.rounded_device_rect(fragment_rect);
            let isolate = resolved.layers.iter().rev().skip(1).any(|layer| {
                layer
                    .mask_composite
                    .is_some_and(|operator| operator != CompositingAndBlendingOperator::Normal)
            });
            let inputs = background_resolution::BackgroundPaintInputs {
                part: crate::painting::visual_context::BackgroundPart::Box,
                resolved,
                border_radii,
                image_rendering: crate::css::css_enums::image_rendering::AUTO,
                is_root_element: false,
                visible_device_rect: Some(clip),
                border_fragment: None,
                fragment: None,
            };
            self.record_with_inline_clips(&[PendingInlineClip::intersecting_device_rect(clip)], |this| {
                let group = isolate.then(|| this.recorder.begin_isolated_group());
                background::paint_resolved_background(this, paintable, &inputs);
                if let Some(group) = group {
                    let bounds = this
                        .recorder
                        .ambient_inline_transform()
                        .map_or(clip.to_float(), |transform| transform.map_rect(clip.to_float()));
                    this.recorder.finish_isolated_group(
                        group,
                        bounds,
                        CompositingAndBlendingOperator::Normal,
                        MaskKind::Alpha,
                    );
                }
            });
        }
    }

    // https://drafts.csswg.org/css-masking-1/#masking-with-the-mask-border-image
    fn paint_mask_border(
        &mut self,
        paintable: NodeSlotId,
        style: crate::css::computed_value_views::ComputedValuesView<'_>,
    ) {
        use crate::painting::record::paint::{border, border_image};
        // INTEROP: The spec masks the element by the mask layers and the mask border image one after the other, but
        //          engines that support a mask border paint it into the same mask as the mask layers, so content that
        //          either of them covers stays visible.
        // INTEROP: The spec has a mask border image that can't be displayed not mask the element, but engines that
        //          support a mask border mask the element by it as by an image that paints nothing, which also keeps
        //          an element whose mask border image is still loading from flashing unmasked.
        // INTEROP: The spec leaves the content under the middle part of a mask border image whose slice has no fill
        //          unmasked, but engines that support a mask border paint nothing there, like for a border image, so
        //          it masks that content out.
        // FIXME: Respect mask-border-mode: luminance.
        let border_widths = border::present_css_border_widths(
            style,
            crate::painting::paintable_geometry::committed_border(self.source, paintable),
            border::ALL_PIECE_EDGES,
        );
        let border_box_rect = crate::painting::paintable_geometry::absolute_border_box_rect(self.source, paintable);
        border_image::paint_nine_piece_image(
            self,
            paintable,
            style,
            border_image::mask_border_values(style),
            border_widths,
            border::ALL_PIECE_EDGES,
            border_box_rect,
        );
    }

    // https://svgwg.org/svg2-draft/painting.html#RenderingMarkers
    pub(crate) fn paint_svg_markers(&mut self, placements: &[SvgMarkerPlacement], context_paint: SvgContextPaint) {
        // Markers inside marker content repaint once per enclosing placement, which multiplies at every level.
        const MAX_NESTED_MARKER_PAINTS_PER_PLACEMENT: usize = 128;
        let device_scale = self.inputs.device_pixels_per_css_pixel as f32;
        for placement in placements {
            // https://drafts.csswg.org/css-transforms-1/#transform-function-lists
            // NB: With markerUnits="strokeWidth", a zero stroke-width makes the placement transform non-invertible.
            if crate::painting::paintable_geometry::svg_marker_viewport(self.source, placement.marker).is_empty()
                || placement.viewport_to_host.determinant() == 0.0
            {
                continue;
            }
            let enclosing_budget = self.nested_svg_marker_paint_budget;
            match &mut self.nested_svg_marker_paint_budget {
                Some(0) => return,
                Some(remaining) => *remaining -= 1,
                None => self.nested_svg_marker_paint_budget = Some(MAX_NESTED_MARKER_PAINTS_PER_PLACEMENT),
            }
            let enclosing_context_paint = self.svg_context_paint.replace(context_paint);
            self.paint_svg_marker(placement, device_scale);
            self.svg_context_paint = enclosing_context_paint;
            if enclosing_budget.is_none() {
                self.nested_svg_marker_paint_budget = None;
            }
        }
    }

    fn paint_svg_marker(&mut self, placement: &SvgMarkerPlacement, device_scale: f32) {
        let marker = placement.marker;
        let mut viewport_to_recorded_space = scale_affine_for_device_pixels(placement.viewport_to_host, device_scale);
        if let Some(enclosing) = self.recorder.ambient_inline_transform() {
            viewport_to_recorded_space = multiply_affine(enclosing, viewport_to_recorded_space);
        }

        let clip_depth = self.recorder.ambient_inline_clip_depth();
        // NB: The clip keeps the marker viewport's fractional size, so a tiny viewport scaled up by the stroke width
        //     still clips where it should.
        let viewport_clip =
            crate::painting::visual_context::node_values::svg_marker_clip_rect(self.source, marker, device_scale).map(
                |rect| {
                    // The viewport turns with the marker, and its edges need antialiasing like any other clip path.
                    self.recorder
                        .push_ambient_inline_clips(&[PendingInlineClip::intersecting_path(
                            &transformed_rect_path(viewport_to_recorded_space, rect),
                            libgfx_rust::WindingRule::Nonzero,
                        )]);
                    let viewport_in_recorded_space = viewport_to_recorded_space.map_rect(rect);
                    self.recorder
                        .enclosing_group_transform()
                        .map_or(viewport_in_recorded_space, |to_outer_space| {
                            to_outer_space.map_rect(viewport_in_recorded_space)
                        })
                },
            );
        let consumer_clip = viewport_clip
            .or_else(|| self.svg_resource_walk.map(|walk| walk.consumer_clip_rect))
            .unwrap_or_else(crate::painting::display_list::placement::extent_limit_rect);

        // The placement supplies the root transform. Paint the marker as ordinary SVG content.
        self.walk_svg_resource(marker, viewport_to_recorded_space, false, false, consumer_clip);
        self.recorder.truncate_ambient_inline_clips(clip_depth);
    }

    pub(crate) fn walk_svg_resource(
        &mut self,
        root: NodeSlotId,
        root_transform: AffineTransform,
        include_root_element_transform: bool,
        draws_clip_path_geometry: bool,
        consumer_clip_rect: FloatRect,
    ) {
        let walk = SvgResourceWalk {
            enclosing_context: self.recorder.accumulated_visual_context(),
            draws_clip_path_geometry,
            consumer_clip_rect,
        };
        let enclosing_walk = self.svg_resource_walk.replace(walk);
        let enclosing_transform = self.recorder.set_ambient_inline_transform(Some(root_transform));
        let enclosing_context_paint = self.svg_context_paint;
        // CSS backgrounds and borders do not apply to a <marker>, which renders only its content.
        if self.source.node_kind_if_live(root) != Some(NodeKind::SVGMarkerBox) {
            self.svg_context_paint = None;
            self.record_box_phase_inside_resource(root, PaintPhase::Background);
            self.record_box_phase_inside_resource(root, PaintPhase::Border);
        }
        self.paint_svg_box_inside_resource(root, root_transform, include_root_element_transform);
        self.svg_context_paint = enclosing_context_paint;
        self.recorder.set_ambient_inline_transform(enclosing_transform);
        self.svg_resource_walk = enclosing_walk;
        self.recorder.set_accumulated_visual_context(walk.enclosing_context);
    }

    /// Records the document of an SVG image, whose viewport is `viewport`, as the content of an SVG resource is
    /// recorded: under no visual context, with the transforms, clips and effects of its boxes in the records.
    pub(crate) fn record_svg_image_document(&mut self, viewport: NodeSlotId) {
        let consumer_clip_rect = self.inputs.bitmap_rect.to_float();
        let walk = SvgResourceWalk {
            enclosing_context: self.recorder.accumulated_visual_context(),
            draws_clip_path_geometry: false,
            consumer_clip_rect,
        };
        // The viewport paints the background its root propagates to it.
        let enclosing_walk = self.svg_resource_walk.replace(walk);
        let enclosing_transform = self
            .recorder
            .set_ambient_inline_transform(Some(AffineTransform::identity()));
        self.record_box_phase_inside_resource(viewport, PaintPhase::Background);
        self.recorder.set_ambient_inline_transform(enclosing_transform);
        self.svg_resource_walk = enclosing_walk;
        self.recorder.set_accumulated_visual_context(walk.enclosing_context);
        let transform = super::vector_images::viewport_to_raster_transform(
            self.inputs.css_viewport_rect.size(),
            self.inputs.device_pixels_per_css_pixel as f32,
        );
        let mut child = crate::painting::paint_order::first_paint_child(self.source, viewport);
        while let Some(current) = child {
            child = crate::painting::paint_order::next_paint_sibling(self.source, current);
            if self.source.node_kind_if_live(current) == Some(NodeKind::SVGMaskBox) {
                continue;
            }
            self.walk_svg_resource(current, transform, true, false, consumer_clip_rect);
        }
    }

    pub(crate) fn record_svg_mask_image(&mut self, viewport: NodeSlotId) {
        use crate::painting::host::FfiSvgMaskImageMode;
        let Some(mask) = self.first_child_paintable_of_kind(viewport, NodeKind::SVGMaskBox) else {
            return;
        };
        let mode = match self.inputs.svg_mask_image_mode {
            FfiSvgMaskImageMode::Alpha => Some(MaskKind::Alpha),
            FfiSvgMaskImageMode::Luminance => Some(MaskKind::Luminance),
            _ => None,
        };
        let origin = self.inputs.svg_mask_image_geometry.recording_origin;
        let scale = self.inputs.device_pixels_per_css_pixel as f32;
        let previous = self.recorder.set_ambient_inline_transform(Some(AffineTransform {
            values: [
                1.0,
                0.0,
                0.0,
                1.0,
                -origin.x.to_float() * scale,
                -origin.y.to_float() * scale,
            ],
        }));
        self.record_first_local_svg_mask(viewport, mask, mode, self.inputs.bitmap_rect);
        self.recorder.set_ambient_inline_transform(previous);
    }

    fn paint_svg_box_inside_resource(
        &mut self,
        svg_box: NodeSlotId,
        parent_to_enclosing_space: AffineTransform,
        include_element_transform: bool,
    ) {
        // Every command carries its ambient clips inline, and the display list caps their count. Deeply nested
        // clipped content starts a group every so often, which records the clips gathered so far once on itself.
        const MAX_AMBIENT_CLIPS_BEFORE_ISOLATING: usize = 64;
        let isolated_group = (self.recorder.ambient_inline_clip_depth() >= MAX_AMBIENT_CLIPS_BEFORE_ISOLATING)
            .then(|| self.recorder.begin_isolated_group());
        self.trace_scope(Operation::Named(Some(svg_box), "svg"), Action::Record, |this| {
            this.paint_svg_box_inside_resource_impl(svg_box, parent_to_enclosing_space, include_element_transform);
        });
        if let Some(group) = isolated_group {
            let walk = self
                .svg_resource_walk
                .expect("resource content paints inside a resource walk");
            self.recorder.finish_isolated_group(
                group,
                walk.consumer_clip_rect,
                CompositingAndBlendingOperator::Normal,
                MaskKind::Alpha,
            );
        }
    }

    fn paint_svg_box_inside_resource_impl(
        &mut self,
        svg_box: NodeSlotId,
        parent_to_enclosing_space: AffineTransform,
        include_element_transform: bool,
    ) {
        let walk = self
            .svg_resource_walk
            .as_mut()
            .expect("resource content paints inside a resource walk");
        let (facts, svg_filter_bounds) = BoxFacts::gather_for_resource_content(
            self.source,
            svg_box,
            self.inputs.device_pixels_per_css_pixel,
            self.recorder.force_dark_settings().is_some(),
        );
        if facts.is_hidden_by_empty_svg_mask_or_clip() {
            return;
        }
        let is_resource_root = self
            .source
            .node_kind_if_live(svg_box)
            .is_some_and(crate::layout::node_facts::kind_is_svg_resource_box);
        if is_resource_root && let Some(clip) = facts.overflow_clip {
            // NB: The walk bounds effect groups in the recording's space, outside any enclosing filter groups.
            //     The transformed clip below still clips descendants to the exact shape of the viewport.
            let transform = self
                .recorder
                .accumulated_inline_transform()
                .expect("the resource walk installed its root transform");
            walk.consumer_clip_rect = transform.map_rect(clip.rect);
        }
        let walk = *walk;
        self.recorder.set_accumulated_visual_context(walk.enclosing_context);

        let mut to_enclosing_space = parent_to_enclosing_space;
        if include_element_transform && let Some(transform) = facts.transform {
            to_enclosing_space = multiply_affine(
                to_enclosing_space,
                affine_of_matrix(transform.matrix_including_origin()),
            );
        }

        let clip_path_depth = self.recorder.ambient_inline_clip_depth();
        // A marker's own clip-path applies to each rendered instance; other resources apply theirs where they are used.
        if let Some((path, _, winding_rule)) = &facts.clip_path
            && !self.source.node_kind_if_live(svg_box).is_some_and(|kind| {
                kind != NodeKind::SVGMarkerBox && crate::layout::node_facts::kind_is_svg_resource_box(kind)
            })
        {
            self.recorder
                .push_ambient_inline_clips(&[PendingInlineClip::intersecting_path(
                    &path.copy_transformed(to_enclosing_space.values),
                    *winding_rule,
                )]);
        }
        let effects_group = facts.effects_data().map(|effects| {
            // A filter's lengths are in the box's own coordinate system, so its group runs under the box's transform.
            if effects.filter.is_some() && !to_enclosing_space.is_identity() {
                let group = self.recorder.begin_isolated_group_under_transform(to_enclosing_space);
                to_enclosing_space = AffineTransform::identity();
                return (group, effects);
            }
            (self.recorder.begin_isolated_group(), effects)
        });
        let consumer_clip_rect = self
            .recorder
            .enclosing_group_transform()
            .and_then(AffineTransform::inverse)
            .map_or(walk.consumer_clip_rect, |to_group_space| {
                to_group_space.map_rect(walk.consumer_clip_rect)
            });

        // NB: The clipping path that clips a <clipPath> applies to the element the <clipPath> clips, in its user space,
        //     not in the space objectBoundingBox content units give the <clipPath>'s content.
        let mut masks_to_enclosing_space = to_enclosing_space;
        if self.source.node_kind_if_live(svg_box) == Some(NodeKind::SVGClipBox)
            && crate::painting::paintable_geometry::committed_svg_resource_content_units_are_object_bounding_box(
                self.source,
                svg_box,
            )
        {
            let content_units_transform =
                crate::painting::svg_masking::object_bounding_box_content_units_transform(self.source, svg_box);
            let device_scale = self.inputs.device_pixels_per_css_pixel as f32;
            if let Some(inverse) = scale_affine_for_device_pixels(content_units_transform, device_scale).inverse() {
                masks_to_enclosing_space = multiply_affine(masks_to_enclosing_space, inverse);
            }
        }
        let mut mask_groups: Vec<(OpenRecorderGroup, MaskData, usize)> = Vec::new();
        let has_layered_svg_masks = crate::painting::svg_masking::layered_mask_resources(self.source, svg_box)
            .next()
            .is_some();
        for mask in &facts.mask_layers {
            if mask.origin == MaskLayerOrigin::CssMaskLayers
                && (walk.draws_clip_path_geometry || !has_layered_svg_masks)
            {
                continue;
            }
            let clip_depth = self.recorder.ambient_inline_clip_depth();
            if mask.origin != MaskLayerOrigin::SvgClip {
                self.recorder
                    .push_ambient_inline_clips(&[transformed_int_rect_clip(masks_to_enclosing_space, mask.rect)]);
            }
            mask_groups.push((self.recorder.begin_isolated_group(), *mask, clip_depth));
        }

        let enclosing_transform = self.recorder.set_ambient_inline_transform(Some(to_enclosing_space));
        self.paint_svg_box_own_content_inside_resource(svg_box, svg_filter_bounds);

        let clip_depth = self.recorder.ambient_inline_clip_depth();
        // A marker's viewport clip follows its rotation, so paint_svg_marker() applies it as a path instead.
        if facts.may_have_clip
            && let Some(clip) = facts.overflow_clip
            && self.source.node_kind_if_live(svg_box) != Some(NodeKind::SVGMarkerBox)
        {
            self.recorder
                .push_ambient_inline_clips(&[transformed_rect_clip(to_enclosing_space, clip.rect, &clip)]);
        }
        let mut descendants_to_enclosing_space = to_enclosing_space;
        if let Some(svg_viewport_transform) = svg_viewport_transform_of(self.source, svg_box) {
            let viewport_transform_data = compute_svg_viewport_transform_data(
                self.source,
                svg_box,
                svg_viewport_transform,
                self.inputs.device_pixels_per_css_pixel,
            );
            descendants_to_enclosing_space = multiply_affine(
                descendants_to_enclosing_space,
                affine_of_matrix(viewport_transform_data.matrix),
            );
        } else if let Some(content_transform) =
            foreign_object_content_transform_data(self.source, svg_box, self.inputs.device_pixels_per_css_pixel)
        {
            descendants_to_enclosing_space = multiply_affine(
                descendants_to_enclosing_space,
                affine_of_matrix(content_transform.matrix),
            );
        }
        self.recorder
            .set_ambient_inline_transform(Some(descendants_to_enclosing_space));
        let mut child = crate::painting::paint_order::first_paint_child(self.source, svg_box);
        let mut next_text_part = if matches!(
            self.source.node_kind_if_live(svg_box),
            Some(NodeKind::SVGTextBox | NodeKind::SVGTextPathBox)
        ) {
            crate::painting::record::paint::svg::text_parts_before_children(self, svg_box)
        } else {
            None
        };
        while let Some(current) = child {
            child = crate::painting::paint_order::next_paint_sibling(self.source, current);
            self.paint_svg_box_inside_resource(current, descendants_to_enclosing_space, true);
            if let Some(next_text_part) = &mut next_text_part {
                self.recorder.set_ambient_inline_transform(Some(to_enclosing_space));
                crate::painting::record::paint::svg::paint_text_after_child(self, svg_box, current, next_text_part);
                self.recorder
                    .set_ambient_inline_transform(Some(descendants_to_enclosing_space));
            }
        }
        if let Some(next_text_part) = next_text_part {
            self.recorder.set_ambient_inline_transform(Some(to_enclosing_space));
            crate::painting::record::paint::svg::paint_text_after_children(self, svg_box, next_text_part);
        }
        self.recorder.truncate_ambient_inline_clips(clip_depth);
        self.recorder.set_ambient_inline_transform(enclosing_transform);

        for (mut group, mask, clip_depth) in mask_groups.into_iter().rev() {
            self.recorder.begin_group_mask(&mut group);
            if mask.origin == MaskLayerOrigin::CssMaskLayers {
                let transform = self.recorder.set_ambient_inline_transform(Some(to_enclosing_space));
                self.paint_css_mask_layers(svg_box, mask.rect);
                self.recorder.set_ambient_inline_transform(transform);
            } else {
                self.record_referenced_svg_mask_or_clip_content(
                    svg_box,
                    mask.origin,
                    masks_to_enclosing_space,
                    walk.consumer_clip_rect,
                );
                if mask.origin == MaskLayerOrigin::SvgClip && self.recorder.group_mask_is_empty(&group) {
                    // A zero-length mask span would make replay draw the group unmasked.
                    self.recorder.fill_rect_transparent(mask.rect);
                }
            }
            self.recorder.finish_group_with_effects(
                group,
                IsolatedGroupEffects {
                    clip_rect: consumer_clip_rect,
                    clip_geometry_bounds: (mask.origin == MaskLayerOrigin::SvgClip)
                        .then(|| masks_to_enclosing_space.map_rect(mask.rect.to_float())),
                    opacity: 1.0,
                    filter: None,
                    compositing_and_blending_operator: CompositingAndBlendingOperator::Normal,
                    mask_kind: mask.kind,
                },
            );
            self.recorder.truncate_ambient_inline_clips(clip_depth);
        }
        if let Some((group, effects)) = effects_group {
            self.recorder.finish_group_with_effects(
                group,
                IsolatedGroupEffects {
                    clip_rect: consumer_clip_rect,
                    clip_geometry_bounds: None,
                    opacity: effects.opacity,
                    filter: effects.filter,
                    compositing_and_blending_operator: effects.blend_mode,
                    mask_kind: MaskKind::Alpha,
                },
            );
        }
        self.recorder.truncate_ambient_inline_clips(clip_path_depth);
    }

    fn paint_svg_box_own_content_inside_resource(
        &mut self,
        svg_box: NodeSlotId,
        svg_filter_bounds: Option<crate::layout::used_values::FfiCssPixelRect>,
    ) {
        // For elements with SVG filters, emit a transparent FillRect to trigger filter application.
        // This ensures content-generating filters (feFlood, feImage) work even with empty source.
        if let Some(svg_filter_bounds) = svg_filter_bounds {
            let device_rect = self
                .converter
                .enclosing_device_rect(crate::css::css_pixels::CssPixelRect::from(svg_filter_bounds));
            self.recorder.fill_rect_transparent(device_rect);
        }
        self.trace_paint(Operation::Producer(svg_box, ProducerKind::DrawForeground), |this| {
            crate::painting::record::paint::paint(this, svg_box, PaintPhase::Foreground);
        });
    }
}
