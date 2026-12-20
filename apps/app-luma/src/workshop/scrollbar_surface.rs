//! The SDK scrollbar on the design surface page (issue #383). Its `.lss` (`scrollbar`) reads hover,
//! pressed and disabled.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window, Render, div, px, prelude::*};
use xgpui_luma::controls::scrollbar::{
    Scrollbar, ScrollbarBuilder, ScrollbarEvent, ScrollbarRenderModel, ScrollbarTemplate, ScrollbarTemplateHandlers,
    StyledScrollbarTheme, ThemedScrollbarTemplate,
};
use xgpui_luma::style::lss::Theme;
use xgpui_luma::style::{StyleBinding, ThemeSource};
use xgpui_luma::theme::{InteractionState, MetricTokens};

use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl, SurfaceEvent};
use super::surface_page::ControlSide;
use crate::theme::Look;
use crate::lab_controls::{Choice, labels};
use super::{
    choice_labels::{language_picker, messages::*},
    popover_surface::PopoverTrigger,
    selection_surface::selection_panel_builder,
};
use xgpui_luma::controls::{
    popover_button::PopoverButton,
    scroll_container::{ScrollContainer, ScrollbarPlacement, ScrollbarSide},
};
use xgpui_luma::infra::{label::ReadingDirection, popup_dismiss::PopupDismiss, popup_placement::LayoutDirection};
use xgpui_luma::prelude::Label;
use xgpui_luma_l10n::L10nExt;

/// The `.lss` states the scrollbar theme reads.
const STATES: [&str; 3] = ["hover", "pressed", "disabled"];

/// The live bar's length; each State matrix cell's bar is the same, its thumb a fifth of it and a third
/// of the way along.
const LENGTH: f32 = 240.;
const CELL_THUMB_FRACTION: f32 = 0.2;
const CELL_PERCENTAGE: f32 = 0.33;

struct ScrollHost {
    vertical: Entity<Scrollbar>,
    horizontal: Entity<Scrollbar>,
    files: ScrollContainer,
    popup: Entity<PopoverButton>,
    design: bool,
}

impl Render for ScrollHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rtl = ReadingDirection::of(cx) == LayoutDirection::RightToLeft;
        let mut column = div().w(px(LENGTH)).flex().flex_col().gap(px(14.)).child(self.horizontal.clone());
        if !self.design {
            self.files.sync_scrollbar(cx);
            let rows = [
                msg_tree_projects(),
                msg_tree_budget(),
                msg_tree_playground(),
                msg_tree_display(),
                msg_tree_spacing(),
                msg_tree_legacy(),
                msg_tree_holiday(),
                msg_tree_typography(),
            ];
            let files = div().debug_selector(|| "scrollbar-files-content".into()).w_full().flex().flex_col().children(
                rows.into_iter().map(|message| {
                    super::layout_surface::localized_pane(cx.tr_message(message), cx)
                        .h(px(31.))
                        .flex_none()
                        .p(px(6.))
                        .text_sm()
                }),
            );
            column = column
                .child(
                    div()
                        .debug_selector(|| "scrollbar-files".into())
                        .w_full()
                        .h(px(147.))
                        .child(self.files.render(files.into_any_element())),
                )
                .child(self.popup.clone());
        }
        div()
            .flex()
            .gap(px(20.))
            .items_center()
            .when(rtl, |row| row.flex_row_reverse())
            .child(self.vertical.clone())
            .child(column)
    }
}

pub(super) struct ScrollbarSurface {
    host: Entity<ScrollHost>,
    bars: [Entity<Scrollbar>; 4],
    language: Choice,
    side: Choice,
    placement: Choice,
}

impl ScrollbarSurface {
    pub(super) fn make(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let language = language_picker("scrollbar", look, cx);
        let vertical = ScrollbarBuilder::new("workshop-sdk-scrollbar")
            .aria_label(msg_scrollbar_vertical())
            .viewport(0., 1000., 0., 200.)
            .length(LENGTH)
            .spawn(cx);
        let horizontal = ScrollbarBuilder::new("workshop-sdk-horizontal")
            .aria_label(msg_scrollbar_horizontal())
            .horizontal()
            .viewport(0., 1000., 200., 400.)
            .length(LENGTH)
            .spawn(cx);
        let files = ScrollContainer::new(
            "workshop-scroll-files",
            xgpui_luma::controls::scrollbar::default_scrollbar_template(),
            cx,
        );
        let file_bar = files.scrollbar();
        file_bar.update(cx, |bar, cx| bar.set_aria_label(msg_scrollbar_files(), cx));
        let panel = selection_panel_builder("workshop-scroll-quality", true).visible_row_limits(1, 2).spawn(cx);
        let popup_bar = panel.read(cx).scrollbar();
        popup_bar.update(cx, |bar, cx| bar.set_aria_label(msg_scrollbar_quality(), cx));
        let popup = PopoverButton::<()>::new("workshop-scroll-popup")
            .aria_label(msg_select_quality())
            .panel_aria_label(msg_scrollbar_quality())
            .trigger(|model, _| {
                PopoverTrigger {
                    id: "scrollbar-popup-trigger",
                    label: Label::new(msg_select_quality()),
                    open: model.open,
                }
                .into_any_element()
            })
            .content(move |_, _, _| {
                div()
                    .debug_selector(|| "scrollbar-popup-content".into())
                    .w(px(272.))
                    .child(panel.clone())
                    .into_any_element()
            })
            .dismiss(PopupDismiss::ESCAPE)
            .spawn(cx);
        let bars = [vertical.clone(), horizontal.clone(), file_bar, popup_bar];
        let host = cx.new(|cx| {
            cx.subscribe(&bars[2], |host: &mut ScrollHost, _, event: &ScrollbarEvent, cx| {
                if let ScrollbarEvent::ValueChanged { value } = event {
                    host.files.set_vertical_offset(*value, cx);
                }
            })
            .detach();
            ScrollHost { vertical, horizontal, files, popup, design: false }
        });
        let target = host.clone();
        let side = Choice::new(
            "scrollbar-side",
            crate::language::messages::msg_wss_files_bar(),
            look,
            labels(&["End", "Start", "Left", "Right"]),
            0,
            cx,
            move |_, index, cx| {
                target.update(cx, |host, cx| {
                    let side =
                        [ScrollbarSide::End, ScrollbarSide::Start, ScrollbarSide::Left, ScrollbarSide::Right][index];
                    host.files = host.files.clone().scrollbar_side(side);
                    cx.notify();
                })
            },
        );
        let target = host.clone();
        let placement = Choice::new(
            "scrollbar-placement",
            crate::language::messages::msg_wss_placement(),
            look,
            labels(&["Inset", "Overlay"]),
            0,
            cx,
            move |_, index, cx| {
                target.update(cx, |host, cx| {
                    host.files =
                        host.files.clone().placement([ScrollbarPlacement::Inset, ScrollbarPlacement::Overlay][index]);
                    cx.notify();
                })
            },
        );
        super::group_surface::localize_options(
            &side,
            &[
                crate::language::messages::msg_wss_end,
                crate::language::messages::msg_wss_start,
                crate::language::messages::msg_wss_left,
                crate::language::messages::msg_wss_right,
            ],
            cx,
        );
        super::group_surface::localize_options(
            &placement,
            &[crate::language::messages::msg_wss_inset, crate::language::messages::msg_wss_overlay],
            cx,
        );
        Box::new(Self { host, bars, language, side, placement })
    }
}

/// The scrollbar template for the `scrollbar` control in `theme`.
fn template(theme: Theme) -> ThemedScrollbarTemplate {
    let binding = StyleBinding::new("scrollbar", ThemeSource::Fixed(theme));
    ThemedScrollbarTemplate::new(Arc::new(StyledScrollbarTheme::new(binding, MetricTokens::default())))
}

/// The picked states as the scrollbar's interaction state.
fn pinned_state(states: &StateSet) -> InteractionState {
    InteractionState { focused: false, invalid: false, ..states.interaction() }
}

/// Draws the base template with the picked states (Design mode), or as the scrollbar is.
struct PinnedScrollbarTemplate {
    base: ThemedScrollbarTemplate,
    pinned: Option<StateSet>,
}

impl ScrollbarTemplate for PinnedScrollbarTemplate {
    fn render(
        &self,
        model: &ScrollbarRenderModel<'_>,
        handlers: ScrollbarTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Stateful<gpui::Div> {
        let Some(states) = &self.pinned else {
            return self.base.render(model, handlers, window, cx);
        };
        let pinned = ScrollbarRenderModel {
            enabled: !states.has("disabled"),
            state: pinned_state(states),
            id: model.id,
            ..*model
        };
        self.base.render(&pinned, handlers, window, cx)
    }

    fn min_thumb_length(
        &self,
        orientation: xgpui_luma::controls::scrollbar::ScrollbarOrientation,
        style: xgpui_luma::controls::scrollbar::ScrollbarStyle,
    ) -> f32 {
        self.base.min_thumb_length(orientation, style)
    }
}

/// Handlers that do nothing, for a State matrix cell.
fn inert_handlers() -> ScrollbarTemplateHandlers {
    ScrollbarTemplateHandlers {
        track_bounds: Box::new(|_, _, _| {}),
        thumb_bounds: Box::new(|_, _, _| {}),
        hover: Box::new(|_, _, _| {}),
        mouse_down: Box::new(|_, _, _| {}),
        mouse_up: Box::new(|_, _, _| {}),
        mouse_up_out: Box::new(|_, _, _| {}),
        drag_move: Box::new(|_, _, _| {}),
        scroll_wheel: Box::new(|_, _, _| {}),
    }
}

impl SurfaceControl for ScrollbarSurface {
    fn title(&self) -> &'static str {
        "Scrollbar"
    }

    fn view(&self) -> AnyView {
        self.host.clone().into()
    }

    fn bind(&self, theme: Theme, pinned: Option<&StateSet>, cx: &mut App) {
        let selectors = ["scrollbar-vertical", "scrollbar-horizontal", "scrollbar-document", "scrollbar-popup"];
        for (bar, selector) in self.bars.iter().zip(selectors) {
            let base =
                template(theme.clone()).with_modifier(move |root, _| root.debug_selector(move || selector.into()));
            let template = PinnedScrollbarTemplate { base, pinned: pinned.cloned() };
            bar.update(cx, |bar, cx| bar.set_template(Arc::new(template), cx));
        }
    }

    fn set_enabled(&self, enabled: bool, cx: &mut App) {
        self.host.update(cx, |host, cx| {
            host.design = !enabled;
            if !enabled {
                host.popup.update(cx, |popup, cx| popup.dismiss(cx));
            }
            cx.notify();
        });
        for bar in &self.bars {
            bar.update(cx, |bar, cx| bar.set_enabled(enabled, cx));
        }
    }

    fn options(&self) -> Option<AnyElement> {
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.))
                .items_center()
                .child(self.language.clone())
                .child(self.side.clone())
                .child(self.placement.clone())
                .into_any_element(),
        )
    }

    fn template_states(&self) -> Vec<&'static str> {
        STATES.to_vec()
    }

    fn subscribe(&self, cx: &mut Context<ControlSide>, on_event: OnSurfaceEvent) -> Subscription {
        let follow = |index: usize, source: &'static str, cx: &mut Context<ControlSide>| {
            cx.subscribe(&self.bars[index], move |side: &mut ControlSide, _, event: &ScrollbarEvent, cx| {
                let state = match event {
                    ScrollbarEvent::HoverChanged { hovered } => Some(("hover", *hovered)),
                    ScrollbarEvent::DragStarted => Some(("pressed", true)),
                    ScrollbarEvent::DragEnded => Some(("pressed", false)),
                    _ => None,
                };
                on_event(side, SurfaceEvent { line: format!("{source}: {event:?}"), state }, cx);
            })
        };
        Subscription::join(
            Subscription::join(follow(0, "vertical", cx), follow(1, "horizontal", cx)),
            Subscription::join(follow(2, "files", cx), follow(3, "popup", cx)),
        )
    }

    fn cell(
        &self,
        theme: &Theme,
        id: SharedString,
        states: &StateSet,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let live = self.bars[0].read(cx);
        let model = ScrollbarRenderModel {
            id: &id,
            orientation: live.orientation(),
            range: live.range(),
            step: live.step(),
            page_step: live.page_step(),
            value: live.value(),
            percentage: CELL_PERCENTAGE,
            thumb_fraction: CELL_THUMB_FRACTION,
            length: Some(LENGTH),
            style: live.style(),
            enabled: !states.has("disabled"),
            state: pinned_state(states),
        };
        template(theme.clone()).render(&model, inert_handlers(), window, cx).into_any_element()
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::{Focusable, TestAppContext, MouseButton, ScrollEvent, ScrollDelta, point};

    use super::*;
    use crate::workshop::surface_page::WorkMode;
    use crate::workshop::tests_support::open_surface;

    #[test]
    fn the_scrollbar_page_scrolls_and_pins_its_states() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "scrollbar");
        let side = cx.update(|_, cx| page.read(cx).side());
        let bar =
            cx.update(|_, cx| side.read(cx).control_as::<ScrollbarSurface>().expect("a scrollbar").bars[0].clone());

        cx.update(|window, cx| bar.read(cx).focus_handle(cx).focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("end");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(bar.read(cx).value(), 800.));

        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        side.update(cx, |side, cx| side.choose_interaction("hover", cx));
        cx.run_until_parked();
        let pinned = cx.update(|_, cx| side.read(cx).pinned()).expect("Design draws picked states");
        assert!(pinned.has("hover"), "{pinned:?}");

        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some(), "matrix cells draw scrollbars");
    }

    #[test]
    fn horizontal_input_follows_the_thumb_and_vertical_keys_stay_on_axis() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "scrollbar");
        let ([vertical, horizontal, _, _], language) = cx.update(|_, cx| {
            let side = page.read(cx).side();
            let surface = side.read(cx).control_as::<ScrollbarSurface>().unwrap();
            (surface.bars.clone(), surface.language.clone())
        });
        cx.update(|window, cx| vertical.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_keystrokes("down right");
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| vertical.read(cx).value()), 1.);
        cx.update(|window, cx| horizontal.read(cx).focus_handle(cx).focus(window, cx));
        let value = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| horizontal.read(cx).value());
        for (locale, forward, back, sign) in [(0, "right", "left", 1.), (1, "left", "right", -1.)] {
            cx.update(|_, cx| language.select(locale, cx));
            cx.run_until_parked();
            assert!(cx.update(|window, cx| horizontal.read(cx).focus_handle(cx).is_focused(window)));
            cx.simulate_keystrokes("home down");
            cx.simulate_keystrokes(forward);
            cx.run_until_parked();
            assert_eq!(value(cx), 1.);
            cx.simulate_keystrokes(back);
            cx.run_until_parked();
            assert_eq!(value(cx), 0.);
            let bounds = cx.debug_bounds("scrollbar-horizontal").expect("horizontal track");
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
            assert_eq!(value(cx), 10., "track pages towards pointer");
            cx.simulate_event(ScrollEvent {
                position: bounds.center(),
                delta: ScrollDelta::Pixels(point(px(-12. * sign), px(0.))),
                ..Default::default()
            });
            cx.run_until_parked();
            assert_eq!(value(cx), 22.);
            cx.simulate_keystrokes("home");
            cx.run_until_parked();
            let edge = if locale == 0 { bounds.left() } else { bounds.right() };
            let start = point(edge + px(10. * sign), bounds.center().y);
            cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
            for dx in [12., 48.] {
                cx.simulate_mouse_move(start + point(px(dx * sign), px(0.)), MouseButton::Left, Default::default());
            }
            cx.run_until_parked();
            assert!((value(cx) - 200.).abs() < 0.01, "dragged to {}", value(cx));
            cx.update(|_, cx| language.select(1 - locale, cx));
            cx.run_until_parked();
            cx.simulate_mouse_move(bounds.center(), MouseButton::Left, Default::default());
            cx.simulate_mouse_up(bounds.center(), MouseButton::Left, Default::default());
            cx.run_until_parked();
            assert!((value(cx) - 200.).abs() < 0.01);
        }
    }

    #[test]
    fn file_bar_tracks_exact_offsets_and_the_gutter_follows_its_side() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "scrollbar");
        let (host, bar, language, side, placement) = cx.update(|_, cx| {
            let view = page.read(cx).side();
            let surface = view.read(cx).control_as::<ScrollbarSurface>().unwrap();
            (
                surface.host.clone(),
                surface.bars[2].clone(),
                surface.language.clone(),
                surface.side.clone(),
                surface.placement.clone(),
            )
        });
        let offset =
            |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| host.read(cx).files.vertical_offset().as_f32());
        let file = cx.debug_bounds("scrollbar-files").unwrap();
        let track = |cx: &mut gpui::VisualTestContext| cx.debug_bounds("scrollbar-document").expect("document track");
        cx.update(|window, cx| bar.read(cx).focus_handle(cx).focus(window, cx));
        for position in [file.center(), track(cx).center()] {
            let before = offset(cx);
            cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-7.5))),
                ..Default::default()
            });
            cx.run_until_parked();
            assert_eq!(offset(cx), before + 7.5);
            assert_eq!(cx.update(|_, cx| bar.read(cx).value()), offset(cx));
        }
        cx.simulate_keystrokes("home down");
        cx.run_until_parked();
        assert_eq!(offset(cx), 24.);
        cx.simulate_keystrokes("end");
        cx.run_until_parked();
        let end = cx.update(|_, cx| host.read(cx).files.max_vertical_offset().as_f32());
        assert_eq!(end, 101.);
        assert_eq!(offset(cx), end);
        for (locale, edge, left) in
            [(0, 0, false), (1, 0, true), (1, 1, false), (0, 1, true), (0, 2, true), (1, 2, true), (1, 3, false)]
        {
            cx.update(|_, cx| {
                language.select(locale, cx);
                side.select(edge, cx);
            });
            for mode in [0, 1] {
                cx.update(|_, cx| placement.select(mode, cx));
                cx.run_until_parked();
                let frame = cx.debug_bounds("scrollbar-files").unwrap();
                let content = cx.debug_bounds("scrollbar-files-content").unwrap();
                assert_eq!(track(cx).center().x < frame.center().x, left);
                assert_eq!(content.left() > frame.left(), mode == 0 && left);
                assert_eq!(content.right() < frame.right(), mode == 0 && !left);
                assert_eq!(offset(cx), end);
                assert_eq!(cx.update(|_, cx| bar.read(cx).value()), end);
            }
        }
    }

    #[test]
    fn attached_popup_moves_its_scrollbar_and_keeps_the_last_row_visible() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "scrollbar");
        let (button, bar, language) = cx.update(|_, cx| {
            let side = page.read(cx).side();
            let surface = side.read(cx).control_as::<ScrollbarSurface>().unwrap();
            (surface.host.read(cx).popup.clone(), surface.bars[3].clone(), surface.language.clone())
        });
        button.update(cx, |button, cx| button.set_motion_enabled(false, cx));
        let trigger = cx.debug_bounds("scrollbar-popup-trigger").unwrap();
        cx.simulate_click(trigger.center(), Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| bar.read(cx).focus_handle(cx).focus(window, cx));
        let track = cx.debug_bounds("scrollbar-popup").unwrap();
        cx.simulate_event(ScrollEvent {
            position: track.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-7.5))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| bar.read(cx).value()), 7.5);
        cx.simulate_keystrokes("end");
        for locale in [0, 1, 0] {
            cx.update(|_, cx| language.select(locale, cx));
            cx.run_until_parked();
            let panel = cx.debug_bounds("scrollbar-popup-content").unwrap();
            let track = cx.debug_bounds("scrollbar-popup").expect("visible popup scrollbar");
            assert_eq!(track.center().x < panel.center().x, locale == 1);
            cx.update(|window, cx| {
                let bar = bar.read(cx);
                assert!(bar.focus_handle(cx).is_focused(window));
                assert!(bar.range().end > 1.);
                assert_eq!(bar.value(), bar.range().end);
            });
        }
    }
}
