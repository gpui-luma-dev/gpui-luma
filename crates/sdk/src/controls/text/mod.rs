//! Text family: fields plus the shared editing engine.

mod accessibility;
mod editing;
mod field;
mod paragraph;
mod paragraph_layout;
pub use paragraph_layout::TextDirection;

mod stacked;
mod state;
mod styled;
pub use styled::{
    StyledTextAreaTheme, StyledTextFieldTheme, input_metrics, input_typography, resolve_text_area, resolve_text_field,
    resolve_text_input,
};

pub mod textarea;
pub mod textfield;

/// Default clipboard paste budget for TextField and TextArea, in UTF-8 bytes.
/// Override per control with `max_clipboard_paste_bytes`; `None` keeps the full clipboard.
pub const DEFAULT_MAX_CLIPBOARD_PASTE_BYTES: usize = 1_048_576;

pub(crate) use editing::{FocusNavigation, cap_clipboard_paste, handle_key_down};
pub(crate) use state::{EditableTextPolicy, TextSelectionState, select_all};

/// The width a label takes when it is drawn as plain GPUI text, from its `shape_line` width.
///
/// Under a text layout provider plain text is laid out as a paragraph, whose width
/// is rounded up to a whole pixel, so a box sized to the exact shaped width is up to a pixel narrower than its label
/// and the label wraps or truncates. Rounding up here sizes the box for either layout; on the platform's text it
/// only adds the sub-pixel of slack. Use it wherever a box is sized from a `shape_line` width but holds plain text.
pub(crate) fn plain_text_width(shaped: f32) -> f32 {
    shaped.ceil()
}

#[cfg(test)]
mod plain_text_width_tests {
    use super::plain_text_width;

    #[test]
    fn plain_text_width_rounds_up_to_a_whole_pixel() {
        for (shaped, expected) in [(143.4, 144.0), (136.1, 137.0), (79.0, 79.0), (0.0, 0.0), (63.99, 64.0)] {
            assert_eq!(plain_text_width(shaped), expected, "{shaped}");
        }
    }
}
