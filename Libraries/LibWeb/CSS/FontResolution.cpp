/*
 * Copyright (c) 2018-2025, Andreas Kling <andreas@ladybird.org>
 * Copyright (c) 2021, the SerenityOS developers.
 * Copyright (c) 2021-2025, Sam Atkins <sam@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Platform.h>
#include <AK/StdLibExtras.h>
#include <LibGfx/Font/Font.h>
#include <LibGfx/Font/FontDatabase.h>
#ifdef AK_OS_MACOS
#    include <LibGfx/Font/TypefaceCoreText.h>
#endif
#include <LibWeb/CSS/ComputedStyleWorkingSet.h>
#include <LibWeb/CSS/FontResolution.h>
#include <LibWeb/CSS/StyleValues/KeywordStyleValue.h>
#include <LibWeb/CSS/StyleValues/RustStyleValueHandle.h>
#include <LibWeb/CSS/StyleValues/StyleValueList.h>
#include <LibWeb/Platform/FontPlugin.h>
#include <LibWeb/StyleEngineRustFFI.h>
#include <LibWeb/StyleValueRustFFI.h>
#include <LibWeb/ValueParserRustFFI.h>

namespace Web::CSS {

static constexpr Array<double, 9> font_width_percentages { { 50.0, 62.5, 75.0, 87.5, 100.0, 112.5, 125.0, 150.0, 200.0 } };

static double font_width_percentage_from_bucket(unsigned width)
{
    if (width < Gfx::FontWidth::UltraCondensed || width > Gfx::FontWidth::UltraExpanded)
        width = Gfx::FontWidth::Normal;
    return font_width_percentages[width - Gfx::FontWidth::UltraCondensed];
}

static unsigned font_width_bucket_from_percentage(double percentage)
{
    size_t best = 0;
    auto best_distance = AK::fabs(percentage - font_width_percentages[0]);
    for (size_t i = 1; i < font_width_percentages.size(); ++i) {
        auto distance = AK::fabs(percentage - font_width_percentages[i]);
        if (distance < best_distance) {
            best_distance = distance;
            best = i;
        }
    }
    return best + Gfx::FontWidth::UltraCondensed;
}

#ifdef AK_OS_MACOS
static Optional<Utf16FlyString> macos_generic_font_name(Keyword family, StyleEngineFFI::GenericFontLanguage language)
{
    if (family != Keyword::Serif && family != Keyword::SansSerif)
        return {};
    bool serif = family == Keyword::Serif;
    switch (language) {
    case StyleEngineFFI::GenericFontLanguage::SimplifiedChinese:
        return serif ? "Songti SC"_utf16_fly_string : "PingFang SC"_utf16_fly_string;
    case StyleEngineFFI::GenericFontLanguage::TraditionalChinese:
        return serif ? "Songti TC"_utf16_fly_string : "PingFang TC"_utf16_fly_string;
    case StyleEngineFFI::GenericFontLanguage::Japanese:
        return serif ? "Hiragino Mincho ProN"_utf16_fly_string : "Hiragino Sans"_utf16_fly_string;
    case StyleEngineFFI::GenericFontLanguage::Korean:
        return serif ? "AppleMyungjo"_utf16_fly_string : "Apple SD Gothic Neo"_utf16_fly_string;
    case StyleEngineFFI::GenericFontLanguage::Default:
        return {};
    }
    VERIFY_NOT_REACHED();
}

bool generic_font_uses_feature_values_for_family(ComputedFontCacheKey const& key, Utf16FlyString const& family_name)
{
    if (key.generic_font_language == StyleEngineFFI::GenericFontLanguage::Default || Platform::FontPlugin::the().is_layout_test_mode())
        return false;
    if (!key.feature_values[to_underlying(FontResolutionFeatureInput::FontVariantAlternates)]
        && !key.feature_values[to_underlying(FontResolutionFeatureInput::FontPalette)])
        return false;
    return any_of(key.font_families, [&](ComputedFontFamily const& family) {
        if (!family.has<GenericFontFamily>())
            return false;
        auto name = macos_generic_font_name(to_keyword(family.get<GenericFontFamily>()), key.generic_font_language);
        return name.has_value() && name->equals_ignoring_ascii_case(family_name);
    });
}

static Optional<Gfx::SystemUIFontKind> macos_system_ui_font_kind_from_family_name(Utf16FlyString const& family)
{
    if (family.is_one_of("-apple-system"sv, "-apple-system-font"sv, "-webkit-system-font"sv, "system-ui"sv, "ui-sans-serif"sv))
        return Gfx::SystemUIFontKind::System;
    if (family == "ui-serif"sv)
        return Gfx::SystemUIFontKind::Serif;
    if (family == "ui-monospace"sv)
        return Gfx::SystemUIFontKind::Monospace;
    if (family == "ui-rounded"sv)
        return Gfx::SystemUIFontKind::Rounded;
    return {};
}
#endif

// https://drafts.csswg.org/css-fonts-4/#font-synthesis-weight
// How a face of the snapshot registered under `key` is synthesized for the request: never bolder where its font-weight
// descriptor claims bold weights, nor slanted where its font-style descriptor claims a slant, whatever its file holds.
// And always bolder for a bold request where its font-weight descriptor claims only weights lighter than bold, since the
// family as declared then has no bold face, even where its file has a weight axis that goes further.
static Gfx::FontSynthesis synthesis_for_face(FontFaceSnapshot::Face const& face, FontFaceKey const& key, Gfx::Typeface const& typeface, Gfx::FontSynthesisRequest const& request, Gfx::FontVariationSettings const& variations)
{
    auto synthesis = typeface.synthesis_for(request, variations);
    if (!face.weight_descriptor_is_auto)
        synthesis.bold = key.weight.max < 600 && request.allows_weight && request.weight >= 600;
    if (key.slope != 0)
        synthesis.oblique_angle = 0;
    return synthesis;
}

struct PaletteApplication {
    RustStyleValueHandle mix;
    Vector<FontFaceSnapshot::PaletteValues> palettes;
};

// The OpenType features a request asks for, and the tags of those among them that only the features enabled by default
// set, with the palette that it draws color fonts with.
struct RequestedShapeFeatures {
    Gfx::ShapeFeatures features;
    Vector<u32, 4> tags_set_by_default;
};

// https://drafts.csswg.org/css-fonts-4/#feature-variation-precedence
static Gfx::ShapeFeatures shape_features_for_face(FontFaceSnapshot::Face const& face, RequestedShapeFeatures const& requested)
{
    if (face.feature_settings.is_empty())
        return requested.features;

    // 7. If the font is defined via an @font-face rule, the font features implied by the font-feature-settings
    //    descriptor in the @font-face rule are applied.
    // NB: Only the features enabled by default come before this step, so the features of later steps keep their values.
    auto features = requested.features;
    for (auto const& setting : face.feature_settings) {
        auto tag = Gfx::FourCC(setting.tag).to_u32();
        auto existing = features.find_if([&](auto const& feature) { return Gfx::FourCC(feature.tag).to_u32() == tag; });
        if (existing == features.end())
            features.append({ { setting.tag[0], setting.tag[1], setting.tag[2], setting.tag[3] }, setting.value });
        else if (requested.tags_set_by_default.contains_slow(tag))
            existing->value = setting.value;
    }
    return features;
}

struct FontFaceSize {
    float points;
    bool apply_size_adjust;
    bool automatic_optical_size;
    PaletteApplication const* palette { nullptr };
    Vector<Gfx::FourCC, 2> axes_set_by_property;
};

static void collect_palettes(PaletteApplication& application, StyleValue const& value, FontFaceSnapshot const& snapshot, Utf16FlyString const& family, TreeScopeID scope)
{
    if (value.is_palette_mix()) {
        auto const& children = value.rust_style_value_data()->palette_mix._0->palettes;
        for (size_t i = 0; i < children.length(); ++i)
            collect_palettes(application, *StyleValue::wrap_rust_child(children.pointer[i]), snapshot, family, scope);
        return;
    }
    if (value.is_custom_ident()) {
        if (auto const* palette = snapshot.font_palette_values(string_from_style_value(NonnullRefPtr<StyleValue const> { value }), family, scope)) {
            application.palettes.append(*palette);
            return;
        }
    }
    FontFaceSnapshot::PaletteValues palette;
    if (value.to_keyword() == Keyword::Light)
        palette.background = Gfx::Font::PaletteBackground::Light;
    else if (value.to_keyword() == Keyword::Dark)
        palette.background = Gfx::Font::PaletteBackground::Dark;
    application.palettes.append(move(palette));
}

static NonnullRefPtr<Gfx::Font const> apply_palette(NonnullRefPtr<Gfx::Font const> font, PaletteApplication const* application)
{
    if (!application || application->palettes.is_empty())
        return font;
    if (!application->mix) {
        auto const& palette = application->palettes.first();
        return font->with_palette(palette.index, palette.background, palette.overrides.span());
    }
    Vector<Vector<u32>> palettes;
    for (auto const& palette : application->palettes) {
        auto colors = font->with_palette(palette.index, palette.background, palette.overrides.span())->palette_colors();
        if (colors.is_empty())
            return font;
        palettes.append(move(colors));
    }
    Vector<u32> colors;
    colors.resize(palettes.size());
    Vector<Gfx::FontPaletteOverride> overrides;
    for (size_t index = 0; index < palettes.first().size(); ++index) {
        for (size_t i = 0; i < colors.size(); ++i)
            colors[i] = palettes[i][index];
        auto color = StyleValueFFI::rust_style_value_mix_palette_color(application->mix.data(), colors.data(), colors.size());
        overrides.append({ static_cast<u16>(index), Gfx::Color::from_bgra(color) });
    }
    return font->with_palette(0, {}, overrides.span());
}

// https://drafts.csswg.org/css-fonts-4/#feature-variation-precedence
static Optional<Gfx::FontVariationSettings> variations_with_face_descriptors(FontFaceSnapshot::Face const& face, FontFaceKey const& key, FontFaceSize const& size, Gfx::FontVariationSettings const& requested_variations)
{
    // 2. Font variations as enabled by the font-weight, font-width, and font-style properties are applied.
    //    If the selected font is defined in an @font-face rule, then the values applied at this step should be clamped
    //    to the value of the font-weight, font-width, and font-style descriptors in that @font-face rule.
    auto clamps_width = face.width_descriptor.has_value() && !size.axes_set_by_property.contains_slow(Gfx::FourCC("wdth"));
    auto clamps_weight = !face.weight_descriptor_is_auto && !size.axes_set_by_property.contains_slow(Gfx::FourCC("wght"));
    if (!clamps_width && !clamps_weight && face.variation_settings.is_empty())
        return {};

    auto variations = requested_variations;
    if (clamps_width) {
        auto width = requested_variations.axes.get(Gfx::FourCC("wdth")).value_or(100);
        variations.set_width(clamp(width, static_cast<float>(face.width_descriptor->min), static_cast<float>(face.width_descriptor->max)));
    }
    if (clamps_weight) {
        if (auto weight = requested_variations.axes.get(Gfx::FourCC("wght")); weight.has_value())
            variations.set_weight(clamp(*weight, static_cast<float>(key.weight.min), static_cast<float>(key.weight.max)));
    }

    // 6. If the font is defined via an @font-face rule, the font variations implied by the font-variation-settings
    //    descriptor in the @font-face rule are applied.
    // AD-HOC: The spec applies the optical size of font-optical-sizing in a later step, but an "opsz" value of the
    //         descriptor takes precedence over it, as in other browsers. Only the axes of the font-variation-settings
    //         property, which come in a later step, keep their values.
    for (auto const& [tag, value] : face.variation_settings.axes) {
        if (size.axes_set_by_property.contains_slow(tag))
            continue;
        variations.axes.set(tag, value);
    }
    return variations;
}

// What one face of the snapshot renders with. A face still waiting on its load becomes a pending entry: a cascade is
// frozen and laid out on whichever thread resolves it, so the entry reads the snapshot and the typeface the face
// publishes, and only selecting it for a rendered code point, on the document thread, reaches the face, by its number
// through the document's registry.
static RefPtr<Gfx::FontCascadeListBuilder> font_for_face(FontFaceSnapshot::Face const& face, FontFaceKey const& key, FontFaceSize size, Gfx::FontVariationSettings const& requested_variations, RequestedShapeFeatures const& requested_shape_features, Gfx::FontSynthesisRequest const& synthesis_request)
{
    if (face.is_unusable)
        return {};
    auto shape_features = shape_features_for_face(face, requested_shape_features);
    auto point_size = size.points;
    auto adjusted_variations = variations_with_face_descriptors(face, key, size, requested_variations);
    if (size.apply_size_adjust && face.size_adjust != 1) {
        point_size = clamp(size.points * face.size_adjust, 0.0, CSSPixels::max().to_double() * 0.75);
        if (size.automatic_optical_size && !face.variation_settings.axes.contains(Gfx::FourCC("opsz"))) {
            if (!adjusted_variations.has_value())
                adjusted_variations = requested_variations;
            adjusted_variations->set_optical_sizing(point_size / 0.75f);
        }
    }
    auto const& variations = adjusted_variations.has_value() ? *adjusted_variations : requested_variations;
    auto font_list = Gfx::FontCascadeListBuilder::create();
    if (face.typeface) {
        auto font = face.typeface->font(point_size, variations, shape_features, synthesis_for_face(face, key, *face.typeface, synthesis_request, variations), face.metrics_overrides);
        font_list->add(apply_palette(move(font), size.palette), face.unicode_ranges);
    } else if (face.has_urls) {
        Optional<PaletteApplication> palette;
        if (size.palette)
            palette = *size.palette;
        font_list->add_pending_face(face.unicode_ranges, face.id, face.rendering_state, [face, key, rendering_typeface = face.rendering_typeface, point_size, variations, shape_features, synthesis_request, palette = move(palette)]() -> RefPtr<Gfx::Font const> {
            if (auto typeface = rendering_typeface->get()) {
                auto font = typeface->font(point_size, variations, shape_features, synthesis_for_face(face, key, *typeface, synthesis_request, variations), face.metrics_overrides);
                return apply_palette(move(font), palette.has_value() ? &*palette : nullptr);
            }
            return {};
        });
    }
    if (font_list->is_empty())
        return {};
    return font_list;
}

struct MatchingFontCandidate {
    FontFaceKey key;
    Gfx::Typeface const* system_typeface { nullptr };

    [[nodiscard]] RefPtr<Gfx::FontCascadeListBuilder> font_with_point_size(FontFaceSnapshot const& snapshot, FontFaceSize size, Gfx::FontVariationSettings const& variations, RequestedShapeFeatures const& shape_features, Gfx::FontSynthesisRequest const& synthesis_request) const
    {
        if (system_typeface) {
            auto font_list = Gfx::FontCascadeListBuilder::create();
            auto font = system_typeface->font(size.points, variations, shape_features.features, system_typeface->synthesis_for(synthesis_request, variations));
            font_list->add(apply_palette(move(font), size.palette));
            return font_list;
        }

        auto const* faces = snapshot.faces(key);
        if (!faces)
            return {};

        auto font_list = Gfx::FontCascadeListBuilder::create();
        for (auto const& face : *faces) {
            if (face.is_unusable)
                continue;
            if (auto face_fonts = font_for_face(face, key, size, variations, shape_features, synthesis_request)) {
                font_list->extend(move(*face_fonts));
                continue;
            }
            // Unloaded subset face: surface it as a pending entry so the fetch only
            // fires once font_for_code_point() sees a codepoint in its unicode-range.
            if (face.has_urls && face.has_non_default_unicode_range)
                font_list->add_pending_face(face.unicode_ranges, face.id, face.rendering_state);
        }
        if (font_list->is_empty())
            return {};
        return font_list;
    }
};

// Partial implementation of the font-matching algorithm: https://www.w3.org/TR/css-fonts-4/#font-matching-algorithm
// FIXME: This should be replaced by the full CSS font selection algorithm.
// Whether a family name can name the document's own @font-face faces, or only the platform's fonts.
enum class FontFamilySource : u8 {
    AuthorAndSystem,
    AuthorOnly,
    SystemOnly,
};

static RefPtr<Gfx::FontCascadeListBuilder> font_matching_algorithm(FontFaceSnapshot const& snapshot, Utf16FlyString const& family_name, FontFaceSnapshot::Family const* author_family, int weight, Percentage const& font_width, int slope, double oblique_angle, bool oblique_only, FontFaceSize size, Gfx::FontVariationSettings const& variations, RequestedShapeFeatures const& shape_features, Gfx::FontSynthesisRequest const& synthesis_request, FontFamilySource source)
{
    // If a font family match occurs, the user agent assembles the set of font faces in that family and then
    // narrows the set to a single face using other font properties in the order given below.
    Vector<MatchingFontCandidate> matching_family_fonts;
    if (author_family) {
        for (auto const* key : author_family->face_keys) {
            if (any_of(*snapshot.faces(*key), [](auto const& face) { return !face.is_unusable; }))
                matching_family_fonts.empend(*key);
        }
    }
    auto add_installed_family = [&](Utf16FlyString const& name) {
        Gfx::FontDatabase::the().for_each_typeface_with_family_name(name, [&](Gfx::Typeface const& typeface) {
            auto width = font_width_percentage_from_bucket(typeface.width());
            matching_family_fonts.append({
                .key = {
                    .family_name = typeface.family(),
                    // FIXME: Support system fonts that have a range of weights, etc.
                    .weight = { static_cast<int>(typeface.weight()), static_cast<int>(typeface.weight()) },
                    .slope = typeface.slope(),
                    .width = { width, width },
                },
                .system_typeface = &typeface,
            });
        });
    };
    if (!author_family && source != FontFamilySource::AuthorOnly)
        add_installed_family(family_name);

    // https://drafts.csswg.org/css-fonts-4/#font-matching-algorithm
    // 3. For other family names, the user agent attempts to find the family name among fonts defined via @font-face
    //    rules and then among available installed fonts (this may include font aliases), ...
    // NB: A quoted generic family name, such as "monospace", names a family, so the platform's default font for that
    //     generic family isn't an alias of it.
    if (matching_family_fonts.is_empty() && !author_family && source != FontFamilySource::AuthorOnly) {
        auto family_name_utf8 = MUST(family_name.view().to_utf8());
        auto keyword = keyword_from_string(family_name_utf8);
        auto names_generic_family = keyword.has_value() && keyword_to_generic_font_family(*keyword).has_value();
        auto alias = names_generic_family ? Optional<Utf16FlyString> {} : Gfx::FontDatabase::the().resolve_family(family_name_utf8, 400, 0);
        if (alias.has_value() && !alias->equals_ignoring_ascii_case(family_name))
            add_installed_family(*alias);
    }

    if (matching_family_fonts.is_empty())
        return {};

    Vector<Parser::ValueParserFFI::FfiFontMatchingCandidate> weighed_candidates;
    weighed_candidates.ensure_capacity(matching_family_fonts.size());
    for (auto const& candidate : matching_family_fonts)
        weighed_candidates.unchecked_append({ candidate.key.weight.min, candidate.key.weight.max, candidate.key.slope, candidate.key.width.min, candidate.key.width.max, candidate.key.oblique_angles.min, candidate.key.oblique_angles.max });
    Vector<size_t> order;
    order.resize(matching_family_fonts.size());
    auto order_length = Parser::ValueParserFFI::rust_font_matching_order(weighed_candidates.span(), weight, font_width.value(), slope, static_cast<float>(oblique_angle), author_family != nullptr, oblique_only, order.span());
    for (auto index : order.span().trim(order_length)) {
        if (auto found_font = matching_family_fonts[index].font_with_point_size(snapshot, size, variations, shape_features, synthesis_request))
            return found_font;
    }
    return {};
}

static void const* feature_value_data(ComputedFontCacheKey const& key, FontResolutionFeatureInput input)
{
    auto const& value = key.feature_values[to_underlying(input)];
    return value ? value->rust_style_value_data() : nullptr;
}

// The OpenType features a request asks of the fonts of a family, with the family's @font-feature-values, if any.
static RequestedShapeFeatures shape_features_for(ComputedFontCacheKey const& key, FontFeatureValues const* family_feature_values)
{
    Array<void const*, font_resolution_feature_input_count> values;
    for (size_t index = 0; index < values.size(); ++index)
        values[index] = feature_value_data(key, static_cast<FontResolutionFeatureInput>(index));
    RequestedShapeFeatures features;
    Parser::ValueParserFFI::rust_font_shape_features(
        values.data(), family_feature_values,
        [](void const* family_feature_values, Parser::ValueParserFFI::FontFeatureValuesRuleKind kind, Parser::ValueParserFFI::FfiUtf16View name, size_t* count) -> u32 const* {
            auto values = static_cast<FontFeatureValues const*>(family_feature_values)->features.get({ kind, Utf16FlyString::from_utf16({ reinterpret_cast<char16_t const*>(name.utf16), name.length }) });
            if (!values.has_value())
                return nullptr;
            *count = values->size();
            return values->data();
        },
        &features,
        [](void* features, u32 tag, u32 value, bool set_by_feature_settings, bool requested_by_font_variant_caps, bool set_by_default) {
            auto& requested = *static_cast<RequestedShapeFeatures*>(features);
            auto four_cc = Gfx::FourCC::from_u32(tag);
            requested.features.append({ { four_cc.cc[0], four_cc.cc[1], four_cc.cc[2], four_cc.cc[3] }, value, set_by_feature_settings, requested_by_font_variant_caps });
            if (set_by_default)
                requested.tags_set_by_default.append(tag);
        });
    return features;
}

// The metric of a font that font-size-adjust normalizes, divided by the font's size, or zero for a font without a size.
static double font_size_adjust_aspect_value(Gfx::Font const& font, FontSizeAdjustMetric metric)
{
    auto font_size = font.pixel_size();
    if (!(font_size > 0))
        return 0;
    auto const& metrics = font.pixel_metrics();

    // https://drafts.csswg.org/css-fonts-5/#font-size-adjust-prop
    switch (metric) {
    case FontSizeAdjustMetric::ExHeight:
        // Normalize the aspect value of the fonts, using the x-height divided by the font size.
        return metrics.x_height / font_size;
    case FontSizeAdjustMetric::CapHeight:
        // Normalize the cap-height of the fonts, using the cap-height by the font size.
        return metrics.cap_height / font_size;
    case FontSizeAdjustMetric::ChWidth:
        // Normalize the horizontal narrow pitch of the fonts, using the advance width of “0” (ZERO, U+0030) divided by
        // the font size.
        return metrics.advance_of_ascii_zero / font_size;
    case FontSizeAdjustMetric::IcWidth:
        // Normalize the horizontal wide pitch of the font, using the advance width of “水” (CJK water ideograph,
        // U+6C34) divided by the font size.
        // NB: Where the font has no such glyph, this assumes 1em, as the ic unit does:
        //     https://drafts.csswg.org/css-values-4/#ic
        return font.horizontal_advance_of_code_point(0x6C34).value_or(font_size) / font_size;
    case FontSizeAdjustMetric::IcHeight:
        // Normalize the vertical wide pitch of the font, using the advance height of “水” (CJK water ideograph,
        // U+6C34) divided by the font size.
        return font.vertical_advance_of_code_point(0x6C34).value_or(font_size) / font_size;
    }
    VERIFY_NOT_REACHED();
}

NonnullRefPtr<Gfx::FontCascadeList const> resolve_font_cascade(FontFaceSnapshot const& snapshot, ComputedFontCacheKey const& key, FontFeatureValuesProvider const& font_feature_values_for_family)
{
    auto const& font_families = key.font_families;
    auto font_size = key.font_size.to_float();
    auto slope = key.font_slope;
    auto font_weight = key.font_weight;
    auto const& font_width = key.font_width;
    auto font_optical_sizing = key.font_optical_sizing;
    auto const& font_palette = key.feature_values[to_underlying(FontResolutionFeatureInput::FontPalette)];
    auto palette_for_family = [&](Utf16FlyString const& family) {
        PaletteApplication application;
        if (font_palette && font_palette->to_keyword() != Keyword::Normal) {
            if (font_palette->is_palette_mix())
                application.mix = RustStyleValueHandle::retained(font_palette->rust_style_value_data());
            collect_palettes(application, *font_palette, snapshot, family, key.font_feature_values_scope);
        }
        return application;
    };

    // FIXME: We round to int here as that is what is expected by our font infrastructure below
    auto weight = round_to<int>(font_weight);
    // https://drafts.csswg.org/css-fonts-4/#font-synthesis-style
    // "oblique-only: Synthesis of an oblique face is allowed when the requested style is oblique, but not when it is
    // italic."
    auto synthesis_style = (key.font_synthesis >> StyleEngineFFI::FONT_SYNTHESIS_STYLE_SHIFT) & 3;
    auto oblique_only = synthesis_style == StyleEngineFFI::FONT_SYNTHESIS_STYLE_OBLIQUE_ONLY;
    Gfx::FontSynthesisRequest synthesis_request {
        .weight = weight,
        .slope = slope,
        // NB: An italic request is synthesized with the default oblique angle.
        .oblique_angle = slope == 2 ? static_cast<float>(key.font_oblique_angle) : 14.0f,
        .allows_weight = !(key.font_synthesis & StyleEngineFFI::FONT_SYNTHESIS_NO_WEIGHT),
        .allows_style = synthesis_style == 0 || (synthesis_style == StyleEngineFFI::FONT_SYNTHESIS_STYLE_OBLIQUE_ONLY && slope == 2),
        .allows_small_caps = !(key.font_synthesis & StyleEngineFFI::FONT_SYNTHESIS_NO_SMALL_CAPS),
    };

    // The size the lookups below select fonts at, which font-size-adjust can change for each family.
    Gfx::FontVariationSettings variation;
    // https://drafts.csswg.org/css-fonts-5/#size-adjust-desc
    // The font-size-adjust property cancels the descriptor's scale by normalizing the font's metrics to font-size.
    FontFaceSize face_size { .points = 0, .apply_size_adjust = !key.font_size_adjust.has_value() && !key.is_font_size_adjust_probe, .automatic_optical_size = false, .axes_set_by_property = {} };
    auto select_fonts_at = [&](float font_size_used_value) {
        variation = {};
        face_size.automatic_optical_size = font_optical_sizing == FontOpticalSizing::Auto;
        face_size.axes_set_by_property.clear_with_capacity();
        variation.set_weight(font_weight);
        variation.set_width(font_width.value());

        // NB: The spec recommends that we use the 'used value' of font-size for 'opsz' when font-optical-sizing is 'auto'.
        // FIXME: User agents must not select a value for the "opsz" axis which is not supported by the font used for
        //        rendering the text. This can be accomplished by clamping a chosen value to the range supported by the
        //        font. https://drafts.csswg.org/css-fonts/#font-optical-sizing-def
        if (font_optical_sizing == FontOpticalSizing::Auto)
            variation.set_optical_sizing(font_size_used_value);

        struct FontVariationSettingsTarget {
            Gfx::FontVariationSettings& variation;
            bool& automatic_optical_size;
            Vector<Gfx::FourCC, 2>& axes_set_by_property;
        } target { variation, face_size.automatic_optical_size, face_size.axes_set_by_property };
        Parser::ValueParserFFI::rust_font_variation_axes(feature_value_data(key, FontResolutionFeatureInput::FontVariationSettings), &target, [](void* target, u32 tag, double value) {
            auto& [variation, automatic_optical_size, axes_set_by_property] = *static_cast<FontVariationSettingsTarget*>(target);
            auto four_cc = Gfx::FourCC::from_u32(tag);
            if (four_cc == Gfx::FourCC("opsz"))
                automatic_optical_size = false;
            variation.axes.set(four_cc, value);
            axes_set_by_property.append(four_cc);
        });

        // FIXME: Implement the full font-matching algorithm: https://www.w3.org/TR/css-fonts-4/#font-matching-algorithm
        face_size.points = font_size_used_value * 0.75f;
    };
    select_fonts_at(font_size);

    // https://drafts.csswg.org/css-fonts-5/#font-size-adjust-prop
    // Each font’s used size is normalized to match the chosen font metric to this specified proportion of the computed
    // 'font-size'. In other words, for each glyph, the adjusted font size to use u is calculated as:
    //     u = ( m / m′ ) s
    // where:
    //     s = computed 'font-size' value
    //     m = metric as specified by the 'font-size-adjust' property
    //     m′ = metric as specified in the actual font
    //     u = adjusted font-size to use
    // NB: This measures m′ in the first font each family resolves to, and sizes all of that family's fonts by it.
    auto adjusted_font_size_for = [&](Gfx::Font const& font) -> Optional<float> {
        if (!key.font_size_adjust.has_value())
            return {};
        auto aspect_value = font_size_adjust_aspect_value(font, key.font_size_adjust->metric);
        // ISSUE(6384): If the required font metric cannot be derived from a font, then that font’s size is not adjusted.
        if (!(aspect_value > 0))
            return {};
        auto adjusted_font_size = CSSPixels::nearest_value_for(key.font_size_adjust->value / aspect_value * font_size).to_float();
        if (adjusted_font_size == font_size)
            return {};
        return adjusted_font_size;
    };
    auto with_font_size_adjust = [&](auto find) -> RefPtr<Gfx::FontCascadeListBuilder> {
        auto found_font_list = find();
        if (!key.font_size_adjust.has_value() || !found_font_list)
            return found_font_list;
        Gfx::Font const* first_font = nullptr;
        found_font_list->for_each_font_entry([&](auto const& entry) {
            if (!first_font)
                first_font = entry.font.ptr();
        });
        auto adjusted_font_size = first_font ? adjusted_font_size_for(*first_font) : Optional<float> {};
        if (!adjusted_font_size.has_value())
            return found_font_list;
        select_fonts_at(*adjusted_font_size);
        auto adjusted_font_list = find();
        select_fonts_at(font_size);
        return adjusted_font_list ? adjusted_font_list : found_font_list;
    };

#ifdef AK_OS_MACOS
    auto find_macos_system_ui_font = [&](Gfx::SystemUIFontKind kind, Utf16FlyString const& family) -> RefPtr<Gfx::FontCascadeListBuilder> {
        auto shape_features = shape_features_for(key, &font_feature_values_for_family(family));
        auto typeface = Gfx::TypefaceCoreText::system_ui({ kind, static_cast<u16>(weight), static_cast<u16>(font_width_bucket_from_percentage(font_width.value())), static_cast<u8>(slope) });
        if (!typeface)
            return {};

        auto font_list = Gfx::FontCascadeListBuilder::create();
        auto font = typeface->font(face_size.points, variation, shape_features.features, typeface->synthesis_for(synthesis_request, variation));
        auto palette = palette_for_family(family);
        font_list->add(apply_palette(move(font), &palette));
        return font_list;
    };
#endif

    auto find_font = [&](Utf16FlyString const& family, FontFamilySource source = FontFamilySource::AuthorAndSystem) -> RefPtr<Gfx::FontCascadeListBuilder> {
        auto const shape_features = shape_features_for(key, &font_feature_values_for_family(family));
        auto const* author_family = source == FontFamilySource::AuthorAndSystem ? snapshot.family(family) : nullptr;
        auto size = face_size;
        auto palette = palette_for_family(family);
        size.palette = &palette;

        // A width range or an oblique range can also contain the requested value.
        if (author_family && !author_family->has_width_ranges && (slope == 1 || !author_family->has_oblique_faces)) {
            MatchingFontCandidate exact {
                .key = {
                    .family_name = family,
                    .weight = { weight, weight },
                    .slope = slope,
                    .width = { font_width.value(), font_width.value() },
                },
            };
            if (auto found_font = exact.font_with_point_size(snapshot, size, variation, shape_features, synthesis_request))
                return found_font;
        }

#ifdef AK_OS_MACOS
        // Layout tests render system-ui with the test font, as every other platform does, so their dumps match.
        if (auto system_ui_font_kind = macos_system_ui_font_kind_from_family_name(family); system_ui_font_kind.has_value() && !Platform::FontPlugin::the().is_layout_test_mode()) {
            if (author_family) {
                if (auto author_font = font_matching_algorithm(snapshot, family, author_family, weight, font_width, slope, key.font_oblique_angle, oblique_only, size, variation, shape_features, synthesis_request, FontFamilySource::AuthorOnly))
                    return author_font;
            }
            if (auto system_font = find_macos_system_ui_font(system_ui_font_kind.value(), family))
                return system_font;
        }
#endif

        if (auto found_font = font_matching_algorithm(snapshot, family, author_family, weight, font_width, slope, key.font_oblique_angle, oblique_only, size, variation, shape_features, synthesis_request, source); found_font && !found_font->is_empty())
            return found_font;

        return {};
    };

    auto find_generic_font = [&](GenericFontFamily family) -> RefPtr<Gfx::FontCascadeListBuilder> {
        auto font_id = to_keyword(family);
#ifdef AK_OS_MACOS
        if (!Platform::FontPlugin::the().is_layout_test_mode()) {
            if (auto name = macos_generic_font_name(font_id, key.generic_font_language); name.has_value()) {
                if (auto font = find_font(*name, FontFamilySource::SystemOnly))
                    return font;
            }
            auto family_name = utf16_fly_string_from_keyword(font_id);
            if (auto kind = macos_system_ui_font_kind_from_family_name(family_name); kind.has_value()) {
                if (auto system_font = find_macos_system_ui_font(*kind, family_name))
                    return system_font;
            }
        }
#endif

        Platform::GenericFont generic_font {};
        switch (font_id) {
        case Keyword::Monospace:
            generic_font = Platform::GenericFont::Monospace;
            break;
        case Keyword::UiMonospace:
            generic_font = Platform::GenericFont::UiMonospace;
            break;
        case Keyword::Serif:
            generic_font = Platform::GenericFont::Serif;
            break;
        case Keyword::Fantasy:
            generic_font = Platform::GenericFont::Fantasy;
            break;
        case Keyword::Math:
            generic_font = Platform::GenericFont::Math;
            break;
        case Keyword::SansSerif:
            generic_font = Platform::GenericFont::SansSerif;
            break;
        case Keyword::UiSerif:
            generic_font = Platform::GenericFont::UiSerif;
            break;
        case Keyword::UiRounded:
            generic_font = Platform::GenericFont::UiRounded;
            break;
        case Keyword::SystemUi:
        case Keyword::UiSansSerif:
            generic_font = Platform::GenericFont::UiSansSerif;
            break;
        case Keyword::Cursive:
            generic_font = Platform::GenericFont::Cursive;
            break;
        default:
            return {};
        }
        // A generic family names one of the platform's fonts, which a page's @font-face rule of the same family name
        // doesn't replace.
        return find_font(Platform::FontPlugin::the().generic_font_name(generic_font), FontFamilySource::SystemOnly);
    };

    auto font_list = Gfx::FontCascadeListBuilder::create();

    using FamilyKind = Gfx::FontCascadeListBuilder::FamilyKind;
    for (auto const& family : font_families) {
        auto other_font_list = with_font_size_adjust([&] {
            if (family.has<GenericFontFamily>())
                return find_generic_font(family.get<GenericFontFamily>());
            return find_font(family.get<ComputedFontFamilyName>().name);
        });

        if (other_font_list)
            font_list->extend(move(*other_font_list), family.has<GenericFontFamily>() ? FamilyKind::Generic : FamilyKind::Named);
    }

    // NB: @font-feature-values can't apply to the default font since it's not loaded from CSS
    auto find_default_font = [&] -> NonnullRefPtr<Gfx::Font> {
        auto font = Platform::FontPlugin::the().default_font(face_size.points, variation, shape_features_for(key, nullptr).features);
        return font->with_small_caps_synthesis_allowed(synthesis_request.allows_small_caps);
    };
    auto default_font = find_default_font();
    if (auto adjusted_font_size = adjusted_font_size_for(*default_font); adjusted_font_size.has_value()) {
        select_fonts_at(*adjusted_font_size);
        default_font = find_default_font();
        select_fonts_at(font_size);
    }
    if (font_list->is_empty()) {
        // NB: When no family in the list matches, use the same generic family as the initial value of font-family.
        if (auto fallback_font_list = with_font_size_adjust([&] { return find_generic_font(GenericFontFamily::Serif); }))
            font_list->extend(move(*fallback_font_list), FamilyKind::Generic);
    }
    if (font_list->is_empty()) {
        // This is needed to make sure we check default font before reaching to emojis.
        font_list->add(*default_font);
    }

    // The default font is already included in the font list, but we explicitly set it
    // as the last-resort font. This ensures that if none of the specified fonts contain
    // the requested code point, there is still a font available to provide a fallback glyph.
    font_list->set_last_resort_font(*default_font);

    if (Platform::FontPlugin::the().is_layout_test_mode()) {
        for (auto font_name : Platform::FontPlugin::the().symbol_font_names()) {
            if (auto other_font_list = with_font_size_adjust([&] { return find_font(font_name); }))
                font_list->extend_fallback(*other_font_list);
        }
    } else {
        // NB: The system fallback is asked for the style the cascade requests, not that of whichever font comes first,
        //     so a face finishing its load leaves it as it was.
        // FIXME: Normalize the size of each system fallback font by font-size-adjust as well, rather than giving it
        //        the requested size.
        Gfx::FontCascadeListBuilder::SystemFallbackRequest request {
            .point_size = face_size.points,
            .weight = static_cast<u16>(clamp(weight, 1, 1000)),
            .width = static_cast<u16>(font_width_bucket_from_percentage(font_width.value())),
            .slope = static_cast<u8>(slope),
            .shape_features = shape_features_for(key, nullptr).features,
            .variations = move(variation),
            .oblique_angle = synthesis_request.oblique_angle,
            .allows_weight_synthesis = synthesis_request.allows_weight,
            .allows_style_synthesis = synthesis_request.allows_style,
            .allows_small_caps_synthesis = synthesis_request.allows_small_caps,
        };
        font_list->set_system_fallback_request(move(request));
    }

    return font_list->build();
}

Vector<ComputedFontFamily> computed_font_families_from_style_value(StyleValue const& font_family)
{
    Vector<ComputedFontFamily> font_families;
    auto const& values = font_family.as_value_list().values();
    font_families.ensure_capacity(values.size());
    for (auto const& value : values) {
        if (value->is_keyword()) {
            auto generic_family = keyword_to_generic_font_family(value->to_keyword());
            VERIFY(generic_family.has_value());
            font_families.unchecked_append(generic_family.release_value());
        } else {
            font_families.unchecked_append(ComputedFontFamilyName {
                .name = string_from_style_value(value),
                .syntax = value->is_string() ? ComputedFontFamilySyntax::String : ComputedFontFamilySyntax::CustomIdent,
            });
        }
    }
    return font_families;
}

static bool has_palette_mix(ComputedFontCacheKey const& key)
{
    auto const& palette = key.feature_values[to_underlying(FontResolutionFeatureInput::FontPalette)];
    return palette && palette->is_palette_mix();
}

NonnullRefPtr<Gfx::FontCascadeList const> FontCascadeMemo::resolve(FontFaceSnapshot const& snapshot, ComputedFontCacheKey const& key, FontFeatureValuesProvider const& font_feature_values_for_family) const
{
    Vector<NonnullRefPtr<Gfx::FontCascadeList const>> evicted;
    MutexLocker locker(m_mutex);
    // A style update that flew resolves against the snapshot it was sealed with, which a change to the
    // @font-face table beside it leaves older than the memo. Where the memo keeps a cascade that answers for that
    // table as well, it is the answer; any other answer is the transaction's own, and stays out of the memo.
    if (snapshot.generation() < m_generation) {
        if (auto font_list = cascade_resolved_by(snapshot.generation(), key))
            return font_list.release_nonnull();
        auto font_list = resolve_font_cascade(snapshot, key, font_feature_values_for_family);
        m_resolutions_against_older_tables.append({ key, font_list });
        return font_list;
    }
    return resolve_into_memo(snapshot, key, font_feature_values_for_family, evicted);
}

NonnullRefPtr<Gfx::FontCascadeList const> FontCascadeMemo::resolve_for_fork(FontFaceSnapshot const& snapshot, ComputedFontCacheKey const& key, FontFeatureValuesProvider const& font_feature_values_for_family) const
{
    Vector<NonnullRefPtr<Gfx::FontCascadeList const>> evicted;
    MutexLocker locker(m_mutex);
    if (snapshot.generation() < m_generation) {
        if (auto font_list = cascade_resolved_by(snapshot.generation(), key))
            return font_list.release_nonnull();
        return resolve_font_cascade(snapshot, key, font_feature_values_for_family);
    }
    return resolve_into_memo(snapshot, key, font_feature_values_for_family, evicted);
}

NonnullRefPtr<Gfx::FontCascadeList const> FontCascadeMemo::resolve_into_memo(FontFaceSnapshot const& snapshot, ComputedFontCacheKey const& key, FontFeatureValuesProvider const& font_feature_values_for_family, Vector<NonnullRefPtr<Gfx::FontCascadeList const>>& evicted) const
{
    VERIFY(snapshot.generation() >= m_generation);
    m_generation = snapshot.generation();
    // Retain cascades in use so font-face changes still invalidate their users.
    auto const inserts_palette_mix = has_palette_mix(key) && !m_cascades.contains(key);
    if (inserts_palette_mix && m_palette_mix_count + 1 >= m_palette_mix_sweep_threshold) {
        m_cascades.remove_all_matching([&](auto const& cached_key, auto const& cascade) {
            if (!has_palette_mix(cached_key) || !cascade.font_list->has_one_ref())
                return false;
            evicted.append(cascade.font_list);
            --m_palette_mix_count;
            return true;
        });
        m_palette_mix_sweep_threshold = max<size_t>(64, 2 * m_palette_mix_count);
    }
    auto const& cascade = m_cascades.ensure(key, [&] {
        return MemoizedCascade { resolve_font_cascade(snapshot, key, font_feature_values_for_family), m_generation };
    });
    if (inserts_palette_mix)
        ++m_palette_mix_count;
    return cascade.font_list;
}

RefPtr<Gfx::FontCascadeList const> FontCascadeMemo::cascade_resolved_by(u64 generation, ComputedFontCacheKey const& key) const
{
    // NB: Each change to the @font-face table since a cascade was resolved forgot it unless it resolves the same under
    //     the changed table, so a cascade the memo keeps answers for every table from the one it was resolved against
    //     on. A transaction that flew, or a fork of the render state, then names the same cascade as the memo.
    auto it = m_cascades.find(key);
    if (it == m_cascades.end() || it->value.resolved_at_generation > generation)
        return {};
    return it->value.font_list;
}

void FontCascadeMemo::forget_matching(u64 environment_generation, Function<bool(ComputedFontCacheKey const&, NonnullRefPtr<Gfx::FontCascadeList const> const&)> const& predicate)
{
    // NB: The memo may hold the last reference to a cascade it forgets, whose destructor runs outside the lock.
    Vector<NonnullRefPtr<Gfx::FontCascadeList const>> forgotten;
    MutexLocker locker(m_mutex);
    VERIFY(environment_generation > m_generation);
    m_generation = environment_generation;
    m_cascades.remove_all_matching([&](auto const& key, auto const& cascade) {
        if (!predicate(key, cascade.font_list))
            return false;
        forgotten.append(cascade.font_list);
        if (has_palette_mix(key))
            --m_palette_mix_count;
        return true;
    });
}

Vector<FontCascadeMemo::ResolutionAgainstOlderTable> FontCascadeMemo::take_resolutions_against_older_tables() const
{
    MutexLocker locker(m_mutex);
    return exchange(m_resolutions_against_older_tables, {});
}

bool FontCascadeMemo::adopt_resolution_against_older_table(FontFaceSnapshot const& snapshot, ResolutionAgainstOlderTable const& resolution, FontFeatureValuesProvider const& font_feature_values_for_family) const
{
    MutexLocker locker(m_mutex);
    VERIFY(snapshot.generation() >= m_generation);
    if (auto it = m_cascades.find(resolution.key); it != m_cascades.end())
        return it->value.font_list.ptr() == resolution.font_list.ptr();
    // NB: No element holds a cascade of the memo for the request yet, so the one the transaction resolved, where it
    //     answers the same under the newest table, is the memo's answer from here on, and the elements holding it keep
    //     it.
    m_generation = snapshot.generation();
    auto font_list = resolve_font_cascade(snapshot, resolution.key, font_feature_values_for_family);
    auto adopted = font_list->equals(*resolution.font_list);
    m_cascades.set(resolution.key, MemoizedCascade { adopted ? resolution.font_list : move(font_list), m_generation });
    if (has_palette_mix(resolution.key))
        ++m_palette_mix_count;
    return adopted;
}

}

namespace Web::CSS {

enum class ResolvedFor : u8 {
    Engine,
    Fork,
};

static StyleEngineFFI::FfiResolvedFont resolve_font_for_style_engine(void const* memo, void const* snapshot, StyleEngineFFI::FfiFontResolutionRequest request, ResolvedFor resolved_for)
{
    auto value_of = [](StyleEngineFFI::FfiHostHandle handle) {
        return StyleValue::adopt_rust_style_value_data(StyleValueFFI::rust_style_value_retain(reinterpret_cast<StyleValueFFI::StyleValueData const*>(handle)));
    };
    auto font_family = value_of(request.font_family);
    ComputedFontCacheKey key {
        .font_families = computed_font_families_from_style_value(*font_family),
        .font_optical_sizing = static_cast<FontOpticalSizing>(request.font_optical_sizing),
        .generic_font_language = request.generic_font_language,
        .font_size = CSSPixels::from_raw(request.font_size_raw),
        .font_slope = request.font_slope,
        .font_weight = request.font_weight,
        .font_width = Percentage(request.font_width),
        .feature_values = {},
        .font_feature_values_scope = TreeScopeID { request.font_feature_values_scope },
        .font_oblique_angle = request.font_oblique_angle,
        .font_synthesis = request.font_synthesis,
        .is_font_size_adjust_probe = request.font_size_adjust == StyleEngineFFI::FontSizeAdjustKind::FromFont,
    };
    if (request.font_size_adjust == StyleEngineFFI::FontSizeAdjustKind::Number)
        key.font_size_adjust = FontSizeAdjust { static_cast<FontSizeAdjustMetric>(request.font_size_adjust_metric), request.font_size_adjust_value };
    // The engine names a value for each feature input whose property does not have its initial value.
    for (size_t index = 0; index < key.feature_values.size(); ++index) {
        if (auto handle = request.font_feature_values[index])
            key.feature_values[index] = value_of(handle);
    }
    auto const& font_faces = *static_cast<FontFaceSnapshot const*>(snapshot);
    auto const& cascade_memo = *static_cast<FontCascadeMemo const*>(memo);
    FontFeatureValuesProvider font_feature_values_for_family = [&](Utf16FlyString const& family) -> FontFeatureValues const& { return font_faces.font_feature_values(key.font_feature_values_scope, family); };
    auto resolve = [&] {
        return resolved_for == ResolvedFor::Fork
            ? cascade_memo.resolve_for_fork(font_faces, key, font_feature_values_for_family)
            : cascade_memo.resolve(font_faces, key, font_feature_values_for_family);
    };
    auto font_list = resolve();
    double font_size_adjust_from_font = 0;
    if (request.font_size_adjust == StyleEngineFFI::FontSizeAdjustKind::FromFont) {
        // https://drafts.csswg.org/css-fonts-5/#valdef-font-size-adjust-from-font
        // Computes to the <number> corresponding to the specified metric of the first available font, if it exists.
        // Otherwise, the same as none.
        // NB: The element's other fonts are then sized by that number.
        auto metric = static_cast<FontSizeAdjustMetric>(request.font_size_adjust_metric);
        font_size_adjust_from_font = font_size_adjust_aspect_value(font_list->first_available_font(), metric);
        if (font_size_adjust_from_font > 0)
            key.font_size_adjust = FontSizeAdjust { metric, font_size_adjust_from_font };
        key.is_font_size_adjust_probe = false;
        font_list = resolve();
    }
    // The metric probe must not load a face: the first available font answers without one.
    auto const& first_available_font = font_list->first_available_font();
    auto const metrics = first_available_font.pixel_metrics();
    // NB: The engine takes over a reference to the cascade, which its resolver cache holds for as long as it answers
    //     with the cascade.
    font_list->ref();
    return {
        // Handles, not pointers: the engine names these host objects and hands them back here.
        .first_available_font = reinterpret_cast<StyleEngineFFI::FfiHostHandle>(&first_available_font),
        .font_cascade_list = reinterpret_cast<StyleEngineFFI::FfiHostHandle>(font_list.ptr()),
        .ascent = metrics.ascent,
        .descent = metrics.descent,
        .line_gap = metrics.line_gap,
        .x_height = metrics.x_height,
        .cap_height = metrics.cap_height,
        .zero_advance = metrics.advance_of_ascii_zero,
        .font_size_adjust_from_font = font_size_adjust_from_font,
    };
}

}

// The style engine resolves a font through this, with nothing but the table and memo it was given and the request: the
// request's family is an opaque handle the engine holds, which becomes a value again here. It takes over a reference
// to the cascade.
extern "C" Web::CSS::StyleEngineFFI::FfiResolvedFont web_css_resolve_font(void const* memo, void const* snapshot, Web::CSS::StyleEngineFFI::FfiFontResolutionRequest request)
{
    return Web::CSS::resolve_font_for_style_engine(memo, snapshot, request, Web::CSS::ResolvedFor::Engine);
}

// A fork of the render state resolves a font through this, as the engine does, taking over a reference to the cascade.
extern "C" WEB_API Web::CSS::StyleEngineFFI::FfiResolvedFont web_css_resolve_font_for_fork(void const* memo, void const* snapshot, Web::CSS::StyleEngineFFI::FfiFontResolutionRequest request);

extern "C" Web::CSS::StyleEngineFFI::FfiResolvedFont web_css_resolve_font_for_fork(void const* memo, void const* snapshot, Web::CSS::StyleEngineFFI::FfiFontResolutionRequest request)
{
    return Web::CSS::resolve_font_for_style_engine(memo, snapshot, request, Web::CSS::ResolvedFor::Fork);
}

// A fork of the render state takes its own reference to the font objects the style engine holds.
extern "C" WEB_API void web_css_font_face_snapshot_reference(void const*);
extern "C" WEB_API void web_css_font_cascade_memo_reference(void const*);

extern "C" void web_css_font_face_snapshot_reference(void const* snapshot)
{
    static_cast<Web::CSS::FontFaceSnapshot const*>(snapshot)->ref();
}

extern "C" void web_css_font_cascade_memo_reference(void const* memo)
{
    static_cast<Web::CSS::FontCascadeMemo const*>(memo)->ref();
}

extern "C" void web_css_font_face_snapshot_unreference(void const* snapshot)
{
    static_cast<Web::CSS::FontFaceSnapshot const*>(snapshot)->unref();
}

extern "C" void web_css_font_cascade_memo_unreference(void const* memo)
{
    static_cast<Web::CSS::FontCascadeMemo const*>(memo)->unref();
}
