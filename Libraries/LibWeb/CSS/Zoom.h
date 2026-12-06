/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/Forward.h>
#include <LibWebCommon/PixelUnits.h>

namespace Web::CSS {

bool animation_lengths_use_svg_user_units(PropertyID, DOM::Element const&);
NonnullRefPtr<StyleValue const> unscaled_by_zoom(PropertyID, NonnullRefPtr<StyleValue const>, double zoom);
NonnullRefPtr<StyleValue const> unscaled_by_zoom_for_cssom(PropertyID, NonnullRefPtr<StyleValue const>, double zoom, DOM::AbstractElement const&, ComputedValues const&);
double unscaled(double, double effective_zoom);
CSSPixels unscaled(CSSPixels, double effective_zoom);
double effective_zoom(DOM::Element const&);
double effective_zoom(Layout::NodeWithStyle const&);

}
