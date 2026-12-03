/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibTest/TestCase.h>
#include <LibWeb/CSS/FontComputer.h>

TEST_CASE(single_width_hash_includes_fractional_part)
{
    Web::CSS::FontWidthRange integral { 100, 100 };
    Web::CSS::FontWidthRange narrower { 100.25, 100.25 };
    Web::CSS::FontWidthRange wider { 100.5, 100.5 };

    EXPECT_EQ(integral.hash(), 100u);
    EXPECT_NE(narrower.hash(), integral.hash());
    EXPECT_NE(narrower.hash(), wider.hash());
}
