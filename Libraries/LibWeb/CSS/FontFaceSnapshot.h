/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/AtomicRefCounted.h>
#include <AK/HashMap.h>
#include <AK/Mutex.h>
#include <AK/NeverDestroyed.h>
#include <AK/Vector.h>
#include <LibGfx/Font/Font.h>
#include <LibGfx/Font/Typeface.h>
#include <LibGfx/Font/UnicodeRange.h>
#include <LibGfx/FontCascadeList.h>
#include <LibWeb/CSS/FontComputer.h>

namespace Web::CSS {

// The typeface a face renders with, which the face publishes on the document thread as it loads or its font-display
// period fails, and which a cascade with the face pending reads on whichever thread it is laid out: the face itself is
// the document thread's alone.
class FontFaceRenderingTypeface final : public AtomicRefCounted<FontFaceRenderingTypeface> {
public:
    static NonnullRefPtr<FontFaceRenderingTypeface> create() { return adopt_ref(*new FontFaceRenderingTypeface); }

    [[nodiscard]] RefPtr<Gfx::Typeface const> get() const
    {
        MutexLocker locker(m_mutex);
        return m_typeface;
    }
    void set(RefPtr<Gfx::Typeface const> typeface)
    {
        MutexLocker locker(m_mutex);
        m_typeface = move(typeface);
    }

private:
    FontFaceRenderingTypeface() = default;

    mutable Mutex m_mutex;
    RefPtr<Gfx::Typeface const> m_typeface;
};

// The document's @font-face table at one font environment generation: what font matching reads of each face, and
// nothing that could reach the face itself. Immutable once built, so resolving a font from it cannot start a load or
// observe a face changing underneath it. The style engine holds a reference beside the document's, and may let go of
// it on whichever thread it runs on.
class FontFaceSnapshot final : public AtomicRefCounted<FontFaceSnapshot> {
public:
    struct Face {
        // The number the document knows the face by, for a resolution that wants it loaded.
        u64 id { 0 };
        // The loaded typeface, or null while the face is pending.
        RefPtr<Gfx::Typeface const> typeface;
        // What a cascade with the face pending renders with once the face has loaded.
        NonnullRefPtr<FontFaceRenderingTypeface const> rendering_typeface;
        // Where a pending face is on its font-display timeline, which a frozen cascade records.
        Gfx::PendingFontState rendering_state { Gfx::PendingFontState::Visible };
        Vector<Gfx::UnicodeRange> unicode_ranges;
        double size_adjust { 1 };
        Gfx::FontMetricsOverrides metrics_overrides;
        Gfx::ShapeFeatures feature_settings;
        Gfx::FontVariationSettings variation_settings;
        bool has_urls { false };
        // Its font-display period failed or its load errored, so it contributes nothing.
        bool is_unusable { false };
        bool has_non_default_unicode_range { false };
        // Its font-weight descriptor is auto, so the weights it renders with are those of its font file.
        bool weight_descriptor_is_auto { true };
        // The widths of its font-width descriptor, unless that's auto.
        Optional<FontWidthRange> width_descriptor;
    };

    // Each key of the table and the faces registered under it, in order.
    using Table = OrderedHashMap<FontFaceKey, Vector<Face>>;

    struct Family {
        Vector<FontFaceKey const*> face_keys;
        bool has_width_ranges { false };
        bool has_oblique_faces { false };
    };

    struct PaletteValues {
        u32 index { 0 };
        Optional<Gfx::Font::PaletteBackground> background;
        Vector<Gfx::FontPaletteOverride> overrides;
    };

    struct PaletteRuleData : public AtomicRefCounted<PaletteRuleData> {
        Utf16FlyString name;
        Vector<Utf16FlyString> families;
        PaletteValues values;
        bool has_calculated_indices { false };
    };

    struct NamedPalette {
        NonnullRefPtr<PaletteRuleData const> data;
        size_t layer_rank { 0 };
    };

    struct PaletteScope {
        TreeScopeID parent {};
        Vector<NamedPalette> palettes;
    };
    using PaletteScopes = HashMap<TreeScopeID, PaletteScope>;

    [[nodiscard]] PaletteScopes const& palette_scopes() const { return m_palettes; }

    static NonnullRefPtr<FontFaceSnapshot> create(u64 generation, Table table, NonnullRefPtr<FontFeatureValuesByScope const> font_feature_values, PaletteScopes palettes = {})
    {
        return adopt_ref(*new FontFaceSnapshot(generation, move(table), move(font_feature_values), move(palettes)));
    }

    [[nodiscard]] u64 generation() const { return m_generation; }

    [[nodiscard]] Family const* family(Utf16FlyString const& name) const
    {
        auto it = m_families.find(name);
        return it == m_families.end() ? nullptr : &it->value;
    }

    [[nodiscard]] Vector<Face> const* faces(FontFaceKey const& key) const
    {
        auto it = m_table.find(key);
        return it == m_table.end() ? nullptr : &it->value;
    }

    // The @font-feature-values an element of a tree scope that declares some, or of the document's, sees for a family,
    // which font-variant-alternates names its features through. They change the generation as faces do.
    [[nodiscard]] FontFeatureValues const& font_feature_values(TreeScopeID tree_scope, Utf16FlyString const& family) const
    {
        static NeverDestroyed<FontFeatureValues const> none;
        auto scope = m_font_feature_values->scopes.find(tree_scope);
        while (scope == m_font_feature_values->scopes.end() && tree_scope != TreeScopeID {}) {
            auto palette_scope = m_palettes.find(tree_scope);
            tree_scope = palette_scope == m_palettes.end() ? TreeScopeID {} : palette_scope->value.parent;
            scope = m_font_feature_values->scopes.find(tree_scope);
        }
        if (scope == m_font_feature_values->scopes.end())
            return *none;
        // NB: Family names match ASCII case-insensitively, so the snapshot keys them in lowercase.
        auto it = scope->value.find(family.to_ascii_lowercase());
        return it == scope->value.end() ? *none : it->value;
    }
    // The shadow tree scopes that declare @font-feature-values of their own.
    [[nodiscard]] ReadonlySpan<TreeScopeID> font_feature_values_shadow_scopes() const { return m_font_values_shadow_scopes; }

    [[nodiscard]] PaletteValues const* font_palette_values(Utf16FlyString const& name, Utf16FlyString const& family, TreeScopeID tree_scope) const
    {
        for (;;) {
            auto scope = m_palettes.find(tree_scope);
            if (scope == m_palettes.end())
                return nullptr;
            NamedPalette const* best = nullptr;
            for (auto const& palette : scope->value.palettes.in_reverse()) {
                if ((!best || palette.layer_rank > best->layer_rank) && palette.data->name == name
                    && any_of(palette.data->families, [&](auto const& candidate) { return candidate.equals_ignoring_ascii_case(family); }))
                    best = &palette;
            }
            if (best || tree_scope == TreeScopeID {})
                return best ? &best->data->values : nullptr;
            tree_scope = scope->value.parent;
        }
    }

private:
    struct FamilyNameTraits : public Traits<Utf16FlyString> {
        static unsigned hash(Utf16FlyString const& name) { return name.ascii_case_insensitive_hash(); }
        static bool equals(Utf16FlyString const& a, Utf16FlyString const& b) { return a.equals_ignoring_ascii_case(b); }
    };

    FontFaceSnapshot(u64 generation, Table table, NonnullRefPtr<FontFeatureValuesByScope const> font_feature_values, PaletteScopes palettes)
        : m_generation(generation)
        , m_table(move(table))
        , m_font_feature_values(move(font_feature_values))
        , m_palettes(move(palettes))
        , m_font_values_shadow_scopes(m_font_feature_values->shadow_scopes)
    {
        for (auto const& [scope, values] : m_palettes) {
            if (scope != TreeScopeID {} && !values.palettes.is_empty() && !m_font_values_shadow_scopes.contains_slow(scope))
                m_font_values_shadow_scopes.append(scope);
        }
        for (auto const& entry : m_table) {
            auto& family = m_families.ensure(entry.key.family_name);
            family.face_keys.append(&entry.key);
            family.has_width_ranges |= entry.key.width.min != entry.key.width.max;
            family.has_oblique_faces |= entry.key.slope == 2;
        }
    }

    u64 m_generation { 0 };
    Table const m_table;
    HashMap<Utf16FlyString, Family, FamilyNameTraits> m_families;
    NonnullRefPtr<FontFeatureValuesByScope const> m_font_feature_values;
    PaletteScopes const m_palettes;
    Vector<TreeScopeID> m_font_values_shadow_scopes;
};

}
