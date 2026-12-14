/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::ffi::c_void;
use core::ptr::NonNull;

use ak::Utf16String;

use crate::bindings::WebIdlResult;
use crate::bindings::conversions::CppInterface;
use crate::bindings::interface::ConstructedCppCell;
use crate::bindings::world::BrandedCallContext;

unsafe extern "C" {
    fn web_media_capture_overconstrained_error_create(constraint: usize, message: usize) -> *mut c_void;
    fn web_media_capture_overconstrained_error_constraint(error: *mut c_void) -> usize;
}

pub(crate) fn construct(
    _: &BrandedCallContext<'_>,
    constraint: Utf16String,
    message: Utf16String,
) -> WebIdlResult<ConstructedCppCell> {
    // SAFETY: The export borrows both strings for the duration of the call.
    let error =
        unsafe { web_media_capture_overconstrained_error_create(constraint.raw_identity(), message.raw_identity()) };
    Ok(ConstructedCppCell(
        NonNull::new(error).expect("LibWeb creates the error"),
    ))
}

pub(crate) fn constraint(this: &CppInterface, _: &BrandedCallContext<'_>) -> WebIdlResult<Utf16String> {
    // SAFETY: The receiver is an OverconstrainedError and the export transfers its string reference.
    Ok(unsafe {
        Utf16String::from_raw_owned(web_media_capture_overconstrained_error_constraint(
            this.cell_ptr().as_ptr(),
        ))
    })
}
