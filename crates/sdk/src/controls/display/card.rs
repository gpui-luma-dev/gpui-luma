//! A passive card with an optional localized header and app-provided content.

use crate::infra::label::UiText;
use crate::style::{
    PartRead, StyleBinding,
    lss::{InlinePosition, PartId, Prop, Resolved},
};
use gpui::{AnyElement, Div, IntoElement, div, prelude::*, px};

/// The card's `.lss` values for one binding (the `card` control, with the look's variant and size).
#[derive(Clone)]
pub struct StyledCard {
    binding: StyleBinding,
}

impl StyledCard {
    pub fn new(binding: StyleBinding) -> Self {
        Self { binding }
    }

    /// The SDK alone.
    pub fn sdk() -> Self {
        Self::new(StyleBinding::sdk("card"))
    }

    /// The card's style for the binding's attributes and states (#433): the card draws from its parts.
    pub fn resolve(&self) -> std::sync::Arc<crate::style::lss::Resolved> {
        self.binding.resolve(&[], 1.0)
    }
}

/// A card drawn from `.lss`: an optional header (title, description) above body content. Looks keep their
/// own card elements; this is the SDK's.
pub struct Card {
    title: Option<UiText>,
    description: Option<UiText>,
    children: Vec<AnyElement>,
    styled: StyledCard,
}

impl Card {
    /// A card from the SDK's `.lss` alone.
    pub fn new() -> Self {
        Self { title: None, description: None, children: Vec::new(), styled: StyledCard::sdk() }
    }

    /// Set a literal or localized title. The description is optional.
    pub fn title(mut self, title: impl Into<UiText>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set a literal or localized description, with or without a title.
    pub fn description(mut self, description: impl Into<UiText>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Draw from `styled` (a look's binding, variant or size) instead of the SDK alone.
    pub fn styled(mut self, styled: StyledCard) -> Self {
        self.styled = styled;
        self
    }
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The standard header for SDK cards and looks. Each field resolves when the card is drawn.
pub fn header(style: &Resolved, title: Option<UiText>, description: Option<UiText>) -> Option<Div> {
    let block = |part: &'static str, text: UiText| {
        let part_style = style.part(PartId::new(part));
        let typography = part_style.typography(14., 20.);
        div()
            .debug_selector(move || format!("card-{part}"))
            .min_w(px(0.))
            .text_color(part_style.color("foreground"))
            .text_size(px(typography.size))
            .line_height(px(typography.line_height))
            .font_weight(typography.weight)
            .child(super::Message(text))
    };
    (title.is_some() || description.is_some()).then(|| {
        div()
            .debug_selector(|| "card-header".into())
            .w_full()
            .flex()
            .flex_col()
            .gap(px(style.root().number("header_gap")))
            .children(title.map(|text| block("title", text)))
            .children(description.map(|text| block("description", text)))
    })
}

/// Position a custom footer as one unit, leaving its internal layout to the app.
/// Resolve the card style with the app's current reading direction.
pub fn footer(style: &Resolved, content: impl IntoElement) -> Div {
    let left = style.root().get(Prop::new("footer_position")) == Some(InlinePosition::Left);
    div()
        .debug_selector(|| "card-footer".into())
        .w_full()
        .flex()
        .items_center()
        .when(!left, |row| row.justify_end())
        .child(content)
}

impl IntoElement for Card {
    type Element = Div;

    fn into_element(self) -> Div {
        let look = self.styled.resolve();
        let header = header(&look, self.title, self.description);
        let body = (!self.children.is_empty())
            .then(|| div().flex().flex_col().gap(px(look.root().number("body_gap"))).children(self.children));
        div()
            .flex()
            .flex_col()
            .gap(px(look.root().number("section_gap")))
            .p(px(look.root().number("padding_x")))
            .rounded(px(look.root().number("radius")))
            .when_some(look.root().painted("background"), |card, background| card.bg(background))
            .when_some(look.root().painted("border"), |card, border| {
                card.border(px(look.root().number("border_width"))).border_color(border)
            })
            .shadow(look.root().box_shadow())
            .when(!look.root().font_family_name().is_empty(), |card| card.font_family(look.root().font_family_name()))
            .text_color(look.root().color("foreground"))
            .text_size(px(look.root().typography(14.0, 20.0).size))
            .line_height(px(look.root().typography(14.0, 20.0).line_height))
            .font_weight(look.root().typography(14.0, 20.0).weight)
            .children(header)
            .children(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "test-support")]
    #[test]
    fn title_and_description_align_each_multiline_paragraph_to_the_app_language() {
        use crate::controls::text::parley::test_backend;
        use crate::infra::popup_placement::LayoutDirection;
        use gpui::{Context, Render, TestAppContext, TestDispatcher, Window};

        struct Example;
        impl Render for Example {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                // Opposite base directions catch accidentally reusing one alignment for both fields.
                div()
                    .w(px(300.))
                    .font(test_backend::font())
                    .underline()
                    .child(Card::new().title("Delivery preferences\nThursday").description("تفضيلات التوصيل\nالخميس"))
            }
        }

        let backend = test_backend::backend();
        let parley = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend.clone());
        parley.update(|cx| xgpui_parley::install_text_layout(backend, cx));
        for mut app in [TestAppContext::single(), parley] {
            let (_, cx) = app.add_window_view(|_, _| Example);
            for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
                cx.update(|_, cx| {
                    cx.set_global(direction);
                    cx.refresh_windows();
                });
                cx.run_until_parked();
                let description_top = cx.debug_bounds("card-description").unwrap().top();
                for part in ["card-title", "card-description"] {
                    let block = cx.debug_bounds(part).unwrap();
                    cx.update(|window, _| {
                        let bounds = block.scale(window.scale_factor());
                        // A font's underline can sit below the line box. Split the painted
                        // lines at the next field, and check the shorter last line of each.
                        let split = description_top.scale(window.scale_factor());
                        let line = window
                            .painted_underlines()
                            .into_iter()
                            .rfind(|line| (line.bounds.top() < split) == (part == "card-title"))
                            .expect("underlined header field")
                            .bounds;
                        assert!(line.top() > bounds.center().y);
                        let (actual, expected) = match direction {
                            LayoutDirection::LeftToRight => (line.left(), bounds.left()),
                            LayoutDirection::RightToLeft => (line.right(), bounds.right()),
                        };
                        assert!(
                            (f64::from(actual) - f64::from(expected)).abs() <= 1.,
                            "{part} {direction:?}: {line:?} in {bounds:?}"
                        );
                    });
                }
            }
        }
    }

    #[test]
    fn sdk_card_is_an_edged_panel_with_header_text() {
        let look = StyledCard::sdk().resolve();
        assert!(look.root().painted("background").is_some() && look.root().painted("border").is_some());
        assert!(
            look.part(PartId::new("title")).typography(14.0, 20.0).size
                > look.part(PartId::new("description")).typography(14.0, 20.0).size
        );
        assert!(
            look.root().number("padding_x") > 0.0
                && look.root().number("section_gap") > 0.0
                && look.root().number("header_gap") >= 2.0
        );
    }
}
