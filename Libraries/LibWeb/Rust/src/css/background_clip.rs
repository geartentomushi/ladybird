/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::css_enums::{background_box, keyword, keyword_to_background_box};
use crate::css::style_value::StyleValueData;

pub(crate) const BORDER_AREA: u8 = background_box::NAMES.len() as u8;
pub(crate) const BORDER_AREA_TEXT: u8 = BORDER_AREA + 1;

pub(crate) fn from_computed_value(value: &StyleValueData) -> u8 {
    match value {
        StyleValueData::Keyword {
            keyword: keyword::BORDER_AREA,
        } => BORDER_AREA,
        StyleValueData::Keyword { keyword } => {
            keyword_to_background_box(*keyword).expect("a computed background-clip keyword maps to a box")
        }
        StyleValueData::ValueList {
            values, separator: 0, ..
        } if matches!(values.as_slice(), [area, text]
                if matches!(area.data(), StyleValueData::Keyword { keyword: keyword::BORDER_AREA })
                    && matches!(text.data(), StyleValueData::Keyword { keyword: keyword::TEXT })) =>
        {
            BORDER_AREA_TEXT
        }
        _ => unreachable!("computed background-clip contains a keyword or keyword combination"),
    }
}

pub(crate) fn clips_to_text(clip: u8) -> bool {
    matches!(clip, background_box::TEXT | BORDER_AREA_TEXT)
}

pub(crate) fn clips_to_border_area(clip: u8) -> bool {
    matches!(clip, BORDER_AREA | BORDER_AREA_TEXT)
}
