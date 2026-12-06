/*
 * Copyright (c) 2023, MacDue <macdue@dueutil.tech>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibURL/URL.h>
#include <LibWeb/SVG/AttributeNames.h>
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

    if (old_value != value
        && ((!namespace_.has_value() && name.is_one_of(AttributeNames::path, AttributeNames::startOffset, AttributeNames::href))
            || (namespace_ == Namespace::XLink && name == AttributeNames::href)))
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
