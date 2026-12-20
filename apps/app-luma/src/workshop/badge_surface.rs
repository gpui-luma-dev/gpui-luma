//! The SDK badge on the design surface page (issue #383). Its `.lss` (`badge`) has no states: a badge is a
//! passive label, so the page offers its stylesheet and a single matrix cell.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px};
use xgpui_luma::controls::badge::{Badge, StyledBadge};
use xgpui_luma::style::lss::Theme;
use xgpui_luma::style::{StyleBinding, ThemeSource};

use super::choice_labels::{language_picker, messages::*, POSITIONS};
use crate::lab_controls::{Choice, labels};
use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl};
use super::surface_page::ControlSide;
use crate::theme::Look;

/// Use the same localized examples in the live view and state matrix.
fn badges(theme: Option<&Theme>) -> gpui::Div {
    let styled = theme.map_or_else(StyledBadge::sdk, |theme| {
        StyledBadge::new(StyleBinding::new("badge", ThemeSource::Fixed(theme.clone())))
    });
    div()
        .flex()
        .gap(px(8.))
        .child(Badge::new(msg_badge_beta()).styled(styled.clone()))
        .child(Badge::new(msg_badge_upgrade()).icon(lucide_svg_static::Icon::Sparkles).styled(styled.clone()))
        .child(Badge::new(msg_badge_legacy()).styled(styled))
}

/// Draws the badges; a badge is an element, not a view, so the page needs one to host them.
struct BadgeHost {
    theme: Option<Theme>,
}

impl Render for BadgeHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        badges(self.theme.as_ref()).debug_selector(|| "workshop-sdk-badges".into())
    }
}

pub(super) struct BadgeSurface {
    host: Entity<BadgeHost>,
    language: Choice,
    icon_position: Choice,
}

impl BadgeSurface {
    pub(super) fn make(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let language = language_picker("badge", look, cx);
        let icon_position = Choice::new(
            "badge-icon-position",
            crate::language::messages::msg_wss_icon_position(),
            look,
            labels(&POSITIONS),
            1,
            cx,
            |side, index, cx| side.set_root_property("icon_position", POSITIONS[index], cx),
        );
        Box::new(Self { host: cx.new(|_| BadgeHost { theme: None }), language, icon_position })
    }
}

impl SurfaceControl for BadgeSurface {
    fn title(&self) -> &'static str {
        "Badge"
    }

    fn view(&self) -> AnyView {
        self.host.clone().into()
    }

    fn options(&self) -> Option<AnyElement> {
        Some(self.language.clone().into_any_element())
    }

    fn design_options(&self) -> Option<AnyElement> {
        Some(self.icon_position.clone().into_any_element())
    }

    fn bind(&self, theme: Theme, _pinned: Option<&StateSet>, cx: &mut App) {
        self.host.update(cx, |host, cx| {
            host.theme = Some(theme);
            cx.notify();
        });
    }

    /// A badge takes no input.
    fn set_enabled(&self, _enabled: bool, _cx: &mut App) {}

    fn template_states(&self) -> Vec<&'static str> {
        Vec::new()
    }

    /// A badge emits no events.
    fn subscribe(&self, cx: &mut Context<ControlSide>, _on_event: OnSurfaceEvent) -> Subscription {
        cx.observe(&self.host, |_, _, _| {})
    }

    fn cell(&self, theme: &Theme, _id: SharedString, _states: &StateSet, _: &mut Window, _: &mut App) -> AnyElement {
        badges(Some(theme)).into_any_element()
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
    fn badges_follow_language_and_design_overrides_in_the_live_view_and_matrix() {
        use crate::workshop::surface_page::WorkMode;
        use xgpui_luma_l10n::L10nExt;

        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "badge");
        let side = cx.update(|_, cx| page.read(cx).side());
        let (language, position) = cx.update(|_, cx| {
            let surface = side.read(cx).control_as::<BadgeSurface>().unwrap();
            (surface.language.clone(), surface.icon_position.clone())
        });
        assert!(cx.debug_bounds("workshop-sdk-badges").is_some());
        assert!(cx.debug_bounds("workshop-surface-design-options").is_none());
        let icon_left = |cx: &mut gpui::VisualTestContext| {
            cx.debug_bounds("badge-icon").unwrap().left() < cx.debug_bounds("badge-label").unwrap().left()
        };
        assert!(icon_left(cx));
        cx.update(|_, cx| language.select(1, cx));
        cx.run_until_parked();
        assert!(!icon_left(cx));
        cx.update(|_, cx| assert_eq!(cx.tr_message(msg_badge_upgrade()).as_ref(), "ترقية"));

        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-design-options").is_some());
        for (option, rtl_left, ltr_left) in [(2, true, true), (3, false, false), (0, true, false), (1, false, true)] {
            cx.update(|_, cx| position.select(option, cx));
            cx.run_until_parked();
            assert_eq!(icon_left(cx), rtl_left, "RTL {}", POSITIONS[option]);
            cx.update(|_, cx| language.select(0, cx));
            cx.run_until_parked();
            assert_eq!(icon_left(cx), ltr_left, "LTR {}", POSITIONS[option]);
            cx.update(|_, cx| language.select(1, cx));
            cx.run_until_parked();
        }
        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some());
        assert!(!icon_left(cx));
        cx.update(|_, cx| language.select(0, cx));
        cx.run_until_parked();
        assert!(icon_left(cx));
    }
}
