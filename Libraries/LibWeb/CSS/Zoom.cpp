/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibWeb/CSS/ComputedStyleWorkingSet.h>
#include <LibWeb/CSS/ComputedValues.h>
#include <LibWeb/CSS/PropertyID.h>
#include <LibWeb/CSS/StyleEngineInput.h>
#include <LibWeb/CSS/StyleValues/StyleValue.h>
#include <LibWeb/CSS/Zoom.h>
#include <LibWeb/DOM/AbstractElement.h>
#include <LibWeb/DOM/Element.h>
#include <LibWeb/Layout/Node.h>

namespace Web::CSS {

bool animation_lengths_use_svg_user_units(PropertyID property_id, DOM::Element const& element)
{
    return element.is_svg_element()
        && StyleValueFFI::rust_animation_lengths_use_svg_user_units(to_underlying(property_id), svg_element_has_css_layout_box(element));
}

// https://drafts.csswg.org/css-viewport/#zoom-om
// Computed style APIs (i.e., all values returned by getComputedStyle()) that are non-auto and non-percentage lengths
// must be unscaled.
NonnullRefPtr<StyleValue const> unscaled_by_zoom(PropertyID property_id, NonnullRefPtr<StyleValue const> value, double zoom)
{
    if (zoom == 1 || property_id == PropertyID::Zoom)
        return value;
    if (auto const* unscaled = StyleValueFFI::rust_style_value_unscaled_by_zoom(value->rust_style_value_data(), zoom))
        return StyleValue::adopt_rust_style_value_data(unscaled);
    return value;
}

NonnullRefPtr<StyleValue const> unscaled_by_zoom_for_cssom(PropertyID property_id, NonnullRefPtr<StyleValue const> value, double zoom, DOM::AbstractElement const& abstract_element, ComputedValues const& style)
{
    if (zoom != 1 && !abstract_element.pseudo_element().has_value() && abstract_element.element().is_svg_element()) {
        if (property_is_logical_alias(property_id))
            property_id = map_logical_alias_to_physical_property(property_id, { style.writing_mode(), style.direction() });
        auto const* animation = style.animated_properties();
        bool const is_animated = animation && ComputedValuesFFI::rust_animated_overlay_effective_value(animation->overlay(), to_underlying(property_id), style.is_property_important(property_id));
        if (is_animated ? animation_lengths_use_svg_user_units(property_id, abstract_element.element())
                        : !StyleValueFFI::rust_zoom_applies_to_property_lengths(to_underlying(property_id), svg_element_has_css_layout_box(abstract_element.element())))
            return value;
    }
    return unscaled_by_zoom(property_id, move(value), zoom);
}

// https://drafts.csswg.org/css-viewport/#unscaled
// The unscaled value of a CSS length relative to an element is the scaled value divided by the element's effective
// zoom.
double unscaled(double value, double effective_zoom)
{
    return effective_zoom == 1 ? value : value / effective_zoom;
}

CSSPixels unscaled(CSSPixels value, double effective_zoom)
{
    if (effective_zoom == 1)
        return value;
    return CSSPixels::nearest_value_for(unscaled(value.to_double(), effective_zoom));
}

// https://drafts.csswg.org/css-viewport/#effective-zoom
double effective_zoom(DOM::Element const& element)
{
    auto const* inherited_values = element.style_inherited_set_values();
    return inherited_values ? effective_zoom_of(*inherited_values) : 1;
}

double effective_zoom(Layout::NodeWithStyle const& layout_node)
{
    return effective_zoom_of(layout_node.inherited_set_values());
}

}
