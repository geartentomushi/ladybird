/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Array.h>
#include <AK/MemoryStream.h>
#include <AK/Queue.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/DecodedImageFrame.h>
#include <LibGfx/ShareableBitmap.h>
#include <LibGfx/Size.h>
#include <LibIPC/Attachment.h>
#include <LibIPC/Decoder.h>
#include <LibIPC/Encoder.h>
#include <LibIPC/File.h>
#include <LibIPC/Message.h>
#include <LibTest/TestCase.h>

namespace Gfx {

extern "C" void* ladybird_gfx_decoded_image_frame_alpha_row_index_cache(void const*, void* (*)(), void (*)(void*), size_t (*)(void const*));

}

static ErrorOr<Gfx::ShareableBitmap> decode_shareable_bitmap(Gfx::BitmapFormat format, Gfx::IntSize size, size_t buffer_size)
{
    auto buffer = MUST(Core::AnonymousBuffer::create_with_size(buffer_size));

    IPC::MessageBuffer message_buffer;
    IPC::Encoder encoder { message_buffer };
    MUST(encoder.encode(true));
    MUST(encoder.encode(IPC::File::adopt_handle(MUST(buffer.handle().duplicate()))));
    MUST(encoder.encode(size));
    MUST(encoder.encode(static_cast<u32>(format)));
    MUST(encoder.encode(static_cast<u32>(Gfx::AlphaType::Premultiplied)));

    auto data = message_buffer.take_data();
    FixedMemoryStream stream { data.span() };

    Queue<IPC::Attachment> attachments;
    for (auto& attachment : message_buffer.take_attachments())
        attachments.enqueue(move(attachment));

    IPC::Decoder decoder { stream, attachments };
    return IPC::decode<Gfx::ShareableBitmap>(decoder);
}

TEST_CASE(decode_rejects_invalid_bitmap_format)
{
    // A ShareableBitmap whose format field is BitmapFormat::Invalid must be rejected at the IPC boundary. Accepting it
    // previously reached minimum_pitch(), which has no case for Invalid and trips an assert — an IPC-reachable crash.
    auto result = decode_shareable_bitmap(Gfx::BitmapFormat::Invalid, Gfx::IntSize { 16, 16 }, 1024);
    EXPECT(result.is_error());
}

TEST_CASE(decode_accepts_valid_bitmap_format)
{
    auto required = Gfx::Bitmap::size_in_bytes(Gfx::Bitmap::minimum_pitch(16, Gfx::BitmapFormat::BGRA8888), 16);
    auto result = decode_shareable_bitmap(Gfx::BitmapFormat::BGRA8888, Gfx::IntSize { 16, 16 }, required);
    EXPECT(!result.is_error());
}

TEST_CASE(decode_rejects_empty_bitmap_size)
{
    auto result = decode_shareable_bitmap(Gfx::BitmapFormat::BGRA8888, Gfx::IntSize {}, 1);
    EXPECT(result.is_error());
}

TEST_CASE(decode_rejects_overflowing_bitmap_size)
{
    auto result = decode_shareable_bitmap(Gfx::BitmapFormat::BGRA8888, Gfx::IntSize { 65535, 65535 }, 1);
    EXPECT(result.is_error());
}

TEST_CASE(decode_rejects_undersized_buffer)
{
    // NB: Some hosts round the shared memory object's size up to a page, even when only one byte was requested.
    auto result = decode_shareable_bitmap(Gfx::BitmapFormat::BGRA8888, Gfx::IntSize { 1, static_cast<int>(PAGE_SIZE / sizeof(u32) + 1) }, 1);
    EXPECT(result.is_error());
}

TEST_CASE(shareable_bitmap_preserves_padded_scanlines)
{
    Array<u32, 6> pixels { 0xffff0000, 0xff00ff00, 0, 0xff0000ff, 0xffffffff, 0 };
    auto bitmap = MUST(Gfx::Bitmap::create_wrapper(Gfx::BitmapFormat::BGRA8888, Gfx::AlphaType::Premultiplied, { 2, 2 }, 3 * sizeof(u32), pixels.data()));
    auto shared_bitmap = MUST(bitmap->to_bitmap_backed_by_anonymous_buffer());
    EXPECT_EQ(shared_bitmap->get_pixel(0, 0), Gfx::Color::Red);
    EXPECT_EQ(shared_bitmap->get_pixel(1, 0), Gfx::Color::Green);
    EXPECT_EQ(shared_bitmap->get_pixel(0, 1), Gfx::Color::Blue);
    EXPECT_EQ(shared_bitmap->get_pixel(1, 1), Gfx::Color::White);
}

TEST_CASE(decoded_frame_copies_share_the_transposed_alpha_plane)
{
    auto bitmap = MUST(Gfx::Bitmap::create(Gfx::BitmapFormat::BGRA8888, Gfx::AlphaType::Premultiplied, { 3, 2 }));
    bitmap->set_pixel(0, 0, Gfx::Color(0, 0, 0, 11));
    bitmap->set_pixel(0, 1, Gfx::Color(0, 0, 0, 12));
    bitmap->set_pixel(1, 0, Gfx::Color(0, 0, 0, 21));
    bitmap->set_pixel(1, 1, Gfx::Color(0, 0, 0, 22));
    bitmap->set_pixel(2, 0, Gfx::Color(0, 0, 0, 31));
    bitmap->set_pixel(2, 1, Gfx::Color(0, 0, 0, 32));
    auto frame = MUST(Gfx::DecodedImageFrame::create(*bitmap));
    auto copy = frame;
    EXPECT_EQ(frame.transposed_alpha_size_in_bytes(), 0u);
    static unsigned notifications = 0;
    Gfx::DecodedImageFrame::set_alpha_storage_creation_observer([] { ++notifications; });
    auto alpha = frame.transposed_alpha();
    EXPECT_EQ(notifications, 1u);
    Array<u8, 6> expected { 11, 12, 21, 22, 31, 32 };
    EXPECT_EQ(alpha.size(), expected.size());
    for (size_t i = 0; i < expected.size(); ++i)
        EXPECT_EQ(alpha[i], expected[i]);
    EXPECT_EQ(alpha.data(), copy.transposed_alpha().data());
    EXPECT_EQ(copy.transposed_alpha_size_in_bytes(), expected.size());
    EXPECT_EQ(notifications, 1u);
    Gfx::DecodedImageFrame::set_alpha_storage_creation_observer(nullptr);
}

TEST_CASE(decoded_frame_copies_report_live_alpha_row_index_bytes)
{
    auto bitmap = MUST(Gfx::Bitmap::create(Gfx::BitmapFormat::BGRA8888, Gfx::AlphaType::Premultiplied, { 3, 2 }));
    auto frame = MUST(Gfx::DecodedImageFrame::create(*bitmap));
    auto copy = frame;
    EXPECT_EQ(frame.alpha_row_index_size_in_bytes(), 0u);
    EXPECT_EQ(copy.alpha_row_index_size_in_bytes(), 0u);

    auto create = []() -> void* { return new size_t(0); };
    auto destroy = [](void* data) { delete static_cast<size_t*>(data); };
    auto size = [](void const* data) { return *static_cast<size_t const*>(data); };
    auto* bytes = static_cast<size_t*>(Gfx::ladybird_gfx_decoded_image_frame_alpha_row_index_cache(&frame, create, destroy, size));
    auto const empty_cache_size = frame.alpha_row_index_size_in_bytes();
    EXPECT_EQ(copy.alpha_row_index_size_in_bytes(), empty_cache_size);
    EXPECT_EQ(Gfx::ladybird_gfx_decoded_image_frame_alpha_row_index_cache(&copy, create, destroy, size), bytes);

    *bytes = 4096;
    EXPECT_EQ(frame.alpha_row_index_size_in_bytes(), empty_cache_size + 4096);
    EXPECT_EQ(copy.alpha_row_index_size_in_bytes(), empty_cache_size + 4096);
    *bytes = 0;
    EXPECT_EQ(copy.alpha_row_index_size_in_bytes(), empty_cache_size);
}
