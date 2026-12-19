//! Display elements styled by `.lss` (issue #285): badge, card, and the color controls' chrome. Looks render them; the
//! SDK declares their properties and defaults and reads them.

use crate::infra::label::{ReadingDirection, UiText};
use crate::infra::popup_placement::LayoutDirection;
use gpui::{IntoElement, RenderOnce, div, prelude::*, px};

pub mod avatar;
pub mod badge;
pub mod callout;
pub mod card;
pub mod color_chrome;
pub mod segmented;

/// Resolve and align each wrapping message independently, including mixed-script headers.
#[derive(IntoElement)]
pub(crate) struct Message(pub(crate) UiText);

impl RenderOnce for Message {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let text = self.0.resolve(cx);
        // GPUI's flat lines use physical edges. Parley maps left/right to paragraph
        // start/end, so RTL paragraphs need the opposite value for the same edge.
        let rtl_paragraph = window.text_system().paragraph_support().supports_bidi()
            && unicode_bidi::get_base_direction_full(text.as_ref()) == unicode_bidi::Direction::Rtl;
        let align_right = ReadingDirection::of(cx) == LayoutDirection::RightToLeft;
        let block = div().min_w(px(0.)).whitespace_normal();
        let block = if align_right != rtl_paragraph {
            block.text_right()
        } else {
            block.text_left()
        };
        block.child(text)
    }
}
