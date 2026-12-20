use gpui::{Hsla, IntoElement, div, prelude::*, px};

use crate::infra::label::{Message, UiText};
use crate::theme::LumaTypography;

/// A caption that wraps and aligns to the current reading direction.
/// Supply a literal or a localized message. Name the input separately for accessibility.
pub fn field_label(text: impl Into<UiText>, color: Hsla) -> impl IntoElement {
    let style = LumaTypography::default().text.caption;

    div()
        .min_w(px(0.))
        .text_size(px(style.size))
        .line_height(px(style.line_height))
        .font_weight(style.weight)
        .text_color(color)
        .child(Message(text.into()))
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::infra::popup_placement::{LayoutDirection, layout_direction, set_layout_direction};
    use crate::theme::stylesheet::SharedGeometry;
    use gpui::{Context, Render, TestAppContext, Window};

    #[test]
    fn localized_caption_wraps_and_realigns_above_the_same_control() {
        struct Chrome {
            body_text: Hsla,
        }
        struct Form(UiText);
        impl Render for Form {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let chrome = Chrome { body_text: gpui::black() };
                let input = div().debug_selector(|| "input".into()).h(px(24.));
                crate::form_field!(self.0.clone(), chrome; input)
                    .debug_selector(|| "field".into())
                    .w(px(130.))
                    .underline()
            }
        }

        let mut app = TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| {
            Form(UiText::localized(|cx| match layout_direction(cx) {
                LayoutDirection::LeftToRight => "Email".into(),
                LayoutDirection::RightToLeft => "عنوان البريد الإلكتروني لتلقي إشعارات الحساب\nاختياري".into(),
            }))
        });
        let line_height = LumaTypography::default().text.caption.line_height;
        for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft, LayoutDirection::LeftToRight] {
            cx.update(|_, cx| {
                set_layout_direction(direction, cx);
                cx.refresh_windows();
            });
            cx.run_until_parked();
            let field = cx.debug_bounds("field").unwrap();
            let input = cx.debug_bounds("input").unwrap();
            let caption = input.top() - field.top() - px(SharedGeometry::sdk().form_field_gap);
            let rtl = direction == LayoutDirection::RightToLeft;
            // The first paragraph must wrap on its own before the explicit last line.
            if rtl {
                assert!(caption > px(2. * line_height + 1.), "{caption:?}");
            } else {
                assert!((caption - px(line_height)).abs() <= px(1.), "{caption:?}");
            }
            assert_eq!(input.size.width, field.size.width);
            cx.update(|window, _| {
                let bounds = field.scale(window.scale_factor());
                // Measure the short final paragraph independently of soft-wrap decoration widths.
                let last = window.painted_underlines().into_iter().next_back().unwrap().bounds;
                let offset = if rtl {
                    bounds.right() - last.right()
                } else {
                    last.left() - bounds.left()
                };
                assert!(f64::from(offset).abs() <= 1., "{direction:?}: {last:?} in {bounds:?}");
            });
        }
    }
}
