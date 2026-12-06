/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Array.h>
#include <AK/Bitmap.h>
#include <AK/Math.h>
#include <AK/NumericLimits.h>
#include <LibCompositing/DisplayList/DisplayListResources.h>
#include <LibGfx/Font/Font.h>
#include <LibGfx/Font/Typeface.h>
#include <LibIPC/Decoder.h>
#include <LibIPC/Encoder.h>

namespace IPC {

template<>
ErrorOr<void> encode(Encoder& encoder, Compositing::DisplayListFontDescription const& description)
{
    TRY(encoder.encode(description.id));
    TRY(encoder.encode(description.typeface_id));
    TRY(encoder.encode(description.point_size));
    TRY(encoder.encode(description.variation_settings));
    TRY(encoder.encode(description.synthesis.bold));
    TRY(encoder.encode(description.synthesis.oblique_angle));
    TRY(encoder.encode(description.metric_overrides.ascent));
    TRY(encoder.encode(description.metric_overrides.descent));
    TRY(encoder.encode(description.metric_overrides.line_gap));
    TRY(encoder.encode(description.is_invisible));
    TRY(encoder.encode(description.palette.index));
    TRY(encoder.encode(static_cast<u32>(description.palette.overrides.size())));
    for (auto const& entry : description.palette.overrides) {
        TRY(encoder.encode(entry.index));
        TRY(encoder.encode(entry.color));
    }
    return {};
}

template<>
ErrorOr<Compositing::DisplayListFontDescription> decode(Decoder& decoder)
{
    auto id = TRY(decoder.decode<Compositing::FontResourceId>());
    auto typeface_id = TRY(decoder.decode<u64>());
    auto point_size = TRY(decoder.decode<float>());
    auto variation_settings = TRY(decoder.decode<Gfx::FontVariationSettings>());
    Gfx::FontSynthesis synthesis;
    synthesis.bold = TRY(decoder.decode<bool>());
    synthesis.oblique_angle = TRY(decoder.decode<float>());
    if (!__builtin_isfinite(synthesis.oblique_angle) || AK::fabs(synthesis.oblique_angle) > 90)
        return Error::from_string_literal("Invalid synthetic oblique angle");
    auto ascent = TRY(decoder.decode<Optional<float>>());
    auto descent = TRY(decoder.decode<Optional<float>>());
    auto line_gap = TRY(decoder.decode<Optional<float>>());
    for (auto const& metric : { ascent, descent, line_gap }) {
        if (metric.has_value() && (!__builtin_isfinite(*metric) || *metric < 0))
            return Error::from_string_literal("Invalid font metric override");
    }
    auto is_invisible = TRY(decoder.decode<bool>());
    auto palette_index = TRY(decoder.decode<u16>());
    auto override_count = TRY(decoder.decode<u32>());
    constexpr size_t palette_index_count = static_cast<size_t>(NumericLimits<u16>::max()) + 1;
    if (override_count > palette_index_count)
        return Error::from_string_literal("Too many font palette overrides");

    Gfx::FontPalette palette { .index = palette_index, .overrides = {} };
    if (override_count > 0) {
        Array<u8, palette_index_count / 8> seen_indices_storage {};
        Bitmap seen_indices { seen_indices_storage.data(), palette_index_count };
        for (u32 i = 0; i < override_count; ++i) {
            auto index = TRY(decoder.decode<u16>());
            if (seen_indices.get(index))
                return Error::from_string_literal("Duplicate font palette override index");
            seen_indices.set(index, true);
            auto color = TRY(decoder.decode<u32>());
            TRY(palette.overrides.try_append({ index, color }));
        }
    }

    return Compositing::DisplayListFontDescription {
        .id = id,
        .typeface_id = typeface_id,
        .point_size = point_size,
        .variation_settings = move(variation_settings),
        .synthesis = synthesis,
        .metric_overrides = { ascent, descent, line_gap },
        .is_invisible = is_invisible,
        .palette = move(palette),
    };
}

template<>
ErrorOr<void> encode(Encoder& encoder, Compositing::TypefaceRegistration const& registration)
{
    TRY(encoder.encode(registration.typeface_id));
    TRY(encoder.encode(*registration.typeface));
    return {};
}

template<>
ErrorOr<Compositing::TypefaceRegistration> decode(Decoder& decoder)
{
    auto typeface_id = TRY(decoder.decode<u64>());
    auto typeface = TRY(decoder.decode<NonnullRefPtr<Gfx::Typeface const>>());

    return Compositing::TypefaceRegistration {
        .typeface_id = typeface_id,
        .typeface = move(typeface),
    };
}

template<>
ErrorOr<void> encode(Encoder& encoder, Compositing::DisplayListImageFrameResource const& resource)
{
    TRY(encoder.encode(resource.id));
    TRY(encoder.encode(resource.frame));
    return {};
}

template<>
ErrorOr<Compositing::DisplayListImageFrameResource> decode(Decoder& decoder)
{
    auto id = TRY(decoder.decode<Compositing::ImageFrameResourceId>());
    auto frame = TRY(decoder.decode<Gfx::DecodedImageFrame>());

    return Compositing::DisplayListImageFrameResource {
        .id = id,
        .frame = move(frame),
    };
}

}
