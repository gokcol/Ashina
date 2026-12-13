//! Convert physical PDF rows to logical text, retaining source offsets for
//! styles, search, clipboard extraction and hit testing.
use std::{ops::Range, sync::Arc};
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(crate) struct MarkedText {
    depth: usize,
    spans: Vec<(usize, Arc<str>)>,
}

impl MarkedText {
    pub fn begin(&mut self) {
        self.depth += 1;
    }
    pub fn actual(&mut self, bytes: &[u8]) {
        if bytes.len() > 131_074 {
            return;
        }
        if let Some(raw) = bytes.strip_prefix(&[0xfe, 0xff])
            && raw.len().is_multiple_of(2)
            && let Ok(text) = String::from_utf16(
                &raw.chunks_exact(2)
                    .map(|p| u16::from_be_bytes([p[0], p[1]]))
                    .collect::<Vec<_>>(),
            )
        {
            self.spans.push((self.depth, text.into()));
        }
    }
    pub fn end(&mut self) {
        if self.spans.last().is_some_and(|(d, _)| *d == self.depth) {
            self.spans.pop();
        }
        self.depth = self.depth.saturating_sub(1);
    }
    pub fn current(&self) -> Option<Arc<str>> {
        self.spans.last().map(|(_, s)| s.clone())
    }
}

// A single glyph's ToUnicode label is already logical (e.g. lam-alef).
// Normalize only that glyph before applying the inverse to the whole row.
pub(crate) fn physical_glyph(s: &str) -> std::borrow::Cow<'_, str> {
    if s.chars().nth(1).is_some() && strong_rtl(s) == Some(true) {
        return std::borrow::Cow::Owned(s.graphemes(true).rev().collect());
    }
    std::borrow::Cow::Borrowed(s)
}

/// Cheap script detection for the common case of a page without RTL
/// glyphs. Avoid allocating paragraph and level tables for those pages.
pub fn contains_rtl(s: &str) -> bool {
    !s.is_ascii()
        && s.chars()
            .any(|c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL))
}

pub fn strong_rtl(s: &str) -> Option<bool> {
    s.chars().find_map(|c| match bidi_class(c) {
        BidiClass::R | BidiClass::AL => Some(true),
        BidiClass::L => Some(false),
        _ => None,
    })
}

pub fn unsafe_to_edit(text: &str) -> bool {
    text.contains(['\u{fffd}', '\0', '\u{061c}', '\u{200e}', '\u{200f}'])
        || text.chars().any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'))
}

pub struct OrderedLine {
    pub text: String,
    /// Output grapheme range and the byte offset of its source.
    pub clusters: Vec<(Range<usize>, usize)>,
}

fn rearrange(s: &str, base: Option<Level>, separate_numbers: bool) -> OrderedLine {
    let parts: Vec<_> = s.grapheme_indices(true).collect();
    // When reversing a physical RTL row, European digits may follow a
    // Latin run visually even though the logical predecessor was Arabic.
    let classes: String = parts
        .iter()
        .map(|(_, g)| {
            let c = g.chars().next().unwrap();
            if separate_numbers && bidi_class(c) == BidiClass::EN {
                '١'
            } else {
                c
            }
        })
        .collect();
    let info = BidiInfo::new(&classes, base);
    let levels: Vec<_> = classes
        .char_indices()
        .map(|(i, _)| info.levels[i])
        .collect();
    let mut text = String::with_capacity(s.len());
    let mut clusters = Vec::with_capacity(parts.len());
    for i in BidiInfo::reorder_visual(&levels) {
        let (source, g) = parts[i];
        let start = text.len();
        let mut chars = g.chars();
        let c = chars.next().unwrap();
        text.push(if levels[i].is_rtl() {
            unicode_bidi_mirroring::get_mirrored(c).unwrap_or(c)
        } else {
            c
        });
        text.push_str(chars.as_str());
        clusters.push((start..text.len(), source));
    }
    OrderedLine { text, clusters }
}

/// Accept an inverse only if the forward transformation reproduces the
/// exact glyph sequence, including repeated characters and punctuation.
/// ActualText is a hint, never a substitute for unrelated visible content.
pub fn logical(visual: &str, actual: Option<&str>, first_rtl: Option<bool>) -> Option<OrderedLine> {
    if visual.is_empty()
        || visual.len() > 131_072
        || unsafe_to_edit(visual)
        || visual.contains(['\n', '\r'])
    {
        return None;
    }
    if let Some(s) = actual
        .filter(|s| s.len() == visual.len() && !unsafe_to_edit(s) && !s.contains(['\n', '\r']))
    {
        let forward = rearrange(s, None, false);
        // ToUnicode may retain the original code point of a mirrored
        // parenthesis even though the visible glyph was mirrored.
        let unmirrored = || {
            forward
                .clusters
                .iter()
                .map(|(r, i)| &s[*i..*i + r.len()])
                .collect::<String>()
        };
        if forward.text == visual
            || (s.len() == forward.text.len()
                && forward
                    .clusters
                    .iter()
                    .all(|(r, i)| s.get(*i..*i + r.len()).is_some())
                && unmirrored() == visual)
        {
            let mut clusters: Vec<_> = forward
                .clusters
                .into_iter()
                .map(|(r, offset)| (offset, r.start))
                .collect();
            clusters.sort_unstable();
            return Some(OrderedLine {
                text: s.into(),
                clusters: clusters
                    .iter()
                    .enumerate()
                    .map(|(i, &(start, source))| {
                        (start..clusters.get(i + 1).map_or(s.len(), |c| c.0), source)
                    })
                    .collect(),
            });
        }
    }
    let rtl = first_rtl.unwrap_or(true);
    for right in [rtl, !rtl] {
        for separate in [right, !right] {
            let candidate = rearrange(
                visual,
                Some(if right { Level::rtl() } else { Level::ltr() }),
                separate,
            );
            if rearrange(&candidate.text, None, false).text == visual {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverse_preserves_numbers_punctuation_and_graphemes() {
        for s in [
            "رقم 123 ABC",
            "تقرير جديد!",
            "שלום חבר",
            "שלום (123)",
            "ABC رقم",
            "رَقْم",
            "رقم ١٢٣",
            "שלום 42 ABC",
        ] {
            let visual = rearrange(s, None, false).text;
            assert_eq!(
                logical(&visual, None, strong_rtl(s))
                    .map(|l| l.text)
                    .as_deref(),
                Some(s),
                "{visual}"
            );
            assert_eq!(logical(&visual, Some(s), None).unwrap().text, s);
        }
        assert!(logical("x\u{fffd}", None, None).is_none());
    }
}
