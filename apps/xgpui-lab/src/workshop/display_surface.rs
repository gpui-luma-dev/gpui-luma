//! SDK display decorations on the design surface page (issue #393): Card, Avatar, Callout and Tooltip (its
//! bubble drawn open by the SDK's own renderer). Each `.lss`
//! has no states, so the page offers its stylesheet and a single matrix cell, like Badge.
//!
//! Card, Avatar and Callout are the SDK's own elements (Avatar and Callout since #397), each drawn from its
//! `.lss` bound to the page's theme.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px};
use lucide_svg_static::Icon as LucideIcon;
use xgpui_luma::controls::avatar::{Avatar, StyledAvatar};
use xgpui_luma::controls::callout::{Callout, StyledCallout};
use xgpui_luma::controls::badge::Badge;
use xgpui_luma::controls::card::{self, Card, StyledCard};
use xgpui_luma::infra::{label::ReadingDirection, popup_placement::LayoutDirection};
use xgpui_luma_l10n::L10nExt;
use xgpui_luma::controls::tooltip::{TooltipRenderModel, bubble, resolve_tooltip};
use xgpui_luma::style::lss::Theme;
use xgpui_luma::style::{StyleBinding, ThemeSource};

use super::choice_labels::{language_picker, messages::*, position_picker, POSITIONS};
use crate::lab_controls::{Choice, labels};
use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl};
use super::surface_page::ControlSide;
use crate::theme::Look;

fn binding(control: &'static str, theme: &Theme) -> StyleBinding {
    StyleBinding::new(control, ThemeSource::Fixed(theme.clone()))
}

/// The app supplies its own body and a status badge in the shared footer layout.
fn card(theme: &Theme, title: bool, description: bool, cx: &App) -> AnyElement {
    let direction = ReadingDirection::of(cx);
    let style = StyledCard::new(binding("card", theme).reading_direction(direction));
    let status = div().debug_selector(|| "workshop-card-status".into()).child(Badge::new(msg_card_status()));
    let footer = card::footer(&style.resolve(), status);
    let card = Card::new()
        .styled(style)
        .when(title, |card| card.title(msg_card_title()))
        .when(description, |card| card.description(msg_card_description()))
        .child(
            div()
                .debug_selector(|| "workshop-card-body".into())
                .flex()
                .when(direction == LayoutDirection::RightToLeft, |row| row.justify_end())
                .child(cx.tr_message(msg_card_day())),
        );
    // Keep both header fields wrapping in English and Arabic.
    div().w(px(216.)).child(card.into_element().child(footer)).into_any_element()
}

/// SDK avatars with one- and two-letter and icon fallbacks.
fn avatars(theme: &Theme) -> AnyElement {
    let styled = || StyledAvatar::new(binding("avatar", theme));
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(Avatar::new("Q").styled(styled()))
        .child(Avatar::new("JG").styled(styled()))
        .child(Avatar::new("").icon(LucideIcon::User).styled(styled()))
        .into_any_element()
}

/// Use a message long enough to wrap in both languages.
fn callout(theme: &Theme, show_icon: bool) -> AnyElement {
    let message = Callout::new(msg_callout_shipping_delay()).styled(StyledCallout::new(binding("callout", theme)));
    let message = if show_icon {
        message.icon(LucideIcon::Info)
    } else {
        message
    };
    div().w(px(320.)).child(message).into_any_element()
}

/// A tooltip bubble drawn open by the SDK's own renderer, with a shortcut after its text.
fn tooltip(theme: &Theme) -> AnyElement {
    bubble(&TooltipRenderModel::from_resolved(
        &resolve_tooltip(&binding("tooltip", theme)),
        "Copy styling".into(),
        Some("Ctrl+Shift+C".into()),
    ))
}

#[derive(Clone, Copy)]
enum Decoration {
    Avatar,
    Card { title: bool, description: bool },
    Callout { icon: bool },
    Tooltip,
}

impl Decoration {
    fn draw(self, theme: &Theme, cx: &App) -> AnyElement {
        match self {
            Self::Avatar => avatars(theme),
            Self::Card { title, description } => card(theme, title, description, cx),
            Self::Callout { icon } => callout(theme, icon),
            Self::Tooltip => tooltip(theme),
        }
    }
}

/// Draws a passive decoration from the theme last bound; decorations are elements, so the page needs a view.
struct DecorationHost {
    theme: Option<Theme>,
    example: Decoration,
    selector: &'static str,
}

impl Render for DecorationHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selector = self.selector;
        div()
            .debug_selector(move || selector.into())
            .children(self.theme.as_ref().map(|theme| self.example.draw(theme, cx)))
    }
}

/// A passive decoration page: no states, no input, no events.
pub(super) struct DecorationSurface {
    title: &'static str,
    host: Entity<DecorationHost>,
    options: Option<DisplayOptions>,
}

struct DisplayOptions {
    language: Choice,
    content: Choice,
    position: Choice,
}

impl DecorationSurface {
    fn make(
        title: &'static str,
        selector: &'static str,
        example: Decoration,
        cx: &mut Context<ControlSide>,
    ) -> Box<Self> {
        let host = cx.new(|_| DecorationHost { theme: None, example, selector });
        Box::new(Self { title, host, options: None })
    }

    pub(super) fn make_card(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let mut surface =
            Self::make("Card", "workshop-sdk-card", Decoration::Card { title: true, description: true }, cx);
        let language = language_picker("card", look, cx);
        let position = position_picker("card-footer-position", "Footer position", look, cx, |side, value, cx| {
            side.set_root_property("footer_position", value, cx);
        });
        let host = surface.host.clone();
        let content = Choice::new(
            "card-header",
            "Header",
            look,
            labels(&["No header", "Title", "Description", "Title + description"]),
            3,
            cx,
            move |_, index, cx| {
                host.update(cx, |host, cx| {
                    host.example =
                        Decoration::Card { title: matches!(index, 1 | 3), description: matches!(index, 2 | 3) };
                    cx.notify();
                });
                cx.notify();
            },
        );
        surface.options = Some(DisplayOptions { language, content, position });
        surface
    }

    pub(super) fn make_avatar(_look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        Self::make("Avatar", "workshop-sdk-avatar", Decoration::Avatar, cx)
    }

    pub(super) fn make_tooltip(_look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        Self::make("Tooltip", "workshop-sdk-tooltip", Decoration::Tooltip, cx)
    }

    pub(super) fn make_callout(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let mut surface = Self::make("Callout", "workshop-sdk-callout", Decoration::Callout { icon: true }, cx);
        let language = language_picker("callout", look, cx);
        let position = Choice::new(
            "callout-icon-position",
            "Icon position",
            look,
            labels(&POSITIONS),
            1,
            cx,
            |side, index, cx| side.set_root_property("icon_position", POSITIONS[index], cx),
        );
        let position_picker = position.selector.clone();
        let host = surface.host.clone();
        let content = Choice::new(
            "callout-content",
            "Content",
            look,
            labels(&["Message", "Message + icon"]),
            1,
            cx,
            move |_, index, cx| {
                let show_icon = index == 1;
                position_picker.update(cx, |picker, cx| picker.set_enabled(show_icon, cx));
                host.update(cx, |host, cx| {
                    host.example = Decoration::Callout { icon: show_icon };
                    cx.notify();
                });
                cx.notify();
            },
        );
        surface.options = Some(DisplayOptions { language, content, position });
        surface
    }
}

impl SurfaceControl for DecorationSurface {
    fn title(&self) -> &'static str {
        self.title
    }

    fn view(&self) -> AnyView {
        self.host.clone().into()
    }

    fn options(&self) -> Option<AnyElement> {
        Some(self.options.as_ref()?.language.clone().into_any_element())
    }

    fn design_options(&self) -> Option<AnyElement> {
        let options = self.options.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(options.content.clone())
                .child(options.position.clone())
                .into_any_element(),
        )
    }

    fn bind(&self, theme: Theme, _pinned: Option<&StateSet>, cx: &mut App) {
        self.host.update(cx, |host, cx| {
            host.theme = Some(theme);
            cx.notify();
        });
    }

    /// A decoration takes no input.
    fn set_enabled(&self, _enabled: bool, _cx: &mut App) {}

    fn template_states(&self) -> Vec<&'static str> {
        Vec::new()
    }

    /// A decoration emits no events.
    fn subscribe(&self, cx: &mut Context<ControlSide>, _on_event: OnSurfaceEvent) -> Subscription {
        cx.observe(&self.host, |_, _, _| {})
    }

    fn cell(&self, theme: &Theme, _id: SharedString, _states: &StateSet, _: &mut Window, cx: &mut App) -> AnyElement {
        self.host.read(cx).example.draw(theme, cx)
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::workshop::tests_support::open_surface;

    #[test]
    fn the_decoration_pages_draw_and_draw_a_matrix_cell() {
        for (id, selector) in [
            ("card", "workshop-sdk-card"),
            ("avatar", "workshop-sdk-avatar"),
            ("callout", "workshop-sdk-callout"),
            ("tooltip", "workshop-sdk-tooltip"),
        ] {
            let mut app = TestAppContext::single();
            let (page, cx) = open_surface(&mut app, id);
            let side = cx.update(|_, cx| page.read(cx).side());
            assert!(cx.update(|_, cx| side.read(cx).control_as::<DecorationSurface>().is_some()), "{id}");
            let drawn = cx.debug_bounds(selector).expect("drawn");
            assert!(drawn.size.width > px(0.) && drawn.size.height > px(0.), "{id} has size: {drawn:?}");

            side.update(cx, |side, cx| side.show_matrix(cx));
            cx.run_until_parked();
            assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some(), "{id}'s matrix draws");
        }
    }

    #[test]
    fn card_header_and_footer_follow_the_live_and_matrix_settings() {
        use crate::workshop::surface_page::WorkMode;
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "card");
        let side = cx.update(|_, cx| page.read(cx).side());
        let (language, header, position) = cx.update(|_, cx| {
            let options = side.read(cx).control_as::<DecorationSurface>().unwrap().options.as_ref().unwrap();
            (options.language.clone(), options.content.clone(), options.position.clone())
        });
        let footer_left = |cx: &mut gpui::VisualTestContext| {
            let row = cx.debug_bounds("card-footer").unwrap();
            let badge = cx.debug_bounds("workshop-card-status").unwrap();
            badge.center().x < row.center().x
        };
        assert!(cx.debug_bounds("workshop-surface-design-options").is_none());
        assert!(!footer_left(cx));
        cx.update(|_, cx| language.select(1, cx));
        cx.run_until_parked();
        assert!(footer_left(cx));

        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-design-options").is_some());
        for (index, title, description) in [(0, false, false), (1, true, false), (2, false, true), (3, true, true)] {
            cx.update(|_, cx| header.select(index, cx));
            cx.run_until_parked();
            assert_eq!(cx.debug_bounds("card-header").is_some(), title || description);
            assert_eq!(cx.debug_bounds("card-title").is_some(), title);
            assert_eq!(cx.debug_bounds("card-description").is_some(), description);
            assert!(cx.debug_bounds("workshop-card-body").is_some());
        }
        for (index, rtl_left, ltr_left) in [(1, false, true), (2, true, true), (0, true, false), (3, false, false)] {
            cx.update(|_, cx| position.select(index, cx));
            cx.run_until_parked();
            assert_eq!(footer_left(cx), rtl_left, "RTL {}", POSITIONS[index]);
            cx.update(|_, cx| language.select(0, cx));
            cx.run_until_parked();
            assert_eq!(footer_left(cx), ltr_left, "LTR {}", POSITIONS[index]);
            cx.update(|_, cx| language.select(1, cx));
            cx.run_until_parked();
        }
        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.update(|_, cx| header.select(2, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("card-title").is_none());
        assert!(cx.debug_bounds("card-description").is_some());
        assert!(!footer_left(cx));
    }

    #[test]
    fn callout_wraps_in_both_languages_and_shares_design_choices_with_the_matrix() {
        use crate::workshop::surface_page::WorkMode;
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "callout");
        let side = cx.update(|_, cx| page.read(cx).side());
        let (language, content, position) = cx.update(|_, cx| {
            let surface = side.read(cx).control_as::<DecorationSurface>().unwrap();
            let options = surface.options.as_ref().unwrap();
            (options.language.clone(), options.content.clone(), options.position.clone())
        });
        let icon_left = |cx: &mut gpui::VisualTestContext| {
            let icon = cx.debug_bounds("callout-icon").unwrap();
            let text = cx.debug_bounds("callout-text").unwrap();
            assert!(icon.center().y < text.center().y, "icon stays beside the first line");
            icon.left() < text.left()
        };
        assert!(cx.debug_bounds("workshop-surface-design-options").is_none());
        assert!(icon_left(cx));
        cx.update(|_, cx| language.select(1, cx));
        cx.run_until_parked();
        assert!(!icon_left(cx));

        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-design-options").is_some());
        for (index, rtl_left, ltr_left) in [(2, true, true), (3, false, false), (0, true, false), (1, false, true)] {
            cx.update(|_, cx| position.select(index, cx));
            cx.run_until_parked();
            assert_eq!(icon_left(cx), rtl_left, "RTL {}", POSITIONS[index]);
            cx.update(|_, cx| language.select(0, cx));
            cx.run_until_parked();
            assert_eq!(icon_left(cx), ltr_left, "LTR {}", POSITIONS[index]);
            cx.update(|_, cx| language.select(1, cx));
            cx.run_until_parked();
        }
        let with_icon = cx.debug_bounds("callout-text").unwrap();
        cx.update(|_, cx| content.select(0, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("callout-icon").is_none());
        assert!(cx.debug_bounds("callout-text").unwrap().size.width > with_icon.size.width);
        assert!(!cx.update(|_, cx| position.selector.read(cx).is_enabled()));
        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("callout-icon").is_none());
        cx.update(|_, cx| content.select(1, cx));
        cx.run_until_parked();
        assert!(cx.update(|_, cx| position.selector.read(cx).is_enabled()));
        assert!(!icon_left(cx));
    }

    /// The Avatar and Callout pages draw the SDK's own elements, not stand-ins (#397).
    #[test]
    fn the_avatar_and_callout_pages_draw_the_sdk_elements() {
        let mut app = TestAppContext::single();
        let (_, cx) = open_surface(&mut app, "avatar");
        let row = cx.debug_bounds("workshop-sdk-avatar").expect("the avatars are drawn");
        let diameter = {
            use xgpui_luma::style::PartRead;
            StyledAvatar::sdk().resolve().root().number("height")
        };
        assert_eq!(row.size.height, px(diameter), "a row of SDK avatars, one diameter tall");

        let mut app = TestAppContext::single();
        let (_, cx) = open_surface(&mut app, "callout");
        assert!(cx.debug_bounds("callout-text").is_some(), "the SDK callout's text is drawn");
    }
}
