/*
 * Copyright (c) 2023, MacDue <macdue@dueutil.tech>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibURL/URL.h>
#include <LibWeb/SVG/AttributeNames.h>
#include <LibWeb/SVG/SVGAnimateElement.h>
#include <LibWeb/SVG/SVGTextPathElement.h>

namespace Web::SVG {

SVGTextPathElement::SVGTextPathElement(DOM::RustMadePrefix prefix)
    : SVGTextContentElement(prefix)
{
}

void SVGTextPathElement::attribute_changed(Utf16FlyString const& name, Optional<Utf16String> const& old_value, Optional<Utf16String> const& value, Optional<Utf16FlyString> const& namespace_)
{
    Base::attribute_changed(name, old_value, value, namespace_);

    if (!namespace_.has_value() && name == AttributeNames::startOffset)
        m_start_offset = parse_number_percentage(value.value_or({}));

    if (!namespace_.has_value() && old_value != value && name.is_one_of(AttributeNames::path, AttributeNames::startOffset))
        refresh_animated_attributes();

    if (old_value != value
        && ((!namespace_.has_value() && name.is_one_of(AttributeNames::path, AttributeNames::startOffset, AttributeNames::href))
            || (namespace_ == Namespace::XLink && name == AttributeNames::href)))
        set_needs_layout_update(DOM::SetNeedsLayoutReason::StyleChange);
}

Utf16String SVGTextPathElement::effective_path_data() const
{
    if (m_animated_path.has_value())
        return *m_animated_path;
    return get_attribute_ns({}, AttributeNames::path).value_or({});
}

void SVGTextPathElement::refresh_animated_attributes()
{
    Optional<Path> path;
    Optional<NumberPercentage> start_offset;
    Optional<double> path_begin;
    Optional<double> offset_begin;
    for (auto* node = first_child(); node; node = node->next_sibling()) {
        auto const* animation = as_if<SVGAnimateElement>(node);
        if (!animation)
            continue;
        auto const* track = animation->text_path_attribute_animation();
        if (!track)
            continue;
        auto begin = animation->interval_begin_time();
        if (!begin.has_value())
            continue;
        auto& previous_begin = track->name == AttributeNames::path ? path_begin : offset_begin;
        if (previous_begin.has_value() && *previous_begin > *begin)
            continue;
        auto sample = animation->sample_text_path_attribute(*this);
        if (!sample.has_value())
            continue;
        previous_begin = begin;
        if (auto* sampled_path = sample->get_pointer<Path>())
            path = move(*sampled_path);
        else
            start_offset = sample->get<NumberPercentage>();
    }

    Optional<Utf16String> path_data;
    if (path.has_value())
        path_data = Utf16String::from_utf8(path->serialize());
    auto offset_changed = [&] {
        if (start_offset.has_value() != m_animated_start_offset.has_value())
            return true;
        return start_offset.has_value()
            && (start_offset->value() != m_animated_start_offset->value()
                || start_offset->is_percentage() != m_animated_start_offset->is_percentage());
    }();
    if (path_data == m_animated_path && !offset_changed)
        return;

    m_animated_path = move(path_data);
    m_animated_start_offset = start_offset;
    invalidate_skipped_svg_group_bounds();
    publish_svg_attribute_facts();
    set_needs_layout_update(DOM::SetNeedsLayoutReason::StyleChange);
}

Optional<Utf16String> SVGTextPathElement::href_attribute_value() const
{
    if (auto href = get_attribute_ns({}, AttributeNames::href); href.has_value())
        return href;
    return get_attribute_ns(Namespace::XLink, AttributeNames::href);
}

void SVGTextPathElement::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    SVGURIReferenceMixin::visit_edges(visitor);
}

// https://svgwg.org/svg2-draft/text.html#__svg__SVGTextPathElement__method
GC::Ref<SVGAnimatedEnumeration> SVGTextPathElement::method()
{
    static constexpr Array keywords {
        SVGAnimatedEnumeration::Keyword { "align"sv, TEXTPATH_METHODTYPE_ALIGN },
        SVGAnimatedEnumeration::Keyword { "stretch"sv, TEXTPATH_METHODTYPE_STRETCH },
    };
    return svg_animated_enumeration_for_attribute(AttributeNames::method, keywords, TEXTPATH_METHODTYPE_ALIGN);
}

// https://svgwg.org/svg2-draft/text.html#__svg__SVGTextPathElement__spacing
GC::Ref<SVGAnimatedEnumeration> SVGTextPathElement::spacing()
{
    static constexpr Array keywords {
        SVGAnimatedEnumeration::Keyword { "auto"sv, TEXTPATH_SPACINGTYPE_AUTO },
        SVGAnimatedEnumeration::Keyword { "exact"sv, TEXTPATH_SPACINGTYPE_EXACT },
    };
    return svg_animated_enumeration_for_attribute(AttributeNames::spacing, keywords, TEXTPATH_SPACINGTYPE_EXACT);
}

}
