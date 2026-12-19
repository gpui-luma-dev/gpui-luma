//! Text helpers for paste capping, line breaks and UTF-16 offsets.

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
