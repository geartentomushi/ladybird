/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <LibGC/Heap.h>
#include <LibWeb/MediaCapture/OverconstrainedError.h>

namespace Web::MediaCapture {

GC_DEFINE_ALLOCATOR(OverconstrainedError);

OverconstrainedError::OverconstrainedError(Utf16String constraint, Utf16String message)
    : WebIDL::DOMException("OverconstrainedError"_utf16_fly_string, move(message))
    , m_constraint(move(constraint))
{
}

GC::Ref<OverconstrainedError> OverconstrainedError::create(Utf16String constraint, Utf16String message)
{
    return GC::Heap::the().allocate<OverconstrainedError>(move(constraint), move(message));
}

extern "C" OverconstrainedError* web_media_capture_overconstrained_error_create(FlatPtr constraint, FlatPtr message);

OverconstrainedError* web_media_capture_overconstrained_error_create(FlatPtr constraint, FlatPtr message)
{
    return OverconstrainedError::create(Utf16String::from_raw(constraint), Utf16String::from_raw(message)).ptr();
}

extern "C" FlatPtr web_media_capture_overconstrained_error_constraint(OverconstrainedError const*);

FlatPtr web_media_capture_overconstrained_error_constraint(OverconstrainedError const* error)
{
    return Utf16String { error->constraint() }.into_raw();
}

}
