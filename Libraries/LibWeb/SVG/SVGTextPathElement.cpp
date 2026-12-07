/*
 * Copyright (c) 2023, MacDue <macdue@dueutil.tech>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibURL/URL.h>
#include <LibWeb/SVG/AttributeNames.h>
#include <LibWeb/SVG/AttributeParsing.h>
#include <LibWeb/SVG/SVGAnimateElement.h>
#include <LibWeb/SVG/SVGLength.h>
#include <LibWeb/SVG/SVGTextPathElement.h>
#include <algorithm>

namespace Web::SVG {

SVGTextPathElement::SVGTextPathElement(DOM::RustMadePrefix prefix)
    : SVGTextContentElement(prefix)
{
}

void SVGTextPathElement::attribute_changed(Utf16FlyString const& name, Optional<Utf16String> const& old_value, Optional<Utf16String> const& value, Optional<Utf16FlyString> const& namespace_)
{
    Base::attribute_changed(name, old_value, value, namespace_);

    if (!namespace_.has_value() && name == AttributeNames::startOffset) {
        m_start_offset = SVGLength::parse_scalar_value(value.value_or({}));
        if (!m_start_offset.has_value()) {
            if (auto legacy_offset = parse_number_percentage(value.value_or({})); legacy_offset.has_value()) {
                m_start_offset = legacy_offset->is_percentage()
                    ? SVGLengthValue::percentage(legacy_offset->value() * 100.0)
                    : SVGLengthValue::number(legacy_offset->value());
            }
        }
    }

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
    struct Animation {
        SVGAnimateElement const* element;
        double begin;
        size_t sibling_order;
    };
    Vector<Animation> animations;
    for (auto* node = first_child(); node; node = node->next_sibling()) {
        auto const* animation = as_if<SVGAnimateElement>(node);
        if (!animation || !animation->text_path_attribute_animation())
            continue;
        if (auto begin = animation->interval_begin_time(); begin.has_value())
            animations.append({ animation, *begin, animations.size() });
    }
    if (animations.size() > 1) {
        std::sort(animations.data(), animations.data() + animations.size(), [](auto const& a, auto const& b) {
            if (a.begin < b.begin)
                return true;
            if (b.begin < a.begin)
                return false;
            return a.sibling_order < b.sibling_order;
        });
    }

    Optional<SVGTextPathAttributeValue> path;
    Optional<SVGTextPathAttributeValue> offset;
    for (auto const& animation : animations) {
        auto& underlying = animation.element->text_path_attribute_animation()->name == AttributeNames::path ? path : offset;
        if (auto sample = animation.element->sample_text_path_attribute(*this, underlying); sample.has_value())
            underlying = sample.release_value();
    }

    Optional<Utf16String> path_data;
    if (path.has_value())
        path_data = Utf16String::from_utf8(path->get<Path>().serialize());
    Optional<SVGLengthValue> start_offset;
    if (offset.has_value())
        start_offset = offset->get<SVGLengthValue>();
    if (path_data == m_animated_path && start_offset == m_animated_start_offset)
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
