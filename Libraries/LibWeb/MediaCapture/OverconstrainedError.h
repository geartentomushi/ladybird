/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <LibWeb/Bindings/OverconstrainedError.h>
#include <LibWeb/WebIDL/DOMException.h>

namespace Web::MediaCapture {

class OverconstrainedError final : public WebIDL::DOMException {
    WEB_WRAPPABLE(OverconstrainedError, DOMException);
    GC_DECLARE_ALLOCATOR(OverconstrainedError);

public:
    static GC::Ref<OverconstrainedError> create(Utf16String constraint, Utf16String message = {});
    static GC::Ref<OverconstrainedError> construct_impl(JS::Realm&, Utf16String constraint, Utf16String message);
    Utf16String const& constraint() const { return m_constraint; }

private:
    OverconstrainedError(Utf16String constraint, Utf16String message);
    Utf16String m_constraint;
};

}
