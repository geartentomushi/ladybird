/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/AnyOf.h>
#include <AK/Array.h>
#include <AK/CharacterTypes.h>
#include <AK/JsonObject.h>
#include <LibCore/EventLoop.h>
#include <LibGC/Heap.h>
#include <LibGC/RootVector.h>
#include <LibJS/Runtime/ArrayBuffer.h>
#include <LibJS/Runtime/DataView.h>
#include <LibJS/Runtime/TypedArray.h>
#include <LibMediaClient/WebCodecsLimits.h>
#include <LibWeb/Bindings/Wrappable.h>
#include <LibWeb/DOM/Event.h>
#include <LibWeb/HTML/EventLoop/EventLoop.h>
#include <LibWeb/HTML/Scripting/Environments.h>
#include <LibWeb/HTML/Scripting/TemporaryExecutionContext.h>
#include <LibWeb/HTML/WindowOrWorkerGlobalScope.h>
#include <LibWeb/HighResolutionTime/TimeOrigin.h>
#include <LibWeb/MediaClient/Client.h>
#include <LibWeb/MediaClient/Track.h>
#include <LibWeb/WebCodecs/EncodedVideoChunk.h>
#include <LibWeb/WebCodecs/EventNames.h>
#include <LibWeb/WebCodecs/VideoDecoder.h>
#include <LibWeb/WebCodecs/VideoFrame.h>
#include <LibWeb/WebDriver/JSON.h>
#include <LibWeb/WebIDL/AbstractOperations.h>
#include <LibWeb/WebIDL/CallbackType.h>
#include <LibWeb/WebIDL/DOMException.h>
#include <LibWeb/WebIDL/Promise.h>
#include <LibWeb/WebIDL/QuotaExceededError.h>

namespace Web::WebCodecs {

extern "C" void web_webidl_invoke_callback_with_wrappable_and_report(WebIDL::CallbackType&, Bindings::Wrappable&);
extern "C" void web_webcodecs_resolve_video_decoder_support(WebIDL::Promise const&, bool, FlatPtr codec, ReadonlyBytes description, bool has_description, JsonValue const&, void (*)(JsonValue const&, void*, WebDriver::JSONNodeSteps));

GC_DEFINE_ALLOCATOR(VideoDecoder);

// https://w3c.github.io/webcodecs/#dom-videodecoder-videodecoder
GC::Ref<VideoDecoder> VideoDecoder::create_for_constructor(HTML::EnvironmentSettingsObject& settings, VideoDecoderInit const& init)
{
    auto& global_scope = HTML::global_window_or_worker_global_scope(settings);

    // 1. Let d be a new VideoDecoder object.
    // 2. Assign a new queue to [[control message queue]].
    // 3. Assign false to [[message queue blocked]].
    // 4. Assign null to [[codec implementation]].
    // 5. Assign the result of starting a new parallel queue to [[codec work queue]].
    // 6. Assign false to [[codec saturated]].
    // 7. Assign init.output to [[output callback]].
    // 8. Assign init.error to [[error callback]].
    // 9. Assign true to [[key chunk required]].
    // 10. Assign "unconfigured" to [[state]]
    // 11. Assign 0 to [[decodeQueueSize]].
    // 12. Assign a new list to [[pending flush promises]].
    // 13. Assign false to [[dequeue event scheduled]].
    // 14. Return d.
    return GC::Heap::the().allocate<VideoDecoder>(global_scope.this_impl(), init.output, init.error);
}

VideoDecoder::VideoDecoder(GC::Ref<DOM::EventTarget> relevant_global_object, GC::Ref<WebIDL::CallbackType> output, GC::Ref<WebIDL::CallbackType> error)
    : m_global_object(relevant_global_object)
    , m_output_callback(output)
    , m_error_callback(error)
{
}

VideoDecoder::~VideoDecoder() = default;

void VideoDecoder::visit_edges(Cell::Visitor& visitor)
{
    Base::visit_edges(visitor);
    visitor.visit(m_global_object);
    visitor.visit(m_output_callback);
    visitor.visit(m_error_callback);
    for (auto& pending_flush : m_pending_flush_promises)
        visitor.visit(pending_flush.promise);
    m_control_message_queue.for_each([&](auto const& message) {
        if (auto const* decode_message = message.template get_pointer<DecodeControlMessage>())
            visitor.visit(decode_message->chunk);
    });
}

void VideoDecoder::finalize()
{
    Base::finalize();
    release_codec();
}

GC::Ptr<Bindings::Wrappable> VideoDecoder::relevant_global_impl() const
{
    return m_global_object;
}

HTML::EnvironmentSettingsObject& VideoDecoder::codec_settings_object() const
{
    return HTML::relevant_settings_object(HTML::relevant_window_or_worker_global_scope(*m_global_object));
}

// https://w3c.github.io/webcodecs/#valid-videodecoderconfig
static bool is_valid_video_decoder_config(VideoDecoderConfig const& config)
{
    // 1. If codec is empty after stripping leading and trailing ASCII whitespace, return false.
    if (config.codec.trim_ascii_whitespace().is_empty())
        return false;

    // 2. If one of codedWidth or codedHeight is provided and the other is not, return false.
    if (config.coded_width.has_value() != config.coded_height.has_value())
        return false;

    // 3. If codedWidth = 0 or codedHeight = 0, return false.
    if (config.coded_width == 0u || config.coded_height == 0u)
        return false;

    // 4. If one of displayAspectWidth or displayAspectHeight is provided and the other is not, return false.
    if (config.display_aspect_width.has_value() != config.display_aspect_height.has_value())
        return false;

    // 5. If displayAspectWidth = 0 or displayAspectHeight = 0, return false.
    if (config.display_aspect_width == 0u || config.display_aspect_height == 0u)
        return false;

    // 6. If description is [detached], return false.
    if (config.description.has_value()) {
        auto const* array_buffer = config.description->visit([](auto const& buffer) -> JS::ArrayBuffer const* {
            if constexpr (IsSame<RemoveCVReference<decltype(*buffer)>, JS::ArrayBuffer>)
                return buffer.ptr();
            else
                return buffer->viewed_array_buffer();
        });
        if (array_buffer->is_detached())
            return false;
    }

    // 7. Return true.
    return true;
}

// https://w3c.github.io/webcodecs/codec_registry.html#video-codec-registry
// NB: The codec strings are matched exactly, as the registry requires, so that ambiguous strings (such as "vp9"), audio
//     codecs and strings with surrounding whitespace are not recognized even where a container's codecs parameter would
//     accept them. H.264 strings are also checked for a known profile and level.
static bool is_recognized_video_codec_string(StringView codec)
{
    if (codec != codec.trim_whitespace())
        return false;
    if (codec == "vp8"sv)
        return true;
    if (codec.starts_with("vp09."sv) || codec.starts_with("av01."sv) || codec.starts_with("hev1."sv) || codec.starts_with("hvc1."sv))
        return true;
    if (!codec.starts_with("avc1."sv) && !codec.starts_with("avc3."sv))
        return false;

    // https://w3c.github.io/webcodecs/avc_codec_registration.html#fully-qualified-codec-strings
    auto parameters = codec.substring_view(5);
    if (parameters.length() != 6 || !all_of(parameters, is_ascii_hex_digit))
        return false;
    auto hex_byte_at = [&](size_t index) {
        return static_cast<u8>(parse_ascii_hex_digit(parameters[index]) << 4 | parse_ascii_hex_digit(parameters[index + 1]));
    };
    auto profile_idc = hex_byte_at(0);
    auto level_idc = hex_byte_at(4);
    static constexpr Array known_profiles { 0x42, 0x4D, 0x58, 0x64, 0x6E, 0x7A, 0xF4, 0x2C, 0x53, 0x56, 0x76, 0x80, 0x8A, 0x8B };
    static constexpr Array known_levels { 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x14, 0x15, 0x16, 0x1E, 0x1F, 0x20, 0x28, 0x29, 0x2A, 0x32, 0x33, 0x34, 0x3C, 0x3D, 0x3E };
    return any_of(known_profiles, [&](auto profile) { return profile == profile_idc; })
        && any_of(known_levels, [&](auto level) { return level == level_idc; });
}

static ErrorOr<ByteBuffer> copy_of_description(VideoDecoderConfig const& config)
{
    if (!config.description.has_value())
        return ByteBuffer {};
    return config.description->visit([](auto const& buffer) { return WebIDL::get_buffer_source_copy(buffer.ptr()); });
}

template<typename... Values, typename Callable>
void VideoDecoder::queue_a_codec_task(GC::CaptureList<Values...>&& captures, Callable&& steps)
{
    HTML::queue_global_task(HTML::Task::Source::Codec, codec_settings_object(), GC::create_function(GC::Heap::the(), move(captures), forward<Callable>(steps)));
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-configure
WebIDL::ExceptionOr<void> VideoDecoder::configure(VideoDecoderConfig const& config)
{
    // 1. If config is not a valid VideoDecoderConfig, throw a TypeError.
    if (!is_valid_video_decoder_config(config))
        return WebIDL::SimpleException { WebIDL::SimpleExceptionType::TypeError, "The VideoDecoderConfig is not valid"_utf16 };

    // 2. If [[state]] is "closed", throw an InvalidStateError DOMException.
    if (m_state == CodecState::Closed)
        return WebIDL::InvalidStateError::create("The VideoDecoder is closed"_utf16);

    // 3. Set [[state]] to "configured".
    m_state = CodecState::Configured;

    // 4. Set [[key chunk required]] to true.
    m_key_chunk_required = true;

    // 5. Queue a control message to configure the decoder with config.
    // 6. Process the control message queue.
    // NB: The control message runs here.
    //     1. Assign true to [[message queue blocked]].
    //     2. Enqueue the following steps to [[codec work queue]]:
    //        1. Assign the result of attempting to create a codec implementation that supports config to
    //           [[codec implementation]]. If that fails, queue a task to run the Close VideoDecoder algorithm with
    //           NotSupportedError.
    //        2. Assign false to [[message queue blocked]].
    // FIXME: Reconfigure the existing codec rather than replacing it, so that the output of chunks already given to it
    //        is not dropped.
    release_codec();

    // NB: The chunks still waiting for the replaced codec are dropped with its output.
    size_t dropped_chunk_count = 0;
    m_control_message_queue.for_each([&](auto const& message) {
        if (message.template has<DecodeControlMessage>())
            ++dropped_chunk_count;
    });
    m_control_message_queue.clear();
    if (dropped_chunk_count > 0) {
        m_decode_queue_size -= dropped_chunk_count;
        schedule_dequeue_event();
    }

    // NB: The replaced codec drops its pending outputs, so the flushes waiting on it are complete.
    for (auto const& pending_flush : m_pending_flush_promises)
        codec_flushed(m_codec_generation, pending_flush.flush_id);

    auto codec = config.codec.to_utf8();
    auto description = copy_of_description(config);
    auto media_client = MediaClient::Client::acquire();
    if (!is_recognized_video_codec_string(codec) || description.is_error() || media_client.is_error()) {
        // NB: A later configure() does not cancel this, but a reset does, as it removes the control message.
        queue_a_codec_task(GC::captures(*this, m_reset_generation), [](VideoDecoder& self, u64& reset_generation) {
            if (reset_generation != self.m_reset_generation || self.m_state == CodecState::Closed)
                return;
            HTML::TemporaryExecutionContext context(self.codec_settings_object(), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes);
            self.close_video_decoder(WebIDL::NotSupportedError::create("The VideoDecoderConfig is not supported"_utf16));
        });
        return {};
    }

    m_media_client = media_client.release_value();

    // NB: A decoder the page dropped without closing keeps its codec until it is collected, so collect those before
    //     MediaServer would reject this one for having too many open. This happens at most once per event loop
    //     iteration, as a page that keeps its decoders would otherwise make each configure() scan the whole heap.
    static thread_local bool collected_for_this_iteration = false;
    if (!collected_for_this_iteration && m_media_client->webcodecs_video_decoder_count() >= MediaClient::max_webcodecs_video_decoders_per_client) {
        collected_for_this_iteration = true;
        Core::deferred_invoke([] { collected_for_this_iteration = false; });
        heap().collect_garbage();
    }

    auto codec_generation = ++m_codec_generation;
    auto weak_this = GC::Weak { *this };
    MediaClient::Client::WebCodecsVideoDecoderCallbacks callbacks;
    callbacks.on_frame = [weak_this, codec_generation](i64 timestamp, Optional<u64> duration, NonnullRefPtr<Gfx::Bitmap> bitmap) {
        if (auto self = weak_this.ptr())
            self->output_frame(codec_generation, timestamp, duration, move(bitmap));
    };
    callbacks.on_flushed = [weak_this, codec_generation](u64 flush_id) {
        if (auto self = weak_this.ptr())
            self->codec_flushed(codec_generation, flush_id);
    };
    callbacks.on_error = [weak_this, codec_generation](MediaClient::DecoderError error) {
        if (auto self = weak_this.ptr())
            self->codec_failed(codec_generation, error);
    };
    callbacks.on_chunk_dequeued = [weak_this, codec_generation] {
        if (auto self = weak_this.ptr())
            self->codec_chunk_dequeued(codec_generation);
    };
    m_codec_id = m_media_client->create_webcodecs_video_decoder(codec.bytes_as_string_view(), description.value().bytes(), move(callbacks));
    return {};
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-decode
WebIDL::ExceptionOr<void> VideoDecoder::decode(EncodedVideoChunk& chunk)
{
    // 1. If [[state]] is not "configured", throw an InvalidStateError DOMException.
    if (m_state != CodecState::Configured)
        return WebIDL::InvalidStateError::create("The VideoDecoder is not configured"_utf16);

    // 2. If [[key chunk required]] is true:
    if (m_key_chunk_required) {
        // 1. If chunk.type is not key, throw a DataError.
        if (chunk.type() != Bindings::EncodedVideoChunkType::Key)
            return WebIDL::DataError::create("A key chunk is required"_utf16);

        // 2. Implementers SHOULD inspect the chunk's [[internal data]] to verify that it is truly a key chunk. If a
        //    mismatch is detected, throw a DataError.
        // 3. Otherwise, assign false to [[key chunk required]].
        m_key_chunk_required = false;
    }

    // 3. Increment [[decodeQueueSize]].
    ++m_decode_queue_size;

    // 4. Queue a control message to decode the chunk.
    m_control_message_queue.enqueue(DecodeControlMessage { chunk });

    // 5. Process the control message queue.
    process_control_message_queue();
    return {};
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-decode
VideoDecoder::ControlMessageOutcome VideoDecoder::run_control_message(DecodeControlMessage const& message)
{
    auto const& chunk = *message.chunk;
    auto has_codec = m_media_client && m_codec_id.has_value();

    // 1. If [[codec saturated]] equals true, return "not processed".
    // 2. If decoding chunk will cause the [[codec implementation]] to become saturated, assign true to
    //    [[codec saturated]].
    // NB: The codec is saturated when it cannot take this chunk, so the chunk waits here until it can.
    if (m_codec_saturated)
        return ControlMessageOutcome::NotProcessed;
    if (has_codec && !MediaClient::webcodecs_video_decoder_can_accept_chunk(m_chunk_sizes_waiting_in_codec.size(), m_bytes_waiting_in_codec, chunk.data().size())) {
        m_codec_saturated = true;
        return ControlMessageOutcome::NotProcessed;
    }

    // 3. Decrement [[decodeQueueSize]] and run the Schedule Dequeue Event algorithm.
    --m_decode_queue_size;
    schedule_dequeue_event();

    // 4. Enqueue the following steps to the [[codec work queue]]:
    //    1. Attempt to use [[codec implementation]] to decode the chunk.
    //    2. If decoding results in an error, queue a task to run the Close VideoDecoder algorithm with EncodingError
    //       and return.
    //    3. If [[codec saturated]] equals true and [[codec implementation]] is no longer saturated, queue a task to
    //       perform the following steps: ...
    //    4. Let decoded outputs be a list of decoded video data outputs emitted by [[codec implementation]] in
    //       presentation order.
    //    5. If decoded outputs is not empty, queue a task to run the Output VideoFrame algorithm with decoded outputs.
    // NB: The codec in the MediaServer does this, and tells us when it starts on the chunk; see codec_chunk_dequeued().
    if (has_codec) {
        m_chunk_sizes_waiting_in_codec.append(chunk.data().size());
        m_bytes_waiting_in_codec += chunk.data().size();
        m_media_client->webcodecs_video_decoder_decode(*m_codec_id, chunk.type() == Bindings::EncodedVideoChunkType::Key, chunk.timestamp(), chunk.duration(), chunk.data());
    }

    // 5. Return "processed".
    return ControlMessageOutcome::Processed;
}

void VideoDecoder::codec_chunk_dequeued(u64 codec_generation)
{
    if (codec_generation != m_codec_generation || m_chunk_sizes_waiting_in_codec.is_empty())
        return;
    m_bytes_waiting_in_codec -= m_chunk_sizes_waiting_in_codec.take_first();

    // https://w3c.github.io/webcodecs/#dom-videodecoder-decode
    // 3. If [[codec saturated]] equals true and [[codec implementation]] is no longer saturated, queue a task to
    //    perform the following steps:
    // NB: These steps run here rather than in a task, as a destroyed document discards its tasks, and the flushes
    //     waiting behind the chunks would then never settle and so keep us and our codec alive.
    if (!m_codec_saturated)
        return;

    // 1. Assign false to [[codec saturated]].
    m_codec_saturated = false;

    // 2. Process the control message queue.
    process_control_message_queue();
}

// https://w3c.github.io/webcodecs/#process-the-control-message-queue
void VideoDecoder::process_control_message_queue()
{
    // 1. While [[message queue blocked]] is false and [[control message queue]] is not empty:
    while (!m_control_message_queue.is_empty()) {
        // 1. Let front message be the first message in [[control message queue]].
        auto front_message = m_control_message_queue.head();

        // 2. Let outcome be the result of running the control message steps described by front message.
        auto outcome = front_message.visit([&](auto const& message) { return run_control_message(message); });

        // 3. If outcome equals "not processed", break.
        if (outcome == ControlMessageOutcome::NotProcessed)
            break;

        // 4. Otherwise, dequeue front message from the [[control message queue]].
        (void)m_control_message_queue.dequeue();
    }
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-flush
void VideoDecoder::flush(GC::Ref<WebIDL::Promise> promise)
{
    // 1. If [[state]] is not "configured", return a promise rejected with InvalidStateError DOMException.
    if (m_state != CodecState::Configured) {
        WebIDL::reject_promise(promise, WebIDL::InvalidStateError::create("The VideoDecoder is not configured"_utf16));
        return;
    }

    // 2. Set [[key chunk required]] to true.
    m_key_chunk_required = true;

    // 3. Let promise be a new Promise.
    // 4. Append promise to [[pending flush promises]].
    auto flush_id = m_next_flush_id++;
    m_pending_flush_promises.append({ flush_id, promise });
    update_pending_flush_keep_alive();

    // 5. Queue a control message to flush the codec with promise.
    m_control_message_queue.enqueue(FlushControlMessage { flush_id });

    // 6. Process the control message queue.
    process_control_message_queue();

    // 7. Return promise.
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-flush
VideoDecoder::ControlMessageOutcome VideoDecoder::run_control_message(FlushControlMessage const& message)
{
    // 1. Signal [[codec implementation]] to emit all internal pending outputs.
    // 2. Let decoded outputs be a list of decoded video data outputs emitted by [[codec implementation]].
    // 3. Queue a task to perform these steps: ...
    if (m_media_client && m_codec_id.has_value())
        m_media_client->webcodecs_video_decoder_flush(*m_codec_id, message.flush_id);
    else
        codec_flushed(m_codec_generation, message.flush_id); // NB: Without a codec, there is nothing to flush.

    // 4. Return "processed".
    return ControlMessageOutcome::Processed;
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-reset
WebIDL::ExceptionOr<void> VideoDecoder::reset()
{
    // 1. Run the Reset VideoDecoder algorithm with an AbortError DOMException.
    // NB: Its first step throws when [[state]] is "closed".
    if (m_state == CodecState::Closed)
        return WebIDL::InvalidStateError::create("The VideoDecoder is closed"_utf16);
    reset_video_decoder(WebIDL::AbortError::create("The VideoDecoder was reset"_utf16));
    return {};
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-close
WebIDL::ExceptionOr<void> VideoDecoder::close()
{
    // 1. Run the Close VideoDecoder algorithm with an AbortError DOMException.
    // NB: Its reset step throws when [[state]] is "closed".
    if (m_state == CodecState::Closed)
        return WebIDL::InvalidStateError::create("The VideoDecoder is closed"_utf16);
    close_video_decoder(WebIDL::AbortError::create("The VideoDecoder was closed"_utf16));
    return {};
}

// https://w3c.github.io/webcodecs/#clone-config
static JsonObject clone_configuration_members(VideoDecoderConfig const& config)
{
    JsonObject clone;
    if (config.coded_height.has_value())
        clone.set("codedHeight"sv, *config.coded_height);
    if (config.coded_width.has_value())
        clone.set("codedWidth"sv, *config.coded_width);
    if (config.color_space.has_value()) {
        auto const& color_space = *config.color_space;
        auto enum_value = [](auto const& value) -> JsonValue {
            if (value.has_value())
                return Bindings::idl_enum_to_string(*value).to_utf8();
            return {};
        };
        JsonObject color;
        color.set("fullRange"sv, color_space.full_range.has_value() ? JsonValue(*color_space.full_range) : JsonValue {});
        color.set("matrix"sv, enum_value(color_space.matrix));
        color.set("primaries"sv, enum_value(color_space.primaries));
        color.set("transfer"sv, enum_value(color_space.transfer));
        clone.set("colorSpace"sv, move(color));
    }
    if (config.display_aspect_height.has_value())
        clone.set("displayAspectHeight"sv, *config.display_aspect_height);
    if (config.display_aspect_width.has_value())
        clone.set("displayAspectWidth"sv, *config.display_aspect_width);
    clone.set("flip"sv, config.flip);
    clone.set("hardwareAcceleration"sv, Bindings::idl_enum_to_string(config.hardware_acceleration).to_utf8());
    if (config.optimize_for_latency.has_value())
        clone.set("optimizeForLatency"sv, *config.optimize_for_latency);
    clone.set("rotation"sv, config.rotation);
    return clone;
}

// https://w3c.github.io/webcodecs/#dom-videodecoder-isconfigsupported
WebIDL::ExceptionOr<GC::Ref<WebIDL::Promise>> VideoDecoder::is_config_supported(HTML::EnvironmentSettingsObject& settings, VideoDecoderConfig const& config)
{
    // 1. If config is not a valid VideoDecoderConfig, return a promise rejected with TypeError.
    if (!is_valid_video_decoder_config(config))
        return WebIDL::SimpleException { WebIDL::SimpleExceptionType::TypeError, "The VideoDecoderConfig is not valid"_utf16 };

    // 2. Let p be a new Promise.
    auto promise = WebIDL::create_promise_for(settings);

    // NB: The configuration is cloned now, as the buffers it refers to may change before the check completes.
    auto description = copy_of_description(config);
    if (description.is_error())
        return WebIDL::SimpleException { WebIDL::SimpleExceptionType::RangeError, "Unable to copy the description"_utf16 };

    // 3. Let checkSupportQueue be the result of starting a new parallel queue.
    // 4. Enqueue the following steps to checkSupportQueue:
    //    1. Let supported be the result of running the Check Configuration Support algorithm with config.
    //    2. Queue a task to run the following steps:
    //       1. Let decoderSupport be a newly constructed VideoDecoderSupport, initialized as follows:
    //          1. Set config to the result of running the Clone Configuration algorithm with config.
    //          2. Set supported to supported.
    //       2. Resolve p with decoderSupport.
    auto resolve = [promise = GC::make_root(promise), codec = config.codec, cloned_config = JsonValue(clone_configuration_members(config)), description = description.release_value(), has_description = config.description.has_value()](bool supported) {
        auto& settings = WebIDL::promise_relevant_settings_object(*promise);
        HTML::queue_global_task(HTML::Task::Source::Codec, settings, GC::create_function(GC::Heap::the(), GC::captures(promise, move(codec), move(cloned_config), move(description), has_description, supported), [](auto& promise, auto& codec, auto& cloned_config, auto& description, auto& has_description, auto& supported) {
            HTML::TemporaryExecutionContext context(WebIDL::promise_relevant_settings_object(*promise), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes);
            web_webcodecs_resolve_video_decoder_support(*promise, supported, codec.raw_identity(), description.bytes(), has_description, cloned_config, [](auto const& config, void* context, WebDriver::JSONNodeSteps steps) {
                WebDriver::lend_json_nodes(config, context, steps);
            });
        }));
    };

    auto codec = config.codec.to_utf8();
    auto media_client = MediaClient::Client::acquire();
    if (!is_recognized_video_codec_string(codec) || media_client.is_error()) {
        resolve(false);
        return promise;
    }
    // NB: Only decoders whose frames can be read back are used for WebCodecs.
    media_client.value()->request_webcodecs_support(codec.bytes_as_string_view(), move(resolve));

    // 5. Return p.
    return promise;
}

// https://w3c.github.io/webcodecs/#videodecoder-schedule-dequeue-event
void VideoDecoder::schedule_dequeue_event()
{
    // 1. If [[dequeue event scheduled]] equals true, return.
    if (m_dequeue_event_scheduled)
        return;

    // 2. Assign true to [[dequeue event scheduled]].
    m_dequeue_event_scheduled = true;

    // 3. Queue a task to run the following steps:
    queue_a_codec_task(GC::captures(*this), [](VideoDecoder& self) {
        // 1. Fire a simple event named dequeue at this.
        self.dispatch_event(DOM::Event::create(EventNames::dequeue, HighResolutionTime::current_high_resolution_time(self.codec_settings_object())));

        // 2. Assign false to [[dequeue event scheduled]].
        self.m_dequeue_event_scheduled = false;
    });
}

void VideoDecoder::update_pending_flush_keep_alive()
{
    if (!m_pending_flush_promises.contains([](auto const& pending_flush) { return pending_flush.awaiting_codec; }))
        m_pending_flush_keep_alive = nullptr;
    else if (!m_pending_flush_keep_alive)
        m_pending_flush_keep_alive = *this;
}

void VideoDecoder::release_codec()
{
    if (m_media_client && m_codec_id.has_value())
        m_media_client->destroy_webcodecs_video_decoder(*m_codec_id);
    m_codec_id = {};
    m_media_client = nullptr;
    ++m_codec_generation;
    m_codec_saturated = false;
    m_chunk_sizes_waiting_in_codec.clear();
    m_bytes_waiting_in_codec = 0;
}

// https://w3c.github.io/webcodecs/#reset-videodecoder
void VideoDecoder::reset_video_decoder(GC::Ref<WebIDL::DOMException> exception)
{
    // 1. If [[state]] is "closed", throw an InvalidStateError.
    // NB: The callers check this.
    VERIFY(m_state != CodecState::Closed);

    // 2. Set [[state]] to "unconfigured".
    m_state = CodecState::Unconfigured;
    ++m_reset_generation;

    // 3. Signal [[codec implementation]] to cease producing output for the previous configuration.
    release_codec();

    // 4. Remove all control messages from the [[control message queue]].
    m_control_message_queue.clear();
    // 5. If [[decodeQueueSize]] is greater than zero:
    if (m_decode_queue_size > 0) {
        // 1. Set [[decodeQueueSize]] to zero.
        m_decode_queue_size = 0;

        // 2. Run the Schedule Dequeue Event algorithm.
        schedule_dequeue_event();
    }

    // 6. For each promise in [[pending flush promises]]:
    GC::RootVector<GC::Ref<WebIDL::Promise>> pending_flush_promises;
    for (auto const& pending_flush : m_pending_flush_promises)
        pending_flush_promises.append(pending_flush.promise);
    m_pending_flush_promises.clear();
    update_pending_flush_keep_alive();
    for (auto& promise : pending_flush_promises) {
        // 1. Reject promise with exception.
        WebIDL::reject_promise(promise, exception);

        // 2. Remove promise from [[pending flush promises]].
    }
}

// https://w3c.github.io/webcodecs/#close-videodecoder
void VideoDecoder::close_video_decoder(GC::Ref<WebIDL::DOMException> exception)
{
    // 1. Run the Reset VideoDecoder algorithm with exception.
    reset_video_decoder(exception);

    // 2. Set [[state]] to "closed".
    m_state = CodecState::Closed;

    // 3. Clear [[codec implementation]] and release associated system resources.
    // NB: Resetting released the codec.

    // 4. If exception is not an AbortError DOMException, invoke the [[error callback]] with exception.
    if (exception->name() == "AbortError"sv)
        return;
    web_webidl_invoke_callback_with_wrappable_and_report(*m_error_callback, *exception);
}

// https://w3c.github.io/webcodecs/#videodecoder-output-videoframes
void VideoDecoder::output_frame(u64 codec_generation, i64 timestamp, Optional<u64> duration, NonnullRefPtr<Gfx::Bitmap> bitmap)
{
    // NB: The frame is made now, so that the task holds a cell rather than the bitmap.
    auto frame = VideoFrame::create(move(bitmap), timestamp, duration);
    queue_a_codec_task(GC::captures(*this, *frame, codec_generation), [](VideoDecoder& self, VideoFrame& frame, u64& codec_generation) {
        // NB: Output from a codec that has since been reset or closed is dropped.
        if (codec_generation != self.m_codec_generation || self.m_state != CodecState::Configured)
            return;

        // 1. For each output in outputs:
        //    1. Let timestamp and duration be the timestamp and duration from the EncodedVideoChunk associated with
        //       output.
        //    2. Let displayAspectWidth and displayAspectHeight be the values of the configuration's
        //       displayAspectWidth and displayAspectHeight if they exist, or undefined otherwise.
        //    3. Let colorSpace be the VideoColorSpace for output as detected by the codec implementation.
        //    4. Let frame be the result of running the Create a VideoFrame algorithm with output, timestamp, duration,
        //       displayAspectWidth, displayAspectHeight, and colorSpace.
        // NB: The frame was created before queueing this task.

        //    5. Invoke [[output callback]] with frame.
        web_webidl_invoke_callback_with_wrappable_and_report(*self.m_output_callback, frame);
    });
}

void VideoDecoder::codec_flushed(u64 codec_generation, u64 flush_id)
{
    if (codec_generation == m_codec_generation) {
        for (auto& pending_flush : m_pending_flush_promises) {
            if (pending_flush.flush_id == flush_id)
                pending_flush.awaiting_codec = false;
        }
        update_pending_flush_keep_alive();
    }

    // https://w3c.github.io/webcodecs/#flush-videodecoder
    queue_a_codec_task(GC::captures(*this, codec_generation, flush_id), [](VideoDecoder& self, u64& codec_generation, u64& flush_id) {
        if (codec_generation != self.m_codec_generation)
            return;

        // 1. If [[codec implementation]] has been reset since the flush, the promise has already been rejected.
        // 2. Remove promise from [[pending flush promises]].
        auto index = self.m_pending_flush_promises.find_first_index_if([&](auto const& pending_flush) { return pending_flush.flush_id == flush_id; });
        if (!index.has_value())
            return;
        auto promise = self.m_pending_flush_promises.take(*index).promise;
        self.update_pending_flush_keep_alive();

        // 3. Resolve promise.
        HTML::TemporaryExecutionContext context(WebIDL::promise_relevant_settings_object(*promise), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes);
        WebIDL::resolve_promise(*promise);
    });
}

void VideoDecoder::codec_failed(u64 codec_generation, MediaClient::DecoderError const& error)
{
    auto is_unsupported = error.category() == MediaClient::DecoderErrorCategory::NotImplemented || error.category() == MediaClient::DecoderErrorCategory::UnrecognizedFormat;
    auto is_out_of_resources = error.category() == MediaClient::DecoderErrorCategory::Memory;
    queue_a_codec_task(GC::captures(*this, codec_generation, is_unsupported, is_out_of_resources), [](VideoDecoder& self, u64& codec_generation, bool& is_unsupported, bool& is_out_of_resources) {
        if (codec_generation != self.m_codec_generation || self.m_state == CodecState::Closed)
            return;

        // NB: A codec that cannot be created for the configuration closes the decoder with NotSupportedError, and
        //     one that fails to decode closes it with EncodingError. One that is out of resources, such as when too many
        //     decoders are open, closes it with QuotaExceededError, as reclaiming a codec does.
        HTML::TemporaryExecutionContext context(self.codec_settings_object(), HTML::TemporaryExecutionContext::CallbacksEnabled::Yes);
        if (is_out_of_resources)
            self.close_video_decoder(WebIDL::QuotaExceededError::create("The video decoder is out of resources"_utf16));
        else if (is_unsupported)
            self.close_video_decoder(WebIDL::NotSupportedError::create("The VideoDecoderConfig is not supported"_utf16));
        else
            self.close_video_decoder(WebIDL::EncodingError::create("The video could not be decoded"_utf16));
    });
}

}
