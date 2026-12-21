/*
 * Copyright (c) 2021-2023, Luke Wilde <lukew@serenityos.org>
 * Copyright (c) 2021-2022, Linus Groh <linusg@serenityos.org>
 * Copyright (c) 2023, Shannon Booth <shannon@serenityos.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/Forward.h>
#include <AK/Utf16FlyString.h>
#include <AK/Utf16String.h>
#include <LibGC/Ptr.h>
#include <LibGC/RootVector.h>
#include <LibWeb/Export.h>
#include <LibWeb/Forward.h>

namespace Web::WebIDL {

// NB: The buffer source is an ArrayBuffer, a DataView or a typed array, which the Rust bindings lend.
WEB_API ErrorOr<ByteBuffer> get_buffer_source_copy(void* buffer_source);

// NB: Defined in Libraries/LibWeb/Bindings/Rust/src/webidl/buffers.rs, for objects that C++ lends.
extern "C" {
WEB_API bool web_webidl_write_to_buffer_source(void* buffer_source, u8 const* bytes, size_t length);
WEB_API bool web_webidl_buffer_source_is_detached(void* buffer_source);
WEB_API bool web_webidl_array_buffer_is_detached(void* array_buffer);
WEB_API bool web_webidl_array_buffer_is_detachable(void* array_buffer);
WEB_API void web_webidl_detach_array_buffer(void* array_buffer);
}

// NB: The Rust bindings invoke callback functions, in Libraries/LibWeb/Bindings/Rust/src/bindings/callback.rs.
extern "C" {
// Invokes the callback function, whose return type is a promise type, without arguments and without a callback this
// value. Returns the promise that it returns, or one rejected with what it throws.
Promise* web_webidl_invoke_promise_callback_without_arguments(CallbackType&);
}

}
