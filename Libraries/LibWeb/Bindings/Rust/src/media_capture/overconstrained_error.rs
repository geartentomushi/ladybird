/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use core::ffi::c_void;

use ak::Utf16String;

use crate::bindings::conversions::CppInterface;
use crate::bindings::{CallContext, WebIdlResult};

unsafe extern "C" {
    fn web_media_capture_overconstrained_error_constraint(error: *mut c_void) -> usize;
}

pub(crate) fn constraint(this: &CppInterface, _: &mut CallContext) -> WebIdlResult<Utf16String> {
    // SAFETY: The receiver is an OverconstrainedError and the export transfers its string reference.
    Ok(unsafe {
        Utf16String::from_raw_owned(web_media_capture_overconstrained_error_constraint(
            this.cell_ptr().as_ptr(),
        ))
    })
}
