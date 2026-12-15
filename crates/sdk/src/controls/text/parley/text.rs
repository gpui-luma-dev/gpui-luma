//! Text helpers: paste capping, line breaks, UTF-16 offsets, graphemes and words.

use super::*;

/// Truncate pasted text to `max_bytes` UTF-8 bytes on a character boundary, as the SDK does.
pub(super) fn cap_paste(text: &str, max_bytes: Option<usize>) -> &str {
    let Some(mut end) = max_bytes.filter(|max| *max < text.len()) else {
        return text;
    };
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(super) fn at(byte_index: usize) -> ParagraphPosition {
    ParagraphPosition { byte_index, affinity: TextAffinity::Downstream }
}

/// Byte offset of a UTF-16 offset, clamped to the text.
pub(super) fn byte_from_utf16(text: &str, utf16: usize) -> usize {
    let mut count = 0;
    for (index, ch) in text.char_indices() {
        if count + ch.len_utf16() > utf16 {
            return index;
        }
        count += ch.len_utf16();
    }
    text.len()
}

/// Hard line break between the text area's independently laid out paragraphs.
pub(super) const LINE_SEPARATOR: char = '\n';

/// A single-line field stores no line breaks.
pub(super) fn single_line(text: &str) -> String {
    text.replace(['\r', '\n', '\u{2028}', '\u{2029}'], "")
}

/// A text area normalizes CRLF, CR, U+2028 and U+2029 to LF.
pub(super) fn multi_line(text: &str) -> String {
    text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n")
}

pub(super) fn previous_grapheme(text: &str, index: usize) -> usize {
    text.grapheme_indices(true).rev().find(|(start, _)| *start < index).map_or(0, |(start, _)| start)
}

pub(super) fn next_grapheme(text: &str, index: usize) -> usize {
    text.grapheme_indices(true).find(|(start, _)| *start > index).map_or(text.len(), |(start, _)| start)
}

pub(super) fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// Start of the word before `index` (skipping separators), as on macOS Option-Left.
pub(super) fn previous_word(text: &str, index: usize) -> usize {
    text.split_word_bound_indices()
        .rev()
        .find(|(start, segment)| *start < index && is_word(segment))
        .map_or(0, |(start, _)| start)
}

/// End of the word after `index` (skipping separators), as on macOS Option-Right.
pub(super) fn next_word(text: &str, index: usize) -> usize {
    text.split_word_bound_indices()
        .find(|(start, segment)| start + segment.len() > index && is_word(segment))
        .map_or(text.len(), |(start, segment)| start + segment.len())
}

/// The word (or separator run) containing `index`, for double-click.
pub(super) fn word_at(text: &str, index: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .find(|(start, segment)| index < start + segment.len())
        .or_else(|| text.split_word_bound_indices().next_back())
        .map_or(0..0, |(start, segment)| start..start + segment.len())
}
