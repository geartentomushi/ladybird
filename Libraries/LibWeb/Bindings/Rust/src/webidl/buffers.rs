/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

use libjs_rust::api::{ArrayBuffer, Gc, Must, Object, Value, Vm, detach_array_buffer};

use crate::bindings::conversions::{ArrayBufferView, BufferSource, buffer_source_type_of};

/// The union of WebIDL/Buffers.idl, whose members the bindings convert.
#[derive(Clone, Copy)]
pub(crate) enum AllowSharedBufferSource {
    ArrayBuffer(Gc<ArrayBuffer>),
    SharedArrayBuffer(Gc<ArrayBuffer>),
    ArrayBufferView(ArrayBufferView),
}

impl From<AllowSharedBufferSource> for BufferSource {
    fn from(source: AllowSharedBufferSource) -> Self {
        match source {
            AllowSharedBufferSource::ArrayBuffer(buffer) | AllowSharedBufferSource::SharedArrayBuffer(buffer) => {
                Self::ArrayBuffer(buffer)
            }
            AllowSharedBufferSource::ArrayBufferView(view) => view.into(),
        }
    }
}

/// https://webidl.spec.whatwg.org/#dfn-get-buffer-source-copy, for C++, which lends the buffer source, an ArrayBuffer,
/// a DataView or a typed array, and allocates the copy when this calls `allocate` with the context and the number of
/// bytes that the buffer source holds. Returns false, having copied nothing, if `allocate` returns null.
#[unsafe(no_mangle)]
pub extern "C" fn web_webidl_get_buffer_source_copy(
    buffer_source: NonNull<c_void>,
    context: *mut c_void,
    allocate: unsafe extern "C" fn(*mut c_void, usize) -> *mut u8,
) -> bool {
    // SAFETY: C++ lends a live object.
    let object = unsafe { Gc::<Object>::from_non_null(buffer_source.cast()) };
    let buffer_source = buffer_source_type_of(Value::from_object(object)).expect("C++ lends a buffer source");
    let extent = buffer_source.extent();

    // 7. If IsDetachedBuffer(jsArrayBuffer) is true, then return the empty byte sequence.
    if extent.buffer.is_detached() || extent.byte_length == 0 {
        return true;
    }

    // 8. Let bytes be a new byte sequence of length equal to length.
    // SAFETY: Allocating the copy neither runs script nor allocates a cell.
    let bytes = unsafe { allocate(context, extent.byte_length) };
    if bytes.is_null() {
        return false;
    }

    // OPTIMIZATION: The remaining steps copy the bytes one at a time, which this does in bulk, also for a shared buffer.
    // SAFETY: C++ allocated the bytes of the copy, which nothing else refers to yet, and which it did not initialize.
    let bytes = unsafe { ak::slice_from_raw_parts_mut(bytes.cast::<MaybeUninit<u8>>(), extent.byte_length) };
    extent.buffer.copy_to_uninitialized(extent.byte_offset, bytes);
    true
}

/// Overwrites the first `length` bytes of the buffer source that C++ lends, an ArrayBuffer, a DataView or a typed
/// array, with `bytes`. Returns false, having written nothing, if the buffer source holds fewer bytes, as a detached or
/// out-of-bounds one holds none.
#[unsafe(no_mangle)]
pub extern "C" fn web_webidl_write_to_buffer_source(
    buffer_source: NonNull<c_void>,
    bytes: *const u8,
    length: usize,
) -> bool {
    // SAFETY: C++ lends a live object.
    let object = unsafe { Gc::<Object>::from_non_null(buffer_source.cast()) };
    let buffer_source = buffer_source_type_of(Value::from_object(object)).expect("C++ lends a buffer source");
    let extent = buffer_source.extent();
    let available = if extent.buffer.is_detached() || extent.is_out_of_bounds {
        0
    } else {
        extent.byte_length
    };
    if length > available {
        return false;
    }
    if length > 0 {
        // SAFETY: C++ lends `length` bytes, which are not those of the buffer source.
        let bytes = unsafe { ak::slice_from_raw_parts(bytes, length) };
        extent.buffer.overwrite(extent.byte_offset, bytes);
    }
    true
}

/// Whether the buffer source that C++ lends, an ArrayBuffer, a DataView or a typed array, is detached.
#[unsafe(no_mangle)]
pub extern "C" fn web_webidl_buffer_source_is_detached(buffer_source: NonNull<c_void>) -> bool {
    // SAFETY: C++ lends a live object.
    let object = unsafe { Gc::<Object>::from_non_null(buffer_source.cast()) };
    let buffer_source = buffer_source_type_of(Value::from_object(object)).expect("C++ lends a buffer source");
    buffer_source.extent().buffer.is_detached()
}

/// Whether the ArrayBuffer that C++ lends is detached.
#[unsafe(no_mangle)]
pub extern "C" fn web_webidl_array_buffer_is_detached(array_buffer: NonNull<c_void>) -> bool {
    // SAFETY: C++ lends a live ArrayBuffer.
    unsafe { Gc::<ArrayBuffer>::from_non_null(array_buffer.cast()) }.is_detached()
}

/// Whether DetachArrayBuffer can detach the ArrayBuffer that C++ lends without a key, which is when its
/// [[ArrayBufferDetachKey]] is undefined.
#[unsafe(no_mangle)]
pub extern "C" fn web_webidl_array_buffer_is_detachable(array_buffer: NonNull<c_void>) -> bool {
    // SAFETY: C++ lends a live ArrayBuffer.
    unsafe { Gc::<ArrayBuffer>::from_non_null(array_buffer.cast()) }
        .detach_key()
        .is_undefined()
}

/// https://tc39.es/ecma262/#sec-detacharraybuffer, without a key, of the ArrayBuffer that C++ lends, which
/// web_webidl_array_buffer_is_detachable() said it can detach.
#[unsafe(no_mangle)]
pub extern "C" fn web_webidl_detach_array_buffer(array_buffer: NonNull<c_void>) {
    // SAFETY: C++ lends a live ArrayBuffer.
    let array_buffer = unsafe { Gc::<ArrayBuffer>::from_non_null(array_buffer.cast()) };
    detach_array_buffer(Vm::of_this_thread(), array_buffer, None).must();
}
