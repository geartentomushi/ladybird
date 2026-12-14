/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/AnyOf.h>
#include <AK/Array.h>
#include <LibWeb/CSS/ComputedValues.h>
#include <LibWeb/CSS/InstalledStyle.h>
#include <LibWeb/CSS/StyleComputer.h>
#include <LibWeb/CSS/Units.h>
#include <LibWeb/DOM/CommitMessages.h>
#include <LibWeb/DOM/Document.h>
#include <LibWeb/DOM/Element.h>
#include <LibWeb/DOM/Node.h>
#include <LibWeb/HTML/DecodedImageData.h>
#include <LibWeb/Layout/LayoutRustBridge.h>
#include <LibWeb/Layout/Node.h>
#include <LibWeb/Layout/NodeArena.h>
#include <LibWeb/Painting/ScrollSnap.h>
#include <LibWeb/SVG/AttributeNames.h>
#include <LibWeb/SVG/FragmentIdentifier.h>
#include <LibWeb/SVG/SVGClipPathElement.h>
#include <LibWeb/SVG/SVGDecodedImageData.h>
#include <LibWeb/SVG/SVGSVGElement.h>

namespace Web::Layout {

static_assert(to_underlying(CSS::StyleGroupIndex::GridValues) == RustFFI::STYLE_GROUP_INDEX_GRID);
static_assert(to_underlying(CSS::StyleGroupIndex::ContentValues) == RustFFI::STYLE_GROUP_INDEX_CONTENT);
static_assert(to_underlying(CSS::StyleGroupIndex::AnchorValues) == RustFFI::STYLE_GROUP_INDEX_ANCHOR);
static_assert(to_underlying(CSS::StyleGroupIndex::InheritedListTableValues) == RustFFI::STYLE_GROUP_INDEX_INHERITED_LIST_TABLE);
static_assert(to_underlying(CSS::StyleGroupIndex::InheritedTextValues) == RustFFI::STYLE_GROUP_INDEX_INHERITED_TEXT);
static_assert(to_underlying(CSS::StyleGroupIndex::FontValues) == RustFFI::STYLE_GROUP_INDEX_FONT);
static_assert(to_underlying(CSS::StyleGroupIndex::SVGResetValues) == RustFFI::STYLE_GROUP_INDEX_SVG_RESET);
static_assert(to_underlying(CSS::StyleGroupIndex::BorderValues) == RustFFI::STYLE_GROUP_INDEX_BORDER);
static_assert(to_underlying(CSS::StyleGroupIndex::AlignmentValues) == RustFFI::STYLE_GROUP_INDEX_ALIGNMENT);
static_assert(to_underlying(CSS::StyleGroupIndex::SizingValues) == RustFFI::STYLE_GROUP_INDEX_SIZING);
static_assert(to_underlying(CSS::StyleGroupIndex::SurroundValues) == RustFFI::STYLE_GROUP_INDEX_SURROUND);
static_assert(to_underlying(CSS::StyleGroupIndex::BoxValues) == RustFFI::STYLE_GROUP_INDEX_BOX);

// The element a reference that a graphics element's style carries names, as the style mirror's id index can answer for
// it: the URL's decoded fragment, interned as the atom the element's id is indexed under.
// `SVGGraphicsElement::resolve_url_to_element(CSS::URL const&)` takes the text after the first `#` of the URL as
// written, with no base-URL resolution, so `url(other.svg#shape)` names `#shape` in this document. Reproduced here as
// written.
// FIXME: Complete and use the entire URL, not just the fragment.
static Optional<Utf16FlyString> svg_style_reference_fragment(Optional<CSS::URL> const& url)
{
    if (!url.has_value())
        return {};
    auto fragment_offset = Utf16View { url->url() }.find_code_unit_offset('#');
    if (!fragment_offset.has_value())
        return {};
    auto fragment = SVG::decode_fragment_identifier(url->url().substring_view(fragment_offset.value() + 1));
    if (fragment.is_empty())
        return {};
    return Utf16FlyString::from_utf16(fragment.utf16_view());
}

static CSS::StyleAtomID svg_style_reference_fragment_atom(DOM::Element& element, Optional<CSS::URL> const& url)
{
    auto fragment = svg_style_reference_fragment(url);
    if (!fragment.has_value())
        return {};
    return element.document().style_computer().style_engine().intern_atom(*fragment);
}

// The resources an SVG graphics element's style names. Read from the record's group payloads rather than
// through a materialized view: this runs for every SVG graphics element whose style record is replaced, and pinning a
// record to look at these properties is most of the cost of looking at them.
static Array<Optional<CSS::URL>, 7> svg_style_reference_urls(DOM::Element const& element, CSS::ComputedValuesFFI::StyleRecordGroups const* record_groups)
{
    if (!record_groups)
        return {};
    auto const& mask = CSS::style_record_group<CSS::ComputedValues::MaskValues>(record_groups);
    auto const& svg = CSS::style_record_group<CSS::ComputedValues::InheritedSVGValues>(record_groups);

    // https://svgwg.org/svg2-draft/painting.html#VertexMarkerProperties
    // AD-HOC: The spec says that markers apply to all shapes, but other browsers only support them on <line>,
    //          <polyline>, <polygon> and <path> - match that.
    bool const is_markable = element.is_svg_line_element() || element.is_svg_polyline_element() || element.is_svg_polygon_element() || element.is_svg_path_element();

    return {
        mask.mask_url_value(),
        mask.clip_path_value(),
        svg.fill_url_value(),
        svg.stroke_url_value(),
        is_markable ? svg.marker_start_url_value() : Optional<CSS::URL> {},
        is_markable ? svg.marker_mid_url_value() : Optional<CSS::URL> {},
        is_markable ? svg.marker_end_url_value() : Optional<CSS::URL> {},
    };
}

static Optional<CSS::URL> clip_path_url(CSS::ComputedValuesFFI::StyleRecordGroups const* record_groups)
{
    if (!record_groups)
        return {};
    return CSS::style_record_group<CSS::ComputedValues::MaskValues>(record_groups).clip_path_value();
}

static Optional<CSS::URL> css_box_clip_path_url(DOM::Element const& element, Optional<CSS::PseudoElement> pseudo_element = {})
{
    auto url = clip_path_url(element.style_record_groups(pseudo_element));
    if (!url.has_value() || url->url().starts_with('#'))
        return url;
    auto resolved_url = element.document().encoding_parse_url(url->url());
    if (!resolved_url.has_value() || !resolved_url->equals(element.document().url(), URL::ExcludeFragment::Yes))
        return {};
    return url;
}

static Vector<Optional<Utf16FlyString>> local_mask_layer_fragments(DOM::Element const& element, CSS::ComputedValuesFFI::StyleRecordGroups const* groups)
{
    if (!groups)
        return {};
    auto const& mask = CSS::style_record_group<CSS::ComputedValues::MaskValues>(groups);
    auto urls = mask.layered_mask_urls();
    if (urls.is_empty() && !is<SVG::SVGElement>(element)) {
        if (auto url = mask.mask_url_value(); url.has_value())
            urls.append(move(url));
    }
    Vector<Optional<Utf16FlyString>> fragments;
    for (auto const& url : urls) {
        if (url.has_value() && !url->url().starts_with('#')) {
            auto resolved_url = element.document().encoding_parse_url(url->url());
            if (!resolved_url.has_value() || !resolved_url->equals(element.document().url(), URL::ExcludeFragment::Yes)) {
                fragments.append(Optional<Utf16FlyString> {});
                continue;
            }
        }
        fragments.append(svg_style_reference_fragment(url));
    }
    if (!any_of(fragments, [](auto const& fragment) { return fragment.has_value(); }))
        return {};
    return fragments;
}

static RustFFI::FfiSvgStyleReferences svg_style_reference_atoms(DOM::Element& element)
{
    if (!is<SVG::SVGElement>(element)) {
        RustFFI::FfiSvgStyleReferences references {};
        references.clip_path = svg_style_reference_fragment_atom(element, css_box_clip_path_url(element)).value();
        return references;
    }
    // NB: A <clipPath> is clipped by the clipping path its own clip-path references.
    //     https://drafts.fxtf.org/css-masking/#ClipPathElement
    if (is<SVG::SVGClipPathElement>(element)) {
        RustFFI::FfiSvgStyleReferences references {};
        references.clip_path = svg_style_reference_fragment_atom(element, clip_path_url(element.style_record_groups())).value();
        return references;
    }
    if (!is<SVG::SVGGraphicsElement>(element))
        return {};
    auto urls = svg_style_reference_urls(element, element.style_record_groups());
    auto atom = [&](Utf16FlyString const& id) -> u32 {
        return id.is_empty() ? 0 : element.document().style_computer().style_engine().intern_atom(id).value();
    };
    Array<Utf16FlyString, 3> marker_ids {
        svg_style_reference_fragment(urls[4]).value_or({}),
        svg_style_reference_fragment(urls[5]).value_or({}),
        svg_style_reference_fragment(urls[6]).value_or({}),
    };
    if (element.is_connected())
        static_cast<SVG::SVGElement&>(element).set_referenced_marker_ids(marker_ids);
    if (auto const& mask = urls[0]; mask.has_value() && !mask->url().starts_with('#')) {
        auto resolved = element.document().encoding_parse_url(mask->url());
        if (!resolved.has_value() || !resolved->equals(element.document().url(), URL::ExcludeFragment::Yes))
            urls[0].clear();
    }
    return {
        .mask = svg_style_reference_fragment_atom(element, urls[0]).value(),
        .clip_path = svg_style_reference_fragment_atom(element, urls[1]).value(),
        .fill = svg_style_reference_fragment_atom(element, urls[2]).value(),
        .stroke = svg_style_reference_fragment_atom(element, urls[3]).value(),
        .marker_start = atom(marker_ids[0]),
        .marker_mid = atom(marker_ids[1]),
        .marker_end = atom(marker_ids[2]),
    };
}

bool element_publishes_svg_style_references(DOM::Element const& element)
{
    return is<SVG::SVGGraphicsElement>(element) || is<SVG::SVGClipPathElement>(element) || !is<SVG::SVGElement>(element);
}

bool clip_path_is_url(CSS::InstalledStyle const& style)
{
    return clip_path_url(style.groups()).has_value();
}

bool has_local_mask_layers(DOM::Element const& element, CSS::InstalledStyle const& style)
{
    return !local_mask_layer_fragments(element, style.groups()).is_empty();
}

bool references_local_mask_layer(DOM::Element const& element, Utf16FlyString const& id)
{
    return any_of(local_mask_layer_fragments(element, element.style_record_groups()), [&](auto const& fragment) { return fragment == id; });
}

static Optional<Utf16FlyString> css_box_clip_path_fragment(DOM::Element const& element, Optional<CSS::PseudoElement> pseudo_element = {})
{
    return svg_style_reference_fragment(css_box_clip_path_url(element, pseudo_element));
}

bool css_box_references_clip_path(DOM::Element const& element, Utf16FlyString const& id)
{
    return css_box_clip_path_fragment(element) == id
        || css_box_clip_path_fragment(element, CSS::PseudoElement::Before) == id
        || css_box_clip_path_fragment(element, CSS::PseudoElement::After) == id;
}

static bool svg_style_references_differ(DOM::Element const& element, CSS::InstalledStyle const& old_style, CSS::InstalledStyle const& new_style)
{
    auto const* old_groups = old_style.groups();
    auto const* new_groups = new_style.groups();
    if (old_groups && new_groups
        && CSS::style_record_group_payload<CSS::ComputedValues::MaskValues::style_group_index>(old_groups) == CSS::style_record_group_payload<CSS::ComputedValues::MaskValues::style_group_index>(new_groups)
        && CSS::style_record_group_payload<CSS::ComputedValues::InheritedSVGValues::style_group_index>(old_groups) == CSS::style_record_group_payload<CSS::ComputedValues::InheritedSVGValues::style_group_index>(new_groups))
        return false;

    if (local_mask_layer_fragments(element, old_groups) != local_mask_layer_fragments(element, new_groups))
        return true;

    if (!is<SVG::SVGElement>(element)) {
        auto old_url = clip_path_url(old_groups);
        auto new_url = clip_path_url(new_groups);
        return old_url.has_value() != new_url.has_value() || (old_url.has_value() && old_url->url() != new_url->url());
    }

    auto old_urls = svg_style_reference_urls(element, old_groups);
    auto new_urls = svg_style_reference_urls(element, new_groups);
    for (size_t i = 0; i < old_urls.size(); ++i) {
        if (old_urls[i].has_value() != new_urls[i].has_value())
            return true;
        if (old_urls[i].has_value() && old_urls[i]->url() != new_urls[i]->url())
            return true;
    }
    return false;
}

// What an <svg>'s natural size is negotiated from: its width and height where they are a <length>, which layout
// resolves against the box's style, and the aspect ratio its active SVG view or viewBox gives it. Everything else an SVG
// element's attributes parse to, rust_svg_publish_attribute_facts() writes.
static RustFFI::FfiSvgAttributeFacts build_svg_attribute_facts(DOM::Element& element)
{
    RustFFI::FfiSvgAttributeFacts facts {};
    auto const* svg_element = as_if<SVG::SVGSVGElement>(element);
    if (!svg_element)
        return facts;
    auto to_ffi_length = [](Optional<CSS::Length> const& length) -> RustFFI::FfiSvgLengthValue {
        if (!length.has_value())
            return { .value = 0, .kind = RustFFI::SVG_LENGTH_KIND_NONE, .unit = 0 };
        return { .value = length->raw_value(), .kind = RustFFI::SVG_LENGTH_KIND_LENGTH, .unit = static_cast<u8>(to_underlying(length->unit())) };
    };
    facts.natural_width = to_ffi_length(svg_element->width_attribute_length());
    facts.natural_height = to_ffi_length(svg_element->height_attribute_length());
    if (auto view_box_aspect_ratio = SVG::SVGSVGElement::view_box_natural_aspect_ratio(*svg_element); view_box_aspect_ratio.has_value()) {
        facts.has_view_box_aspect_ratio = true;
        facts.view_box_aspect_ratio_numerator = view_box_aspect_ratio->numerator();
        facts.view_box_aspect_ratio_denominator = view_box_aspect_ratio->denominator();
    }
    if (auto active_view_box = svg_element->active_view_box(); active_view_box.has_value()) {
        facts.has_active_view_box = true;
        facts.active_view_box = *active_view_box;
    }
    return facts;
}

void publish_element_scroll_offset(DOM::Element const& element)
{
    if (element.style_node_id().value() == 0)
        return;
    auto& document = const_cast<DOM::Document&>(element.document());
    auto offset = element.scroll_offset({});
    // Nothing has scrolled anything before a layout tree exists, so there is no offset to forget.
    if (!document.layout_node_arena_if_created() && offset.is_zero())
        return;
    RustFFI::render_state_set_element_scroll_offset(document.layout_node_arena().host(), element.style_node_id().value(), offset);
}

// The publication is keyed by the element's style node rather than by a row, because an element that draws nothing
// itself has no row at all, while a mask, a clip or a pattern has one row per referencing element.
void publish_svg_attribute_facts(DOM::Element& element)
{
    VERIFY(element.style_node_id() != 0);
    auto facts = build_svg_attribute_facts(element);
    facts.style_references = svg_style_reference_atoms(element);
    RustFFI::FfiSvgMarkerAttributes marker {};
    if (element.is_svg_marker_element()) {
        auto marker_length = [&](Utf16FlyString const& name, float initial) {
            auto value = element.get_attribute_value(name);
            return RustFFI::rust_svg_marker_length(value.raw_identity(), initial);
        };
        marker.width = marker_length(SVG::AttributeNames::markerWidth, 3);
        marker.height = marker_length(SVG::AttributeNames::markerHeight, 3);
        marker.ref_x = marker_length(SVG::AttributeNames::refX, 0);
        marker.ref_y = marker_length(SVG::AttributeNames::refY, 0);
        marker.units = element.get_attribute_value(SVG::AttributeNames::markerUnits) == "userSpaceOnUse"sv
            ? RustFFI::FfiSvgMarkerUnits::UserSpaceOnUse
            : RustFFI::FfiSvgMarkerUnits::StrokeWidth;
        auto orient = element.get_attribute_value(SVG::AttributeNames::orient);
        if (orient == "auto"sv)
            marker.orientation.tag = RustFFI::FfiSvgMarkerOrientation::Tag::Auto;
        else if (orient == "auto-start-reverse"sv)
            marker.orientation.tag = RustFFI::FfiSvgMarkerOrientation::Tag::AutoStartReverse;
        else
            marker.orientation.angle.radians = RustFFI::rust_svg_marker_angle_radians(orient.raw_identity());
    }

    facts.marker = marker;
    RustFFI::rust_svg_publish_attribute_facts(element.document().layout_node_arena().host(), &element, &facts);
}

bool publish_svg_style_references(DOM::Element& element, CSS::InstalledStyle const& old_style)
{
    VERIFY(element.style_node_id() != 0);
    if (!is<SVG::SVGElement>(element)) {
        if (auto fragment = css_box_clip_path_fragment(element); fragment.has_value())
            element.document().register_svg_resource_referrer(*fragment, element);
    }
    RustFFI::render_state_set_svg_style_references(element.document().layout_node_arena().host(), element.style_node_id().value(), svg_style_reference_atoms(element));
    auto fragments = local_mask_layer_fragments(element, element.style_record_groups());
    Vector<u32> atoms;
    atoms.ensure_capacity(fragments.size());
    for (auto const& fragment : fragments) {
        if (fragment.has_value()) {
            element.document().register_svg_resource_referrer(*fragment, element);
            atoms.unchecked_append(element.document().style_computer().style_engine().intern_atom(*fragment).value());
        } else {
            atoms.unchecked_append(0);
        }
    }
    RustFFI::render_state_set_local_mask_layers(element.document().layout_node_arena().host(), element.style_node_id().value(), atoms.span());
    return old_style && svg_style_references_differ(element, old_style, element.installed_style());
}

void publish_pseudo_element_clip_path_references(DOM::Element& element)
{
    VERIFY(element.style_node_id() != 0);
    Array<CSS::StyleAtomID, 2> references {};
    Array pseudo_elements { CSS::PseudoElement::Before, CSS::PseudoElement::After };
    for (size_t i = 0; i < pseudo_elements.size(); ++i) {
        auto fragment = css_box_clip_path_fragment(element, pseudo_elements[i]);
        if (!fragment.has_value())
            continue;
        element.document().register_svg_resource_referrer(*fragment, element);
        references[i] = element.document().style_computer().style_engine().intern_atom(*fragment);
    }
    RustFFI::render_state_set_pseudo_element_clip_path_references(
        element.document().layout_node_arena().host(),
        element.style_node_id().value(),
        references[0].value(),
        references[1].value());
}

void register_layout_host(NodeArena& arena, DOM::Document& document)
{
    RustFFI::FfiLayoutHostCallbacks callbacks {
        .context = &document,
        .deliver_commit_messages = [](void* context, BegunRead const* read, RustFFI::FfiCommitMessage const* messages, size_t count) {
            auto& commit_messages = static_cast<DOM::Document*>(context)->commit_messages();
            for (size_t index = 0; index < count; ++index)
                commit_messages.append(*read, messages[index]);
            // The pass that produced them reads back what they change before it ends.
            commit_messages.apply(*read); },
        .take_built_scroll_containers = [](void* context, BegunRead const* read, RustFFI::FfiBuiltScrollContainer const* built, size_t count) {
            auto& document = *static_cast<DOM::Document*>(context);
            for (auto const& scroll_container : ReadonlySpan<RustFFI::FfiBuiltScrollContainer> { built, count })
                Painting::take_built_scroll_container(*read, document, scroll_container.slot, scroll_container.is_scroll_snap_container); },
        .rasterize_svg_shapes = [](void* context, BegunRead const* read, RustFFI::FfiSvgShapeRequest const* requests, size_t count, RustFFI::FfiSvgShapeRasterBudget* budget) {
            auto& arena = static_cast<DOM::Document*>(context)->layout_node_arena();
            Optional<Gfx::DecodedImageFrame> frame;
            Optional<u64> last_content_identity;
            CSSPixelSize last_size;
            Optional<CSS::PreferredColorScheme> last_color_scheme;
            RustFFI::DocumentHost const* last_source = nullptr;
            for (auto const& request : ReadonlySpan<RustFFI::FfiSvgShapeRequest> { requests, count }) {
                auto const* node = arena.node_if_live(*read, request.node);
                if (!node || !node->is_node_with_style())
                    continue;
                auto const* svg = static_cast<HTML::DecodedImageData const*>(RustFFI::layout_shape_outside_image_data(arena.host(), request.node));
                if (!svg || !svg->is_vector() || svg->is_cors_cross_origin() || svg->vector_content_identity() != request.content_identity)
                    continue;
                CSSPixelSize size { CSSPixels::from_raw(request.width_raw), CSSPixels::from_raw(request.height_raw) };
                auto color_scheme = static_cast<CSS::PreferredColorScheme>(request.color_scheme);
                auto const* source = svg->svg_document().layout_node_arena().host();
                if (source != last_source) {
                    RustFFI::render_state_begin_svg_shape_batch(source);
                    last_source = source;
                }
                if (RustFFI::render_state_publish_svg_shape_index(arena.host(), source, request, nullptr, budget))
                    continue;
                bool same_raster = last_content_identity == request.content_identity && last_size == size && last_color_scheme == color_scheme;
                if (!same_raster) {
                    // The requests are sorted by image, size and scheme. Keep only the current
                    // raster, including across threshold and writing-mode changes in this group.
                    frame.clear();
                    last_content_identity = request.content_identity;
                    last_size = size;
                    last_color_scheme = color_scheme;
                    auto width = static_cast<size_t>(ceil(size.width().to_double()));
                    auto height = static_cast<size_t>(ceil(size.height().to_double()));
                    auto pixels = static_cast<u64>(width) * height;
                    if (budget->remaining_frames == 0 || pixels > budget->remaining_pixels
                        || !RustFFI::render_state_svg_shape_raster_fits(source, width, height))
                        continue;
                    --budget->remaining_frames;
                    budget->remaining_pixels -= pixels;
                    frame = svg->rasterize_shape_frame(size, color_scheme);
                }
                if (frame.has_value()) {
                    RustFFI::render_state_publish_svg_shape_index(arena.host(), source, request, &frame.value(), budget);
                }
            } },
    };
    RustFFI::document_host_set_layout_host_callbacks(arena.host(), callbacks);
    RustFFI::render_state_set_document_is_decoded_svg(arena.host(), document.is_decoded_svg());
}

}

extern "C" WEB_API void ladybird_layout_node_shell_destroy(void* shell)
{
    Web::Layout::Node::delete_arena_owned_shell(*static_cast<Web::Layout::Node*>(shell));
}
