/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Error.h>
#include <AK/FixedArray.h>
#include <AK/Function.h>
#include <AK/NonnullRefPtr.h>
#include <AK/Optional.h>
#include <AK/RefCounted.h>
#include <AK/Time.h>
#include <AK/Vector.h>
#include <LibGfx/Forward.h>
#include <LibIPC/TransportHandle.h>
#include <LibMediaCodecs/CodecID.h>
#include <LibWeb/Export.h>
#include <LibWeb/MediaClient/Forward.h>
#include <LibWeb/MediaClient/RustFFI.h>

namespace MediaClient {

struct DemuxedVideoFrame {
    Media::CodecID codec_id { Media::CodecID::Unknown };
    bool is_keyframe { false };
    AK::Duration duration;
    FixedArray<u8> data;
};

// A reference to the connection of this thread to its MediaServer, which the client in Rust holds.
class WEB_API Client final : public RefCounted<Client> {
public:
    using TransportFactory = Function<ErrorOr<IPC::TransportHandle>()>;

    // Installed by the process that reaches the Browser, which spawns the process's MediaServer and brokers the
    // connection to it on request.
    static void set_transport_factory(TransportFactory);

    // The process's connection to its MediaServer, established on first use and dropped once it has had no
    // sessions for a while. Each connection is a fresh server process, so a holder of state tied to one keeps
    // its generation to notice a replacement.
    static ErrorOr<NonnullRefPtr<Client>, ByteString> acquire();

    ~Client();

    u64 generation() const;
    void shutdown();

    // The synchronous query serves an API that must answer on the spot.
    RustFFI::MediaSupport query_file_media_support(StringView type, StringView subtype, Optional<StringView> codecs_parameter);

    // The coded frames that start the first video track of a whole media file, as the server demuxes them, or none
    // if the media has no video track that can be read.
    Optional<Vector<DemuxedVideoFrame>> demux_video_frames(ReadonlyBytes media);

    void request_webcodecs_support(StringView codec, Function<void(bool)>);

    struct WebCodecsVideoDecoderCallbacks {
        Function<void(i64 timestamp, Optional<u64> duration, NonnullRefPtr<Gfx::Bitmap>)> on_frame;
        Function<void(u64 flush_id)> on_flushed;
        Function<void(DecoderError)> on_error;
        Function<void()> on_chunk_dequeued;
    };
    u64 create_webcodecs_video_decoder(StringView codec, ReadonlyBytes description, WebCodecsVideoDecoderCallbacks);
    size_t webcodecs_video_decoder_count() const;
    void webcodecs_video_decoder_decode(u64 decoder_id, bool is_key, i64 timestamp, Optional<u64> duration, ReadonlyBytes data);
    void webcodecs_video_decoder_flush(u64 decoder_id, u64 flush_id);
    void destroy_webcodecs_video_decoder(u64 decoder_id);

private:
    explicit Client(RustFFI::Client const*);

    RustFFI::Client const* m_client { nullptr };
};

}
