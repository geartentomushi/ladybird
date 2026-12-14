/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::css::computed_value_views::ComputedValuesView;
use crate::css::css_enums::{display_internal, keyword, text_orientation, writing_mode};
use crate::css::css_pixels::CssPixels;
use crate::css::property_metadata::property_id;
use crate::css::style_value::StyleValueData;
use crate::layout::text_chunker::GraphemeSegmenter;
use icu_normalizer::DecomposingNormalizer;
use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};
use libgfx_rust::font::{FontHandle, emoji_presentation_for_code_point};
use libgfx_rust::text_layout::{
    GlyphBuffer, ShapedText, TextType, glyph_ink_bounding_box, glyph_run_ink_bounding_box, shape_text,
};

pub(crate) const SCALE: f32 = 0.5;
// Each placement records its own glyphs, so bound the size of an author-supplied mark.
const MAX_MARK_CODE_UNITS: usize = 256;

pub(crate) struct Mark<'a> {
    pub text: &'a [u16],
    pub under: bool,
    pub upright: bool,
}

pub(crate) struct UprightInk {
    pub cross: (f32, f32),
    pub inline_center: f32,
}

pub(crate) fn uses_auto_position(style: ComputedValuesView<'_>) -> bool {
    matches!(
        style.text_emphasis_value(property_id::TEXT_EMPHASIS_POSITION),
        Some(StyleValueData::Keyword { keyword: keyword::AUTO })
    )
}

impl<'a> Mark<'a> {
    pub(crate) fn for_style(style: ComputedValuesView<'a>, auto_under: bool) -> Option<Self> {
        let mode = style.writing_mode();
        let value = style.text_emphasis_value(property_id::TEXT_EMPHASIS_STYLE)?;
        let text = match value {
            StyleValueData::String { string, .. } => {
                let text = string.units();
                first_mark_grapheme(text)?
            }
            value => {
                let (open, shape) = match value {
                    StyleValueData::Keyword { keyword } => (false, *keyword),
                    StyleValueData::ValueList { values, .. } => {
                        let [fill, shape] = values.as_slice() else { return None };
                        let Some(StyleValueData::Keyword { keyword }) = shape.optional_data() else {
                            return None;
                        };
                        (
                            matches!(
                                fill.optional_data(),
                                Some(StyleValueData::Keyword { keyword: keyword::OPEN })
                            ),
                            *keyword,
                        )
                    }
                    _ => return None,
                };
                match (open, shape) {
                    (false, keyword::DOT) => &[0x2022],
                    (true, keyword::DOT) => &[0x25e6],
                    (false, keyword::CIRCLE) => &[0x25cf],
                    (true, keyword::CIRCLE) => &[0x25cb],
                    (false, keyword::DOUBLE_CIRCLE) => &[0x25c9],
                    (true, keyword::DOUBLE_CIRCLE) => &[0x25ce],
                    (false, keyword::TRIANGLE) => &[0x25b2],
                    (true, keyword::TRIANGLE) => &[0x25b3],
                    (false, keyword::SESAME) => &[0xfe45],
                    (true, keyword::SESAME) => &[0xfe46],
                    _ => return None,
                }
            }
        };
        let position = style.text_emphasis_value(property_id::TEXT_EMPHASIS_POSITION);
        let (horizontal, vertical) = match position {
            Some(StyleValueData::ValueList { values, .. }) => {
                let [horizontal, vertical] = values.as_slice() else {
                    return None;
                };
                (horizontal.optional_data(), vertical.optional_data())
            }
            position => (position, None),
        };
        let under = match mode {
            writing_mode::HORIZONTAL_TB => {
                auto_under
                    || matches!(
                        horizontal,
                        Some(StyleValueData::Keyword {
                            keyword: keyword::UNDER
                        })
                    )
            }
            _ => {
                let left = matches!(vertical, Some(StyleValueData::Keyword { keyword: keyword::LEFT }));
                // Sideways-lr turns the glyphs counterclockwise, so their descent faces right.
                left ^ (mode == writing_mode::SIDEWAYS_LR)
            }
        };
        let upright = matches!(mode, writing_mode::VERTICAL_RL | writing_mode::VERTICAL_LR)
            && style.text_orientation() != text_orientation::SIDEWAYS;
        Some(Self { text, under, upright })
    }

    pub(crate) fn font(&self, style: ComputedValuesView<'_>) -> FontHandle {
        let mut chars = char::decode_utf16(self.text.iter().copied())
            .map(|ch| u32::from(ch.unwrap_or(char::REPLACEMENT_CHARACTER)));
        let code_point = chars.next().expect("nonempty emphasis mark");
        let presentation = emoji_presentation_for_code_point(code_point, chars.next(), chars.next());
        style
            .frozen_font_list()
            .font_for_code_point(code_point, presentation)
            .scaled(SCALE)
    }

    pub(crate) fn shape(&self, font: &FontHandle) -> ShapedText {
        shape_text(font, self.text, TextType::Common, 0.0, 0.0, 0.0, Default::default())
    }

    pub(crate) fn upright_ink(&self, font: &FontHandle, shape: &ShapedText) -> Option<UprightInk> {
        if !self.upright {
            return None;
        }
        let [left, top, width, height] = glyph_run_ink_bounding_box(font, shape.glyphs(), 1.0);
        (width > 0.0).then_some(UprightInk {
            cross: (left - shape.width() / 2.0, width),
            inline_center: top + height / 2.0,
        })
    }

    pub(crate) fn cross_offset(
        &self,
        base_extent: CssPixels,
        metrics: &Metrics,
        upright_ink: Option<(f32, f32)>,
    ) -> CssPixels {
        if self.upright {
            let center = base_extent + self.upright_cross_extents(metrics, upright_ink).0;
            return if self.under { center } else { -center };
        }
        if self.under {
            base_extent + metrics.ascent
        } else {
            -base_extent - metrics.descent
        }
    }

    fn upright_cross_extents(&self, metrics: &Metrics, ink: Option<(f32, f32)>) -> (CssPixels, CssPixels) {
        let half_height = (metrics.ascent + metrics.descent) / 2;
        let (left, right) = ink.map_or((0.0, 0.0), |(left, width)| (-left, left + width));
        let (near, far) = if self.under { (right, left) } else { (left, right) };
        (
            half_height.max(CssPixels::nearest_value_for_f32(near)),
            half_height.max(CssPixels::nearest_value_for_f32(far)),
        )
    }

    pub(crate) fn cross_size(&self, metrics: &Metrics, upright_ink: Option<(f32, f32)>) -> CssPixels {
        if !self.upright {
            return metrics.ascent + metrics.descent;
        }
        let (near, far) = self.upright_cross_extents(metrics, upright_ink);
        (near + far).ceil()
    }
}

#[cfg(test)]
mod upright_mark_tests {
    use super::{CssPixels, Mark, Metrics};

    #[test]
    fn upright_mark_offsets_use_the_near_ink_edge() {
        let px = CssPixels::from_integer;
        let metrics = Metrics {
            ascent: px(5),
            descent: px(1),
        };
        let mut mark = Mark {
            text: &[b'x' as u16],
            upright: true,
            under: false,
        };
        assert_eq!(mark.cross_offset(px(12), &metrics, Some((-5.0, 18.0))), px(-17));
        mark.under = true;
        assert_eq!(mark.cross_offset(px(12), &metrics, Some((-5.0, 18.0))), px(25));
    }

    #[test]
    fn asymmetric_upright_ink_fits_in_reserved_space() {
        let px = CssPixels::from_integer;
        let metrics = Metrics {
            ascent: px(12),
            descent: px(4),
        };
        let mut mark = Mark {
            text: &[b'x' as u16],
            upright: true,
            under: false,
        };
        let ink = Some((-2.0, 20.0));
        assert_eq!(mark.cross_size(&metrics, ink), px(26));
        assert_eq!(mark.cross_offset(px(0), &metrics, ink), px(-8));
        mark.under = true;
        assert_eq!(mark.cross_size(&metrics, ink), px(26));
        assert_eq!(mark.cross_offset(px(0), &metrics, ink), px(18));
    }
}

fn first_mark_grapheme(text: &[u16]) -> Option<&[u16]> {
    bounded_first_mark_grapheme(text, |prefix| {
        super::text_chunker::GraphemeSegmenter::new(prefix).next_boundary(0, false)
    })
}

fn bounded_first_mark_grapheme(text: &[u16], first_boundary: impl FnOnce(&[u16]) -> Option<usize>) -> Option<&[u16]> {
    let prefix = &text[..text.len().min(MAX_MARK_CODE_UNITS + 2)];
    let end = first_boundary(prefix)?;
    (0 < end && end <= MAX_MARK_CODE_UNITS).then(|| &text[..end])
}

#[cfg(test)]
mod string_mark_tests {
    use super::{MAX_MARK_CODE_UNITS, bounded_first_mark_grapheme, first_mark_grapheme};

    #[test]
    fn string_mark_limits_the_first_grapheme_without_truncating_it() {
        let text = vec![u16::from(b'a'); MAX_MARK_CODE_UNITS * 2];
        assert_eq!(
            bounded_first_mark_grapheme(&text, |_| Some(MAX_MARK_CODE_UNITS)),
            Some(&text[..MAX_MARK_CODE_UNITS]),
        );
        assert_eq!(
            bounded_first_mark_grapheme(&text, |prefix| {
                assert_eq!(prefix.len(), MAX_MARK_CODE_UNITS + 2);
                Some(MAX_MARK_CODE_UNITS + 1)
            }),
            None,
        );
        assert_eq!(first_mark_grapheme(&text), Some(&text[..1]));
    }
}

pub(crate) fn base_font_extent(
    style: ComputedValuesView<'_>,
    font: &FontHandle,
    glyphs: &GlyphBuffer,
    under: bool,
    upright: bool,
) -> CssPixels {
    let metric = super::line_builder::font_metric_in_whole_pixels;
    let primary = if under {
        style.font_descent()
    } else {
        style.font_ascent()
    };
    if !upright
        && (style.writing_mode() != writing_mode::HORIZONTAL_TB
            || font == style.frozen_font_list().first_available_font())
    {
        return metric(primary);
    }
    // Upright glyphs can protrude past the primary font's cross-axis metrics.
    let ink = if upright {
        let [left, _, width, _] = glyph_ink_bounding_box(
            font,
            glyphs.placed().map(|mut placed| {
                placed.x = -placed.glyph.advance / 2.0;
                placed.y = 0.0;
                placed
            }),
            1.0,
        );
        if width <= 0.0 {
            return metric(primary);
        }
        let center = (metric(style.font_ascent()) - metric(style.font_descent())).to_float() / 2.0;
        if under { -center - left } else { center + left + width }
    } else {
        let [_, top, _, height] = glyph_run_ink_bounding_box(font, glyphs, 1.0);
        if height <= 0.0 {
            return metric(primary);
        }
        if under { top + height } else { -top }
    };
    metric(primary).max(CssPixels::nearest_value_for_f32(ink).ceil())
}

pub(crate) struct Metrics {
    pub ascent: CssPixels,
    pub descent: CssPixels,
}

impl Metrics {
    pub(crate) fn new(font: &FontHandle) -> Self {
        let facts = font.facts();
        let metric = super::line_builder::font_metric_in_whole_pixels;
        let half_gap = metric(facts.line_gap) / 2;
        Self {
            ascent: metric(facts.ascent) + half_gap,
            descent: metric(facts.descent) + half_gap,
        }
    }
}

pub(crate) fn is_ruby_annotation(style: ComputedValuesView<'_>) -> bool {
    matches!(
        style.display().internal,
        display_internal::RUBY_TEXT | display_internal::RUBY_TEXT_CONTAINER
    )
}

pub(crate) fn has_markable_grapheme(text: &[u16]) -> bool {
    markable_graphemes(text).next().is_some()
}

pub(crate) fn markable_graphemes(text: &[u16]) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let segmenter = GraphemeSegmenter::new(text);
    let mut start = 0;
    std::iter::from_fn(move || {
        let end = segmenter.next_boundary(start, false)?;
        let range = start..end;
        start = end;
        Some(range)
    })
    .filter(move |range| can_mark(&text[range.clone()]))
}

pub(crate) fn can_mark(cluster: &[u16]) -> bool {
    let mut chars = char::decode_utf16(cluster.iter().copied());
    let Some(Ok(first)) = chars.next() else { return false };
    if first.is_ascii_alphanumeric() {
        return true;
    }
    let categories = CodePointMapData::<GeneralCategory>::new();
    let category = categories.get(first);
    if GeneralCategoryGroup::Separator.contains(category) {
        return chars
            .flatten()
            .any(|ch| GeneralCategoryGroup::Mark.contains(categories.get(ch)));
    }
    if GeneralCategoryGroup::Punctuation.contains(category) {
        // https://drafts.csswg.org/css-text-decor-4/#text-emphasis-style-property
        let mut normalized = DecomposingNormalizer::new_nfkd().normalize_iter(std::iter::once(first));
        return normalized.next().is_some_and(|ch| "#%‰‱٪؉؊&⁊@§¶⁋⁓〽".contains(ch)) && normalized.next().is_none();
    }
    !matches!(
        category,
        GeneralCategory::Control | GeneralCategory::Format | GeneralCategory::Unassigned
    )
}

#[cfg(test)]
mod tests {
    use super::{can_mark, has_markable_grapheme};

    #[test]
    fn finds_no_emphasis_ink_in_runs_without_markable_graphemes() {
        for text in ["", " .(!", " \r\n"] {
            assert!(
                !has_markable_grapheme(&text.encode_utf16().collect::<Vec<_>>()),
                "{text:?}"
            );
        }
        for text in [".a(", " #!"] {
            assert!(
                has_markable_grapheme(&text.encode_utf16().collect::<Vec<_>>()),
                "{text:?}"
            );
        }
    }

    #[test]
    fn skips_spaces_controls_and_most_punctuation() {
        for text in [
            " ",
            "\u{3000}",
            "。",
            "（",
            "\u{200b}",
            "\u{0378}",
            " \u{200c}",
            " \u{e0061}",
        ] {
            assert!(!can_mark(&text.encode_utf16().collect::<Vec<_>>()), "{text:?}");
        }
        for text in ["漢", "#", "＃", " \u{301}"] {
            assert!(can_mark(&text.encode_utf16().collect::<Vec<_>>()), "{text:?}");
        }
    }
}
