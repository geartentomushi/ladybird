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

GC::Ref<OverconstrainedError> OverconstrainedError::construct_impl(JS::Realm&, Utf16String constraint, Utf16String message)
{
    return create(move(constraint), move(message));
}

}
