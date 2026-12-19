//! Shadcn card surface: a look-layer styled container, not an SDK control.

use std::sync::Arc;

use gpui::AnyElement;
use gpui::App;
use gpui::AppContext;
use gpui::BoxShadow;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Hsla;
use gpui::IntoElement;
use gpui::Render;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use crate::size::ShadcnSize;
use xgpui_luma::controls::card;
use xgpui_luma::infra::label::{ReadingDirection, UiText};
use xgpui_luma::infra::popup_placement::LayoutDirection;
use xgpui_luma::style::lss::Resolved;
use xgpui_luma::theme::LumaTextStyle;
use xgpui_luma::theme::observe_theme_revision;

use crate::look::ShadcnLook;

struct CardLook {
    style: Arc<Resolved>,
    pub background: Hsla,
    pub border: Hsla,
    pub body_color: Hsla,
    pub shadow: Vec<BoxShadow>,
    pub radius: f32,
    pub padding: f32,
    pub section_gap: f32,
    pub body_gap: f32,
    pub body: LumaTextStyle,
    pub font_family: SharedString,
}

/// The card from `.lss` (`style/card.lss`) at `size`.
fn card_look(theme: &ShadcnLook, size: ShadcnSize, direction: LayoutDirection) -> CardLook {
    let look = theme.clone();
    let binding = xgpui_luma::style::StyleBinding::new(
        "card",
        xgpui_luma::style::ThemeSource::Live(Arc::new(move || look.style_theme())),
    );
    let binding = if size != ShadcnSize::Md {
        binding.attr("size", size.key())
    } else {
        binding
    };
    use xgpui_luma::style::PartRead;
    let resolved = card::StyledCard::new(binding.reading_direction(direction)).resolve();
    let card = resolved.root();
    CardLook {
        background: card.color("background"),
        border: card.color("border"),
        body_color: card.color("foreground"),
        shadow: card.box_shadow(),
        radius: card.number("radius"),
        padding: card.number("padding_x"),
        section_gap: card.number("section_gap"),
        body_gap: card.number("body_gap"),
        body: card.typography(14.0, 20.0),
        font_family: card.font_family_name(),
        style: resolved,
    }
}

pub type CardElementRenderer = Arc<dyn Fn(&mut Window, &mut App) -> AnyElement + Send + Sync>;

#[derive(Clone)]
struct ShadcnCardConfig {
    id: SharedString,
    size: ShadcnSize,
    title: Option<UiText>,
    description: Option<UiText>,
    header: Option<CardElementRenderer>,
    body: Vec<CardElementRenderer>,
    footer: Option<CardElementRenderer>,
    elevated: bool,
    full_height: bool,
    body_fill: bool,
}

/// Builder in the guise of a card: Shadcn surface plus content slots, until `.spawn(cx)` / `.render(...)`.
pub struct Card {
    look: Option<ShadcnLook>,
    config: ShadcnCardConfig,
}

impl Card {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            look: None,
            config: ShadcnCardConfig {
                id: id.into(),
                size: ShadcnSize::Md,
                title: None,
                description: None,
                header: None,
                body: Vec::new(),
                footer: None,
                elevated: true,
                full_height: false,
                body_fill: false,
            },
        }
    }

    /// Bind a look. Draft / fork paths must call this; ambient Global is not enough.
    pub fn look(mut self, look: &ShadcnLook) -> Self {
        self.look = Some(look.clone());
        self
    }

    fn resolve_look(&self, cx: &App) -> ShadcnLook {
        crate::look::resolve_look(self.look.as_ref(), cx.try_global::<ShadcnLook>())
    }

    pub fn size(mut self, size: ShadcnSize) -> Self {
        self.config.size = size;
        self
    }

    /// Set the default header’s literal or localized title. A custom header takes precedence.
    pub fn title(mut self, title: impl Into<UiText>) -> Self {
        self.config.title = Some(title.into());
        self
    }

    /// Set the default header’s literal or localized description. A custom header takes precedence.
    pub fn description(mut self, description: impl Into<UiText>) -> Self {
        self.config.description = Some(description.into());
        self
    }

    pub fn header(mut self, header: impl Fn(&mut Window, &mut App) -> AnyElement + Send + Sync + 'static) -> Self {
        self.config.header = Some(Arc::new(header));
        self
    }

    pub fn header_element(mut self, header: impl IntoElement + Clone + Send + Sync + 'static) -> Self {
        self.config.header = Some(renderer_from_element(header));
        self
    }

    pub fn child(mut self, child: impl IntoElement + Clone + Send + Sync + 'static) -> Self {
        self.config.body.push(renderer_from_element(child));
        self
    }

    pub fn child_render(mut self, child: impl Fn(&mut Window, &mut App) -> AnyElement + Send + Sync + 'static) -> Self {
        self.config.body.push(Arc::new(child));
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = CardElementRenderer>) -> Self {
        self.config.body.extend(children);
        self
    }

    pub fn footer(mut self, footer: impl Fn(&mut Window, &mut App) -> AnyElement + Send + Sync + 'static) -> Self {
        self.config.footer = Some(Arc::new(footer));
        self
    }

    pub fn footer_element(mut self, footer: impl IntoElement + Clone + Send + Sync + 'static) -> Self {
        self.config.footer = Some(renderer_from_element(footer));
        self
    }

    pub fn elevated(mut self, elevated: bool) -> Self {
        self.config.elevated = elevated;
        self
    }

    pub fn full_height(mut self, full_height: bool) -> Self {
        self.config.full_height = full_height;
        self
    }

    pub fn body_fill(mut self, body_fill: bool) -> Self {
        self.config.body_fill = body_fill;
        self
    }

    pub fn render(self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let look = self.resolve_look(cx);
        render_card(&look, &self.config, window, cx)
    }

    pub fn spawn<M: 'static>(self, cx: &mut Context<M>) -> Entity<ShadcnCard> {
        let look = self.resolve_look(cx);
        cx.new(|cx| ShadcnCard::from_config(look, self.config, cx))
    }
}

pub struct ShadcnCard {
    look: ShadcnLook,
    config: ShadcnCardConfig,
}

impl ShadcnCard {
    fn from_config(look: ShadcnLook, config: ShadcnCardConfig, cx: &mut Context<Self>) -> Self {
        observe_theme_revision(cx, |_, cx| cx.notify()).detach();
        Self { look, config }
    }
}

impl Render for ShadcnCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render_card(&self.look, &self.config, window, cx)
    }
}

fn render_card(look: &ShadcnLook, config: &ShadcnCardConfig, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let card_look = card_look(look, config.size, ReadingDirection::of(cx));

    let mut root = div()
        .id(config.id.clone())
        .relative()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(card_look.section_gap))
        .rounded(px(card_look.radius))
        .border_1()
        .border_color(card_look.border)
        .overflow_hidden()
        .bg(card_look.background)
        .p(px(card_look.padding))
        .text_color(card_look.body_color)
        .font_family(card_look.font_family.clone())
        .text_size(px(card_look.body.size))
        .line_height(px(card_look.body.line_height))
        .font_weight(card_look.body.weight);

    if config.elevated {
        root = root.shadow(card_look.shadow.clone());
    }

    if config.full_height {
        root = root.h_full().min_h(px(0.0));
    }

    if let Some(header) = &config.header {
        root = root.child(header(window, cx));
    } else {
        root = root.children(card::header(&card_look.style, config.title.clone(), config.description.clone()));
    }

    if !config.body.is_empty() {
        let mut body = div().w_full().flex().flex_col().gap(px(card_look.body_gap));

        if config.body_fill {
            body = body.flex_1().min_h(px(0.0));
        }

        for child in &config.body {
            body = body.child(child(window, cx));
        }

        root = root.child(body);
    }

    if let Some(footer) = &config.footer {
        root = root.child(card::footer(&card_look.style, footer(window, cx)));
    }

    root
}

fn renderer_from_element(element: impl IntoElement + Clone + Send + Sync + 'static) -> CardElementRenderer {
    Arc::new(move |_, _| element.clone().into_any_element())
}

#[cfg(test)]
mod tests {
    use crate::size::ShadcnSize;

    use crate::look::ShadcnLook;
    use crate::tokens::ShadcnToken;

    use super::{LayoutDirection, card_look};
    use xgpui_luma::style::{PartRead, lss::PartId};

    fn sample_look() -> ShadcnLook {
        ShadcnLook::from_css_str(
            ":root { \
                --background: oklch(0.9735 0.0261 90.0953); \
                --foreground: oklch(0.3092 0.0518 219.6516); \
                --card: oklch(0.9306 0.0260 92.4020); \
                --card-foreground: oklch(0.3092 0.0518 219.6516); \
                --muted: oklch(0.90 0.01 220); \
                --muted-foreground: oklch(0.45 0.02 220); \
                --primary: oklch(0.5924 0.2025 355.8943); \
                --primary-foreground: oklch(1 0 0); \
                --secondary: oklch(0.6437 0.1019 187.3840); \
                --secondary-foreground: oklch(1 0 0); \
                --accent: oklch(0.90 0.05 250); \
                --accent-foreground: oklch(0.20 0.05 250); \
                --border: oklch(0.6537 0.0197 205.2618); \
                --input: oklch(0.6537 0.0197 205.2618); \
                --ring: oklch(0.5924 0.2025 355.8943); \
                --shadow-xs: 0 1px 3px 0px hsl(0 0% 0% / 0.05); \
                --shadow: 0 1px 3px 0px hsl(0 0% 0% / 0.10), 0 1px 2px -1px hsl(0 0% 0% / 0.10); \
            } \
            .dark { \
                --background: oklch(0.205 0 0); \
                --foreground: oklch(0.985 0 0); \
                --card: oklch(0.205 0 0); \
                --card-foreground: oklch(0.985 0 0); \
                --muted: oklch(0.30 0 0); \
                --muted-foreground: oklch(0.75 0 0); \
                --primary: oklch(0.5924 0.2025 355.8943); \
                --primary-foreground: oklch(1 0 0); \
                --secondary: oklch(0.6437 0.1019 187.3840); \
                --secondary-foreground: oklch(1 0 0); \
                --accent: oklch(0.90 0.05 250); \
                --accent-foreground: oklch(0.20 0.05 250); \
                --border: oklch(0.40 0 0); \
                --input: oklch(0.40 0 0); \
                --ring: oklch(0.5924 0.2025 355.8943); \
                --shadow-xs: 0 1px 3px 0px hsl(0 0% 0% / 0.05); \
                --shadow: 0 1px 3px 0px hsl(0 0% 0% / 0.10), 0 1px 2px -1px hsl(0 0% 0% / 0.10); \
            }",
        )
        .expect("look")
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn retained_header_updates_and_custom_slots_keep_their_contents() {
        use super::{Card, ReadingDirection, ShadcnCard, UiText};
        use gpui::{Context, Entity, Render, TestAppContext, Window, div, prelude::*, px};

        struct Host(Entity<ShadcnCard>, ShadcnLook);
        impl Render for Host {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let custom = Card::new("custom")
                    .look(&self.1)
                    .title(UiText::localized(|_| panic!("custom header replaces the default")))
                    .header(|_, _| div().debug_selector(|| "custom-header".into()).child("Custom").into_any_element())
                    .render(window, cx);
                div().w(px(300.)).child(self.0.clone()).child(custom)
            }
        }
        let mut app = TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, cx| {
            let look = sample_look();
            let title = UiText::localized(|cx| match ReadingDirection::of(cx) {
                LayoutDirection::LeftToRight => "Delivery".into(),
                LayoutDirection::RightToLeft => "تفضيلات\nالتوصيل".into(),
            });
            let card = Card::new("shipping")
                .look(&look)
                .title(title)
                .description("Details")
                .child_render(|_, _| div().debug_selector(|| "custom-body".into()).child("Body").into_any_element())
                .footer(|_, _| {
                    div()
                        .debug_selector(|| "custom-footer".into())
                        .w(px(80.))
                        .flex()
                        .child(div().debug_selector(|| "first".into()).size(px(10.)))
                        .child(div().debug_selector(|| "second".into()).size(px(10.)))
                        .into_any_element()
                })
                .spawn(cx);
            Host(card, look)
        });
        cx.run_until_parked();
        let height = cx.debug_bounds("card-title").unwrap().size.height;
        let body = cx.debug_bounds("custom-body").unwrap();
        for rtl in [false, true] {
            if rtl {
                cx.update(|_, cx| {
                    cx.set_global(LayoutDirection::RightToLeft);
                    cx.refresh_windows();
                });
                cx.run_until_parked();
            }
            assert!(cx.debug_bounds("custom-header").is_some());
            assert_eq!(cx.debug_bounds("card-title").unwrap().size.height > height, rtl);
            assert_eq!(cx.debug_bounds("custom-body").unwrap().left(), body.left());
            let footer = cx.debug_bounds("custom-footer").unwrap();
            assert_eq!(footer.center().x < body.center().x, rtl);
            assert!(cx.debug_bounds("first").unwrap().left() < cx.debug_bounds("second").unwrap().left());
        }
    }

    #[test]
    fn card_resolves_stylesheet_shadow() {
        let look = card_look(&sample_look(), ShadcnSize::Md, LayoutDirection::LeftToRight);
        assert!(!look.shadow.is_empty());
    }

    #[test]
    fn card_uses_card_tokens() {
        let shadcn = sample_look();
        let look = card_look(&shadcn, ShadcnSize::Md, LayoutDirection::LeftToRight);

        crate::assert_close(look.background, shadcn.color(ShadcnToken::Card));
        crate::assert_close(
            look.style.part(PartId::new("title")).color("foreground"),
            shadcn.color(ShadcnToken::CardForeground),
        );
    }
}
