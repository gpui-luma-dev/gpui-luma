//! A passive, localized message with an optional icon aligned to its first line.

use crate::controls::button::ControlIcon;
use crate::infra::label::{ReadingDirection, UiText};
use crate::infra::popup_placement::LayoutDirection;
use crate::style::{
    PartRead, StyleBinding,
    lss::{InlinePosition, Prop},
};
use gpui::{Div, IntoElement, RenderOnce, div, prelude::*, px};

/// The callout's `.lss` values for one binding (the `callout` control).
#[derive(Clone)]
pub struct StyledCallout {
    binding: StyleBinding,
}

impl StyledCallout {
    pub fn new(binding: StyleBinding) -> Self {
        Self { binding }
    }

    /// The SDK alone.
    pub fn sdk() -> Self {
        Self::new(StyleBinding::sdk("callout"))
    }

    /// The callout's style for the binding's attributes and states (#433): the callout draws from its parts.
    pub fn resolve(&self) -> std::sync::Arc<crate::style::lss::Resolved> {
        self.binding.resolve(&[], 1.0)
    }
}

/// A tinted strip with a single, wrapping message.
pub struct Callout {
    text: UiText,
    icon: Option<ControlIcon>,
    styled: StyledCallout,
}

impl Callout {
    /// Display a literal or localized message, resolved at render time.
    pub fn new(text: impl Into<UiText>) -> Self {
        Self { text: text.into(), icon: None, styled: StyledCallout::sdk() }
    }

    /// Show a decorative icon on the side specified by the stylesheet.
    pub fn icon(mut self, icon: impl Into<ControlIcon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Draw from `styled` (a look's binding or variant) instead of the SDK alone.
    pub fn styled(mut self, styled: StyledCallout) -> Self {
        self.styled = styled;
        self
    }
}

impl IntoElement for Callout {
    type Element = Div;

    fn into_element(self) -> Div {
        let resolved = self.styled.resolve();
        let root = resolved.root();
        let typography = root.typography(14., 20.);
        div()
            .px(px(root.number("padding_x")))
            .py(px(root.number("padding_y")))
            .rounded(px(root.number("radius")))
            .bg(root.color("background"))
            .text_color(root.color("foreground"))
            .text_size(px(typography.size))
            .line_height(px(typography.line_height))
            .child(CalloutContent(self))
    }
}

// Keep the frame a Div for look-specific refinements. The row needs the current app language.
#[derive(IntoElement)]
struct CalloutContent(Callout);

impl RenderOnce for CalloutContent {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let Callout { text, icon, styled } = self.0;
        let direction = ReadingDirection::of(cx);
        let resolved = styled.binding.reading_direction(direction).resolve(&[], 1.);
        let root = resolved.root();
        let icon_right = root.get(Prop::new("icon_position")) == Some(InlinePosition::Right);
        let text = text.resolve(cx);
        // GPUI's flat lines use physical edges. Parley maps left/right to paragraph
        // start/end, so RTL paragraphs need the opposite value for the same edge.
        let rtl_paragraph = window.text_system().paragraph_support().supports_bidi()
            && unicode_bidi::get_base_direction_full(text.as_ref()) == unicode_bidi::Direction::Rtl;
        let align_right = direction == LayoutDirection::RightToLeft;
        let message = div()
            .debug_selector(|| "callout-text".into())
            .min_w(px(0.))
            .flex_1()
            .whitespace_normal()
            .map(|message| {
                if align_right != rtl_paragraph {
                    message.text_right()
                } else {
                    message.text_left()
                }
            })
            .child(text);
        div()
            .flex()
            .items_start()
            .gap(px(root.number("gap")))
            .when(icon_right, |row| row.flex_row_reverse())
            .when_some(icon, |row, icon| {
                let path = match icon {
                    ControlIcon::Lucide(icon) => icon.asset_path().into(),
                    ControlIcon::SvgPath(path) => path,
                };
                row.child(
                    div().flex_none().flex().items_center().min_h(px(root.typography(14., 20.).line_height)).child(
                        gpui::svg()
                            .debug_selector(|| "callout-icon".into())
                            .path(path)
                            .size(px(root.number("icon_size")))
                            .text_color(root.color("foreground")),
                    ),
                )
            })
            .child(message)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod element_tests {
    use gpui::{Context, Render, TestAppContext, Window};

    use super::*;

    struct Harness {
        icon: bool,
    }

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let callout = Callout::new("Shipping delays may apply.");
            let callout = if self.icon {
                callout.icon(lucide_svg_static::Icon::Info)
            } else {
                callout
            };
            div().w(px(400.)).child(div().debug_selector(|| "callout".into()).child(callout))
        }
    }

    // Measure the short final line against the text box, so a full first line cannot mask misalignment.
    #[test]
    fn multiline_message_follows_the_language_even_with_the_icon_fixed_left() {
        use crate::style::lss::{Overrides, PartId};
        struct Example;
        impl Render for Example {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let overrides = Overrides::new().set(PartId::ROOT, Prop::new("icon_position"), InlinePosition::Left);
                let style = StyledCallout::new(StyleBinding::sdk("callout").overrides(overrides));
                let message = UiText::localized(|cx| match ReadingDirection::of(cx) {
                    LayoutDirection::LeftToRight => "Delivery update\nDetails".into(),
                    LayoutDirection::RightToLeft => "حالة التوصيل\nتفاصيل".into(),
                });
                div()
                    .w(px(320.))
                    .font(crate::controls::text::parley::test_backend::font())
                    .underline()
                    .child(Callout::new(message).icon(lucide_svg_static::Icon::Info).styled(style))
            }
        }
        let backend = crate::controls::text::parley::test_backend::backend();
        let parley = TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, backend.clone());
        parley.update(|cx| xgpui_parley::install_text_layout(backend, cx));
        for mut app in [TestAppContext::single(), parley] {
            let (_, cx) = app.add_window_view(|_, _| Example);
            for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
                cx.update(|_, cx| {
                    cx.set_global(direction);
                    cx.refresh_windows();
                });
                cx.run_until_parked();
                let icon = cx.debug_bounds("callout-icon").unwrap();
                let text = cx.debug_bounds("callout-text").unwrap();
                assert!(icon.right() < text.left());
                assert!(icon.center().y < text.center().y);
                cx.update(|window, _| {
                    let bounds = text.scale(window.scale_factor());
                    let lines = window.painted_underlines();
                    let last = lines.last().expect("underlined final line").bounds;
                    assert!(last.top() > bounds.center().y);
                    let (actual, expected) = match direction {
                        LayoutDirection::LeftToRight => (last.left(), bounds.left()),
                        LayoutDirection::RightToLeft => (last.right(), bounds.right()),
                    };
                    assert!(
                        (f64::from(actual) - f64::from(expected)).abs() <= 1.,
                        "{direction:?}: {last:?} in {bounds:?}"
                    );
                });
            }
        }
    }

    /// The SDK callout paints its tinted strip, and an icon takes its size and gap ahead of the text (#397).
    #[test]
    fn paints_its_strip_and_leads_with_the_icon() {
        let look = StyledCallout::sdk().resolve();
        let mut app = TestAppContext::single();
        let (view, cx) = app.add_window_view(|_, _| Harness { icon: false });
        cx.run_until_parked();
        let painted = cx.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .any(|quad| quad.background == gpui::Background::from(look.root().color("background")))
        });
        assert!(painted, "the strip is painted");
        let plain = cx.debug_bounds("callout").expect("the callout is drawn");
        view.update(cx, |view, cx| {
            view.icon = true;
            cx.notify();
        });
        cx.run_until_parked();
        let with_icon = cx.debug_bounds("callout").expect("the callout is drawn");
        let text = cx.debug_bounds("callout-text").expect("the text is drawn");
        assert_eq!(with_icon.size.width, plain.size.width, "the icon goes inside the strip");
        assert!(
            text.left()
                >= with_icon.left()
                    + px(look.root().number("padding_x") + look.root().number("icon_size") + look.root().number("gap")),
            "the text starts after the icon: {text:?} in {with_icon:?}"
        );
    }
}
