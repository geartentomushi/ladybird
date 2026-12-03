/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibTest/TestCase.h>
#include <LibWeb/CSS/FontFaceSnapshot.h>

TEST_CASE(single_width_hash_includes_fractional_part)
{
    Web::CSS::FontWidthRange integral { 100, 100 };
    Web::CSS::FontWidthRange narrower { 100.25, 100.25 };
    Web::CSS::FontWidthRange wider { 100.5, 100.5 };

    EXPECT_EQ(integral.hash(), 100u);
    EXPECT_NE(narrower.hash(), integral.hash());
    EXPECT_NE(narrower.hash(), wider.hash());
}

TEST_CASE(width_ranges_are_indexed_by_family)
{
    auto fixed_name = Utf16FlyString::from_utf8_without_validation("Fixed Face"sv);
    auto ranged_name = Utf16FlyString::from_utf8_without_validation("Ranged Face"sv);
    auto ranged_variant = Utf16FlyString::from_utf8_without_validation("RANGED FACE"sv);
    Web::CSS::FontFaceSnapshot::Table table;
    table.set({ .family_name = fixed_name, .weight = { 400, 400 }, .width = { 100, 100 } }, {});
    table.set({ .family_name = ranged_name, .weight = { 400, 400 }, .width = { 75, 125 } }, {});
    table.set({ .family_name = ranged_variant, .weight = { 700, 700 }, .width = { 100, 100 } }, {});

    auto snapshot = Web::CSS::FontFaceSnapshot::create(0, move(table), adopt_ref(*new Web::CSS::FontFeatureValuesByScope));
    auto const* fixed = snapshot->family(fixed_name);
    auto const* ranged = snapshot->family(ranged_variant);
    EXPECT(fixed);
    EXPECT(ranged);
    if (!fixed || !ranged)
        return;

    EXPECT(!fixed->has_width_ranges);
    EXPECT_EQ(fixed->face_keys.size(), 1u);
    EXPECT(ranged->has_width_ranges);
    EXPECT_EQ(ranged->face_keys.size(), 2u);
    if (ranged->face_keys.size() == 2u) {
        EXPECT_EQ(ranged->face_keys[0]->width.min, 75.0);
        EXPECT_EQ(ranged->face_keys[1]->width.min, 100.0);
    }
}
