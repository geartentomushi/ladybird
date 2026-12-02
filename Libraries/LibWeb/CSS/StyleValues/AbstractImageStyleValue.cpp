/*
 * Copyright (c) 2025, Sam Atkins <sam@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "AbstractImageStyleValue.h"
#include <LibWeb/CSS/StyleValues/ImageSetStyleValue.h>
#include <LibWeb/CSS/StyleValues/ImageStyleValue.h>
#include <LibWeb/HTML/DecodedImageData.h>

namespace Web::CSS {

ImageStyleValue const* AbstractImageStyleValue::selected_image_style_value() const
{
    if (is_image())
        return &as_image();
    if (is_image_set()) {
        if (auto const* selected_image = as_image_set().selected_image(); selected_image && selected_image->is_image())
            return &selected_image->as_image();
    }
    return nullptr;
}

SizeWithAspectRatio AbstractImageStyleValue::natural_size(HTML::DecodedImageData const& decoded_image_data) const
{
    return {
        .width = decoded_image_data.intrinsic_width(),
        .height = decoded_image_data.intrinsic_height(),
        .aspect_ratio = decoded_image_data.intrinsic_aspect_ratio(),
    };
}

Optional<Painting::ImagePaint> AbstractImageStyleValue::image_paint(Painting::ImagePaintRequest const&) const
{
    if (is_linear_gradient() || is_radial_gradient() || is_conic_gradient())
        return Painting::ImagePaint { Painting::ImagePaint::Gradient { *this } };
    return {};
}

}
