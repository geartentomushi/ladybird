/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/HashTable.h>
#include <LibGC/Heap.h>
#include <LibJS/Runtime/ArrayBuffer.h>
#include <LibJS/Runtime/DataView.h>
#include <LibJS/Runtime/TypedArray.h>
#include <LibJS/Runtime/VM.h>
#include <LibWeb/WebCodecs/EncodedVideoChunk.h>
#include <LibWeb/WebIDL/AbstractOperations.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::WebCodecs {

GC_DEFINE_ALLOCATOR(EncodedVideoChunk);

// https://w3c.github.io/webcodecs/#dom-encodedvideochunk-encodedvideochunk
WebIDL::ExceptionOr<GC::Ref<EncodedVideoChunk>> EncodedVideoChunk::construct_impl(Bindings::EncodedVideoChunkInit const& init)
{
    // 1. If init.transfer contains more than one reference to the same ArrayBuffer, then throw a DataCloneError
    //    DOMException.
    HashTable<JS::ArrayBuffer const*> transfer_set;
    for (auto const& transferable : init.transfer) {
        if (transfer_set.set(transferable.ptr()) != HashSetResult::InsertedNewEntry)
            return WebIDL::DataCloneError::create("The transfer list contains the same ArrayBuffer more than once"_utf16);
    }

    // 2. For each transferable in init.transfer:
    for (auto const& transferable : init.transfer) {
        // 1. If [[Detached]] internal slot is true, then throw a DataCloneError DOMException.
        if (transferable->is_detached())
            return WebIDL::DataCloneError::create("The transfer list contains a detached ArrayBuffer"_utf16);
    }

    // NB: DetachArrayBuffer in step 4 throws a TypeError for a buffer with a detach key, such as a WebAssembly.Memory
    //     buffer. Throw it here, before any buffer in the list has been detached.
    for (auto const& transferable : init.transfer) {
        if (!transferable->detach_key().is_undefined())
            return WebIDL::SimpleException { WebIDL::SimpleExceptionType::TypeError, "The transfer list contains an ArrayBuffer that cannot be detached"_utf16 };
    }

    // 3. Let chunk be a new EncodedVideoChunk object, initialized as follows
    //    1. Assign init.type to [[type]].
    //    2. Assign init.timestamp to [[timestamp]].
    //    3. If duration is present in init, assign init.duration to [[duration]]. Otherwise, assign null to
    //       [[duration]].
    //    4. Assign init.data.byteLength to [[byte length]];
    //    5. If init.transfer contains an ArrayBuffer referenced by init.data the User Agent MAY choose to:
    //       1. Let resource be a new media resource referencing sample data in init.data.
    //    6. Otherwise:
    //       1. Assign a copy of init.data to [[internal data]].
    // NB: The data is always copied.
    auto internal_data_or_error = init.data.visit([](auto const& buffer) { return WebIDL::get_buffer_source_copy(buffer.ptr()); });
    if (internal_data_or_error.is_error())
        return WebIDL::SimpleException { WebIDL::SimpleExceptionType::RangeError, "Unable to allocate the chunk data"_utf16 };
    auto chunk = GC::Heap::the().allocate<EncodedVideoChunk>(init.type, init.timestamp, init.duration, internal_data_or_error.release_value());

    // 4. For each transferable in init.transfer:
    for (auto const& transferable : init.transfer) {
        // 1. Perform DetachArrayBuffer on transferable
        MUST(JS::detach_array_buffer(transferable->vm(), *transferable));
    }

    // 5. Return chunk.
    return chunk;
}

EncodedVideoChunk::EncodedVideoChunk(EncodedVideoChunkType type, i64 timestamp, Optional<u64> duration, ByteBuffer data)
    : m_internal_data(move(data))
    , m_type(type)
    , m_timestamp(timestamp)
    , m_duration(duration)
    , m_byte_length(static_cast<WebIDL::UnsignedLong>(m_internal_data.size()))
{
}

EncodedVideoChunk::~EncodedVideoChunk() = default;

// https://w3c.github.io/webcodecs/#dom-encodedvideochunk-copyto
WebIDL::ExceptionOr<void> EncodedVideoChunk::copy_to(GC::Ref<JS::Object> destination)
{
    JS::ArrayBuffer* array_buffer = nullptr;
    size_t offset = 0;
    size_t destination_byte_length = 0;
    if (auto* buffer = as_if<JS::ArrayBuffer>(*destination); buffer && !buffer->is_detached()) {
        array_buffer = buffer;
        destination_byte_length = buffer->byte_length();
    } else if (auto* view = as_if<JS::DataView>(*destination)) {
        auto witness = JS::make_data_view_with_buffer_witness_record(*view, JS::ArrayBuffer::Order::SeqCst);
        if (!JS::is_view_out_of_bounds(witness)) {
            array_buffer = view->viewed_array_buffer();
            offset = view->byte_offset();
            destination_byte_length = JS::get_view_byte_length(witness);
        }
    } else if (auto* typed_array = as_if<JS::TypedArrayBase>(*destination)) {
        auto witness = JS::make_typed_array_with_buffer_witness_record(*typed_array, JS::ArrayBuffer::Order::SeqCst);
        if (!JS::is_typed_array_out_of_bounds(witness)) {
            array_buffer = typed_array->viewed_array_buffer();
            offset = typed_array->byte_offset();
            destination_byte_length = JS::typed_array_byte_length(witness);
        }
    }

    // 1. If [[byte length]] is greater than the [[byte length]] of destination, throw a TypeError.
    if (m_byte_length > destination_byte_length)
        return WebIDL::SimpleException { WebIDL::SimpleExceptionType::TypeError, "The destination buffer is too small"_utf16 };

    // 2. Copy the [[internal data]] into destination.
    if (m_byte_length > 0)
        array_buffer->overwrite(offset, m_internal_data.data(), m_byte_length);
    return {};
}

}
