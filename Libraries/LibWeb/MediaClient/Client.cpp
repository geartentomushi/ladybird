/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/ByteString.h>
#include <AK/NeverDestroyed.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibGfx/Bitmap.h>
#include <LibIPC/Connection.h>
#include <LibIPC/TransportHandleFFI.h>
#include <LibWeb/MediaClient/Client.h>
#include <LibWeb/MediaClient/RemotePlaybackManager.h>
#include <LibWeb/MediaClient/Track.h>

namespace MediaClient {

// A connection serves the thread that made it, so each agent has one of its own.
static thread_local NeverDestroyed<Client::TransportFactory> s_transport_factory;

void Client::set_transport_factory(TransportFactory factory)
{
    *s_transport_factory = move(factory);
    if (!*s_transport_factory)
        RustFFI::media_client_forget_client_of_this_thread();
}

static ErrorOr<void> hand_media_server_transport_to_rust(Function<void(LadybirdIPCTransportHandle)> const& hand_over)
{
    if (!*s_transport_factory)
        return Error::from_string_literal("No media server transport factory is installed");
    auto handle = TRY((*s_transport_factory)());
    return handle.hand_over_to_rust(hand_over);
}

void RustFFI::media_client_request_media_server_transport(void* receiver, void (*receive)(void* receiver, LadybirdIPCTransportHandle handle), void (*fail)(void* receiver, ReadonlyBytes error))
{
    auto result = hand_media_server_transport_to_rust([&](LadybirdIPCTransportHandle handle) {
        receive(receiver, handle);
    });
    if (result.is_error()) {
        auto description = ByteString::formatted("{}", result.error());
        fail(receiver, description.bytes());
    }
}

RustFFI::CancellableWaitStart RustFFI::media_client_begin_cancellable_wait(void* context, void (*cancel)(void* context))
{
    switch (IPC::SyncRequestCanceller::begin_wait_on_this_thread(context, cancel)) {
    case IPC::SyncRequestCanceller::WaitStart::NoCancellerInstalled:
        return RustFFI::CancellableWaitStart::NoCancellerInstalled;
    case IPC::SyncRequestCanceller::WaitStart::MayWait:
        return RustFFI::CancellableWaitStart::MayWait;
    case IPC::SyncRequestCanceller::WaitStart::AlreadyCancelled:
        return RustFFI::CancellableWaitStart::AlreadyCancelled;
    }
    VERIFY_NOT_REACHED();
}

void RustFFI::media_client_end_cancellable_wait()
{
    IPC::SyncRequestCanceller::end_wait_on_this_thread();
}

ErrorOr<NonnullRefPtr<Client>, ByteString> Client::acquire()
{
    ByteString error;
    auto const* client = RustFFI::media_client_acquire(&error, [](void* error_sink, ReadonlyBytes description) {
        *static_cast<ByteString*>(error_sink) = ByteString(description);
    });
    if (!client)
        return error;
    return adopt_ref(*new Client(client));
}

Client::Client(RustFFI::Client const* client)
    : m_client(client)
{
}

Client::~Client()
{
    RustFFI::media_client_release(m_client);
}

u64 Client::generation() const
{
    return RustFFI::media_client_generation(m_client);
}

void Client::shutdown()
{
    RustFFI::media_client_shutdown(m_client);
}

RustFFI::MediaSupport Client::query_file_media_support(StringView type, StringView subtype, Optional<StringView> codecs_parameter)
{
    return RustFFI::media_client_query_file_media_support(m_client, type.bytes(), subtype.bytes(), codecs_parameter.has_value(), codecs_parameter.value_or({}).bytes());
}

Optional<Vector<DemuxedVideoFrame>> Client::demux_video_frames(ReadonlyBytes media)
{
    Vector<DemuxedVideoFrame> frames;
    auto demuxed = RustFFI::media_client_demux_video_frames(m_client, media, &frames, [](void* frames, u8 codec_id, bool is_keyframe, AK::SharedMemoryCodec<AK::Duration>::Representation duration, ReadonlyBytes data) {
        static_cast<Vector<DemuxedVideoFrame>*>(frames)->append(DemuxedVideoFrame { static_cast<Media::CodecID>(codec_id), is_keyframe, duration_from_ffi(duration), MUST(FixedArray<u8>::create(data)) });
    });
    if (!demuxed)
        return {};
    return frames;
}

void Client::request_webcodecs_support(StringView codec, Function<void(bool)> callback)
{
    RustFFI::media_client_request_webcodecs_support(
        m_client, codec.bytes(), new Function<void(bool)>(move(callback)),
        [](void* callback, bool supported) { (*static_cast<Function<void(bool)>*>(callback))(supported); },
        [](void* callback) { delete static_cast<Function<void(bool)>*>(callback); });
}

u64 Client::create_webcodecs_video_decoder(StringView codec, ReadonlyBytes description, WebCodecsVideoDecoderCallbacks callbacks)
{
    RustFFI::FfiWebCodecsVideoDecoderCallbacks ffi_callbacks {
        .context = new WebCodecsVideoDecoderCallbacks(move(callbacks)),
        .frame = [](void* context, i64 timestamp, bool has_duration, u64 duration, size_t raw_handle, i32 width, i32 height, u32 format, u32 alpha_type) {
            auto& callbacks = *static_cast<WebCodecsVideoDecoderCallbacks*>(context);
#ifdef AK_OS_WINDOWS
            auto handle = Core::Handle::adopt(reinterpret_cast<void*>(raw_handle));
#else
            auto handle = Core::Handle::adopt(static_cast<int>(raw_handle));
#endif
            auto bitmap = [&]() -> ErrorOr<NonnullRefPtr<Gfx::Bitmap>> {
                Gfx::IntSize size { width, height };
                if (size.is_empty() || !Gfx::is_valid_bitmap_format(format) || !Gfx::is_valid_alpha_type(alpha_type))
                    return Error::from_string_literal("Invalid WebCodecs bitmap metadata");
                auto bitmap_format = static_cast<Gfx::BitmapFormat>(format);
                if (Gfx::Bitmap::size_would_overflow(bitmap_format, size))
                    return Error::from_string_literal("Invalid WebCodecs bitmap dimensions");
                auto buffer = TRY(Core::AnonymousBuffer::create_from_handle(move(handle), Gfx::Bitmap::size_in_bytes(Gfx::Bitmap::minimum_pitch(width, bitmap_format), height)));
                TRY(buffer.validate_backing_size());
                return Gfx::Bitmap::create_with_anonymous_buffer(bitmap_format, static_cast<Gfx::AlphaType>(alpha_type), move(buffer), size);
            }();
            if (bitmap.is_error()) {
                callbacks.on_error({ DecoderErrorCategory::Corrupted, "Invalid WebCodecs bitmap" });
                return;
            }
            callbacks.on_frame(timestamp, has_duration ? Optional<u64> { duration } : Optional<u64> {}, bitmap.release_value()); },
        .flushed = [](void* context, u64 id) { static_cast<WebCodecsVideoDecoderCallbacks*>(context)->on_flushed(id); },
        .failed = [](void* context, RustFFI::FfiDecoderError error) { static_cast<WebCodecsVideoDecoderCallbacks*>(context)->on_error(DecoderError::from_ffi(error)); },
        .chunk_dequeued = [](void* context) { static_cast<WebCodecsVideoDecoderCallbacks*>(context)->on_chunk_dequeued(); },
        .destroy = [](void* context) { delete static_cast<WebCodecsVideoDecoderCallbacks*>(context); },
    };
    return RustFFI::media_client_create_webcodecs_video_decoder(m_client, codec.bytes(), description, &ffi_callbacks);
}

size_t Client::webcodecs_video_decoder_count() const
{
    return RustFFI::media_client_webcodecs_video_decoder_count(m_client);
}

void Client::webcodecs_video_decoder_decode(u64 decoder_id, bool is_key, i64 timestamp, Optional<u64> duration, ReadonlyBytes data)
{
    RustFFI::media_client_webcodecs_video_decoder_decode(m_client, decoder_id, is_key, timestamp, duration.has_value(), duration.value_or(0), data);
}

void Client::webcodecs_video_decoder_flush(u64 decoder_id, u64 flush_id)
{
    RustFFI::media_client_webcodecs_video_decoder_flush(m_client, decoder_id, flush_id);
}

void Client::destroy_webcodecs_video_decoder(u64 decoder_id)
{
    RustFFI::media_client_destroy_webcodecs_video_decoder(m_client, decoder_id);
}

}
