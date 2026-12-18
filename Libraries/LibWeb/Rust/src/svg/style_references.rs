/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::computed_value_types::{ComputedSvgPaint, SVG_PAINT_URL};
use crate::css::style_value::{RetainedString, StyleValueData};
use crate::painting::style_queries::handle_value;

/// The URL `value` holds, where it is a `url()`.
fn url_of(value: &StyleValueData) -> Option<&RetainedString> {
    match value {
        StyleValueData::Url(payload) => Some(&payload.url),
        _ => None,
    }
}

/// The URL the paint `paint` names, where it names one.
pub(crate) fn paint_url(paint: &ComputedSvgPaint) -> Option<&RetainedString> {
    if paint.kind != SVG_PAINT_URL {
        return None;
    }
    let url = handle_value(&paint.url).and_then(url_of);
    assert!(url.is_some(), "a url paint holds a url");
    url
}

/// The decoded fragment identifier `fragment`, the text after the `#` of a URL.
pub(crate) fn decode_fragment_identifier(fragment: &[u16]) -> Vec<u16> {
    if !fragment.contains(&u16::from(b'%')) {
        return fragment.to_vec();
    }
    // NB: A lone surrogate is encoded as the three bytes its code point would take, which the UTF-8 decoder below
    //     replaces with one U+FFFD each, as SVG::decode_fragment_identifier() does.
    let mut encoded = Vec::with_capacity(fragment.len());
    for code_point in char::decode_utf16(fragment.iter().copied()) {
        match code_point {
            Ok(code_point) => encoded.extend_from_slice(code_point.encode_utf8(&mut [0; 4]).as_bytes()),
            Err(error) => {
                let surrogate = error.unpaired_surrogate();
                encoded.extend([
                    0xe0 | (surrogate >> 12) as u8,
                    0x80 | ((surrogate >> 6) & 0x3f) as u8,
                    0x80 | (surrogate & 0x3f) as u8,
                ]);
            }
        }
    }
    let decoded = liburl_rust::url::percent_decode_bytes(&encoded);
    String::from_utf8_lossy(&decoded).encode_utf16().collect()
}
