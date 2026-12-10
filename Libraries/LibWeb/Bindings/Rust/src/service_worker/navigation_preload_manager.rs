/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::bindings::conversions::ByteString;

#[allow(dead_code, reason = "the C++ steps construct the promise result")]
pub(crate) struct NavigationPreloadState {
    pub(crate) enabled: bool,
    pub(crate) header_value: Option<ByteString>,
}
