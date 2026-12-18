/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/MemoryStream.h>
#include <AK/NumericLimits.h>
#include <AK/Queue.h>
#include <LibCompositing/DisplayList/DisplayListResources.h>
#include <LibIPC/Attachment.h>
#include <LibIPC/Decoder.h>
#include <LibIPC/Encoder.h>
#include <LibIPC/Message.h>
#include <LibTest/TestCase.h>

using namespace Compositing;

template<typename Encode>
static ErrorOr<DisplayListFontDescription> decode_font_description(Encode encode)
{
    IPC::MessageBuffer message_buffer;
    IPC::Encoder encoder { message_buffer };
    TRY(encode(encoder));
    auto data = message_buffer.take_data();
    FixedMemoryStream stream { data.span() };
    Queue<IPC::Attachment> attachments;
    IPC::Decoder decoder { stream, attachments };
    return IPC::decode<DisplayListFontDescription>(decoder);
}

TEST_CASE(font_palette_overrides_survive_ipc)
{
    DisplayListFontDescription description {};
    description.palette = { 1, { { 0, Gfx::Color::from_rgba(0xff123456) }, { NumericLimits<u16>::max(), Gfx::Color::from_rgba(0xffabcdef) } } };
    auto decoded = MUST(decode_font_description([&](auto& encoder) { return encoder.encode(description); }));
    EXPECT(decoded.palette == description.palette);
}

TEST_CASE(font_metric_overrides_survive_ipc)
{
    DisplayListFontDescription description {};
    description.metrics_overrides = { .ascent = 0.8f, .descent = 0.0f, .line_gap = 0.3f };
    auto decoded = MUST(decode_font_description([&](auto& encoder) { return encoder.encode(description); }));
    EXPECT(decoded.metrics_overrides == description.metrics_overrides);
}

TEST_CASE(font_palette_override_count_cannot_exceed_the_index_space)
{
    auto decoded = decode_font_description([](auto& encoder) -> ErrorOr<void> {
        TRY(encoder.encode(FontResourceId { 1 }));
        TRY(encoder.encode(u64 { 1 }));
        TRY(encoder.encode(12.0f));
        TRY(encoder.encode(Gfx::FontVariationSettings {}));
        TRY(encoder.encode(false));
        TRY(encoder.encode(0.0f));
        TRY(encoder.encode(Optional<float> {}));
        TRY(encoder.encode(Optional<float> {}));
        TRY(encoder.encode(Optional<float> {}));
        TRY(encoder.encode(u16 { 0 }));
        constexpr auto oversized_count = static_cast<size_t>(NumericLimits<u16>::max()) + 1;
        return encoder.encode(oversized_count);
    });
    EXPECT(decoded.is_error());
    if (decoded.is_error())
        EXPECT_EQ(decoded.error().string_literal(), "Invalid font palette override count"sv);
}

TEST_CASE(duplicate_font_palette_override_indices_are_rejected)
{
    DisplayListFontDescription description {};
    description.palette.overrides = { { 3, Gfx::Color::from_rgba(0xff123456) }, { 3, Gfx::Color::from_rgba(0xffabcdef) } };
    auto decoded = decode_font_description([&](auto& encoder) { return encoder.encode(description); });
    EXPECT(decoded.is_error());
    if (decoded.is_error())
        EXPECT_EQ(decoded.error().string_literal(), "Duplicate font palette override index"sv);
}
