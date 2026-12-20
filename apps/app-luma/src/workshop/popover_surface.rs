//! Test mode uses a live trigger. Design mode and the matrix show the same panel inline.
use std::cell::Cell;
use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, App, Context, Entity, Pixels, SharedString, Size, Subscription, Window, div, point,
    prelude::*, px,
};
use xgpui_luma::controls::button::{ButtonRenderModel, HasPresenter, TriggerData, trigger_button};
use xgpui_luma::infra::{label::ReadingDirection, popup_dismiss::PopupDismiss, popup_placement::LayoutDirection};
use xgpui_luma::prelude::Label;
use xgpui_luma_l10n::L10nExt;
use xgpui_luma::controls::checkbox::Checkbox;
use xgpui_luma::controls::popover_button::{
    PopoverButton, PopoverButtonEvent, PopoverMotion, resolve_popover_panel, show_popover_panel, wrap_popover_panel,
};
use xgpui_luma::motion::overlay_presence::OverlayPresence;
use xgpui_luma::style::lss::Theme;
use xgpui_luma::style::{StyleBinding, ThemeSource};

use super::choice_labels::{language_picker, messages::*};
use crate::lab_controls::Choice;
use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl, SurfaceEvent};
use super::surface_page::ControlSide;
use crate::theme::Look;

// Draw the SDK trigger face without nesting a second focusable button.
#[derive(IntoElement)]
pub(super) struct PopoverTrigger {
    pub id: &'static str,
    pub label: Label,
    pub open: bool,
}

impl RenderOnce for PopoverTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut model = ButtonRenderModel {
            id: self.id.into(),
            data: TriggerData::default().open(self.open),
            ..Default::default()
        };
        let label = self.label.resolve(cx);
        trigger_button::default_template()
            .render_labeled(&mut model, &label, window, cx)
            .debug_selector(move || self.id.into())
    }
}

fn content(cx: &App) -> AnyElement {
    div()
        .w(px(236.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(ReadingDirection::of(cx) == LayoutDirection::RightToLeft, |body| body.text_right())
        .child(cx.tr_message(msg_popover_heading()))
        .child(cx.tr_message(msg_popover_body()))
        .into_any_element()
}

fn panel_style(theme: &Theme) -> StyleBinding {
    show_popover_panel(StyleBinding::new("popover", ThemeSource::Fixed(theme.clone())), true)
}

fn panel(theme: &Theme, cx: &App) -> AnyElement {
    wrap_popover_panel(&resolve_popover_panel(&panel_style(theme)), content(cx))
}

/// Draws the panel from the theme last bound, opening and closing with the popover's motion.
struct PanelHost {
    theme: Option<Theme>,
    presence: OverlayPresence,
    /// The open panel's size, kept while it is closed so the stage doesn't move.
    size: Option<Size<Pixels>>,
}

impl Render for PanelHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let was_animating = self.presence.is_animating();
        let is_animating = self.presence.sync();
        self.presence.schedule_frame(window, cx);
        if was_animating || is_animating {
            cx.notify();
        }
        let entity = cx.entity();
        let mut stage = div().debug_selector(|| "workshop-sdk-popover".into());
        if !self.presence.is_logical_open()
            && let Some(size) = self.size
        {
            stage = stage.w(size.width).h(size.height);
        }
        let painted = self.presence.should_paint().then(|| self.theme.as_ref().map(|theme| panel(theme, cx))).flatten();
        let Some(panel) = painted else {
            return stage;
        };
        let offset = self.presence.adjust_offset(point(px(0.), px(0.)), self.size.unwrap_or_default());
        stage
            .on_children_prepainted(move |bounds, _, cx| {
                if let Some(bounds) = bounds.first() {
                    entity.update(cx, |host, _| {
                        if host.presence.is_logical_open() && !host.presence.is_animating() {
                            host.size = Some(bounds.size);
                        }
                    });
                }
            })
            .child(div().relative().left(offset.x).top(offset.y).opacity(self.presence.opacity()).child(panel))
    }
}

pub(super) struct PopoverSurface {
    attached: Entity<PopoverButton>,
    design: Cell<bool>,
    language: Choice,
    host: Entity<PanelHost>,
    /// Radix checkbox: open or close the panel.
    panel_option: Checkbox,
}

impl PopoverSurface {
    pub(super) fn make(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let language = language_picker("popover", look, cx);
        let attached = PopoverButton::<()>::new("workshop-sdk-popover")
            .aria_label(msg_popover_trigger())
            .panel_aria_label(msg_popover_heading())
            .trigger(|model, _| {
                PopoverTrigger {
                    id: "workshop-sdk-popover-trigger",
                    label: Label::new(msg_popover_trigger()),
                    open: model.open,
                }
                .into_any_element()
            })
            .content(|_, _, cx| content(cx))
            // Leave the panel open while the external language picker is in use.
            .dismiss(PopupDismiss::ESCAPE)
            .spawn(cx);
        let presence = OverlayPresence::with_motion(true, true, PopoverMotion::default().presence);
        let host = cx.new(|_| PanelHost { theme: None, presence, size: None });
        let target = host.clone();
        let panel_option = xgpui_luma_look_radix::Checkbox::new("workshop-surface-popover-panel")
            .look(look.as_ref())
            .checked(true)
            .aria_label(crate::language::messages::msg_wss_panel())
            .content(|_, _| {
                div().child(crate::language::label(crate::language::messages::msg_wss_panel)).into_any_element()
            })
            .on_value_changed(cx, move |_: &mut ControlSide, checked, cx| {
                target.update(cx, |host, cx| {
                    host.presence.set_open(checked);
                    cx.notify();
                });
            })
            .spawn(cx);
        Box::new(Self { attached, design: Cell::new(false), language, host, panel_option })
    }

    /// The Panel option, for tests.
    #[cfg(all(test, feature = "test-support"))]
    fn panel_option(&self) -> Checkbox {
        self.panel_option.clone()
    }

    /// The stage, for tests.
    #[cfg(all(test, feature = "test-support"))]
    fn host(&self) -> Entity<PanelHost> {
        self.host.clone()
    }
}

impl SurfaceControl for PopoverSurface {
    fn title(&self) -> &'static str {
        "Popover"
    }

    fn view(&self) -> AnyView {
        if self.design.get() {
            self.host.clone().into()
        } else {
            self.attached.clone().into()
        }
    }

    fn bind(&self, theme: Theme, pinned: Option<&StateSet>, cx: &mut App) {
        self.design.set(pinned.is_some());
        self.attached.update(cx, |attached, cx| {
            if pinned.is_some() {
                attached.dismiss(cx);
            }
            attached.set_panel_style(panel_style(&theme), cx);
        });
        self.host.update(cx, |host, cx| {
            host.theme = Some(theme);
            // A new theme may size the panel differently.
            host.size = None;
            cx.notify();
        });
    }

    /// Design mode replaces the live trigger with the standalone preview.
    fn set_enabled(&self, _enabled: bool, _cx: &mut App) {}

    fn template_states(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn subscribe(&self, cx: &mut Context<ControlSide>, on_event: OnSurfaceEvent) -> Subscription {
        cx.subscribe(&self.attached, move |side, _, event: &PopoverButtonEvent, cx| {
            on_event(side, SurfaceEvent { line: format!("{event:?}"), state: None }, cx);
        })
    }

    /// The open panel.
    fn cell(&self, theme: &Theme, _id: SharedString, _states: &StateSet, _: &mut Window, cx: &mut App) -> AnyElement {
        panel(theme, cx)
    }

    fn options(&self) -> Option<AnyElement> {
        Some(self.language.clone().into_any_element())
    }

    fn design_options(&self) -> Option<AnyElement> {
        Some(self.panel_option.clone().into_any_element())
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::TestAppContext;
    use xgpui_luma::controls::checkbox::CheckboxEvent;

    use super::*;
    use crate::workshop::tests_support::open_surface;
    use crate::workshop::surface_page::WorkMode;

    #[test]
    fn attached_popover_follows_language_while_open_and_restores_trigger_focus() {
        use gpui::Focusable;
        let mut app = TestAppContext::single();
        app.update(xgpui_luma::focus::bind_default_focus_keys);
        let (page, cx) = open_surface(&mut app, "popover");
        let button = cx.update(|_, cx| {
            let side = page.read(cx).side();
            let surface = side.read(cx).control_as::<PopoverSurface>().unwrap();
            surface.attached.clone()
        });
        button.update(cx, |button, cx| button.set_motion_enabled(false, cx));
        cx.run_until_parked();
        let trigger = cx.debug_bounds("workshop-sdk-popover-trigger").unwrap();
        assert!(cx.debug_bounds("popover-panel").is_none());
        cx.simulate_click(trigger.center(), Default::default());
        cx.run_until_parked();
        let english = cx.debug_bounds("popover-panel").expect("the attached panel");
        assert!((english.left() - trigger.left()).abs() <= px(1.), "{english:?} at {trigger:?}");
        let picker = cx.debug_bounds("popover-language-value").expect("language picker");
        cx.simulate_click(picker.center(), Default::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("end enter");
        cx.run_until_parked();
        let arabic = cx.debug_bounds("popover-panel").expect("still open");
        let trigger = cx.debug_bounds("workshop-sdk-popover-trigger").unwrap();
        assert!((arabic.right() - trigger.right()).abs() <= px(1.), "{arabic:?} at {trigger:?}");
        assert_ne!(english.size.height, arabic.size.height, "translated content is measured again");
        let picker = cx.debug_bounds("popover-language-value").unwrap();
        cx.simulate_click(picker.center(), Default::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("home enter");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("popover-panel"), Some(english));
        // The selector has focus after changing languages. Return to the panel.
        cx.simulate_click(english.center(), Default::default());
        cx.run_until_parked();
        for key in ["enter", "space"] {
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert!(cx.debug_bounds("popover-panel").is_none(), "Escape dismisses");
            assert!(cx.update(|window, cx| button.focus_handle(cx).is_focused(window)), "focus restored");
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert_eq!(cx.debug_bounds("popover-panel"), Some(english), "{key} opens");
        }
    }

    /// The page draws the SDK popover panel open on the stage, with no trigger, and a matrix cell (#397).
    #[test]
    fn the_popover_page_draws_the_open_panel_and_a_matrix_cell() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "popover");
        let side = cx.update(|_, cx| page.read(cx).side());
        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        cx.run_until_parked();
        let panel = cx.debug_bounds("popover-panel").expect("the panel is open on the stage");
        let resolved = resolve_popover_panel(&StyleBinding::sdk("popover"));
        let look = {
            use xgpui_luma::style::PartRead;
            let panel = resolved.part(xgpui_luma::style::lss::PartId::new("panel"));
            (panel.number("padding"), panel.number("border_width"))
        };
        assert_eq!(panel.size.width, px(236. + 2. * look.0 + 2. * look.1), "text, padding, border");
        assert!(cx.debug_bounds("workshop-sdk-popover-trigger").is_none(), "no trigger");
        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some(), "the matrix draws the panel");
    }

    /// The Panel option closes and reopens the panel, and the stage keeps the open panel's size (#397).
    #[test]
    fn the_panel_option_closes_and_reopens_the_panel_in_place() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "popover");
        let side = cx.update(|_, cx| page.read(cx).side());
        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        cx.run_until_parked();
        let (option, host) = cx.update(|_, cx| {
            let surface = side.read(cx).control_as::<PopoverSurface>().expect("a popover");
            (surface.panel_option(), surface.host())
        });
        host.update(cx, |host, _| host.presence.set_motion_enabled(false));
        cx.run_until_parked();
        let open_stage = cx.debug_bounds("workshop-sdk-popover").expect("the stage");

        option.update(cx, |_, cx| cx.emit(CheckboxEvent::ValueChanged { checked: false }));
        cx.run_until_parked();
        assert!(cx.debug_bounds("popover-panel").is_none(), "closed");
        let closed_stage = cx.debug_bounds("workshop-sdk-popover").expect("the stage");
        assert_eq!(closed_stage.size, open_stage.size, "the stage keeps its size while the panel is closed");

        option.update(cx, |_, cx| cx.emit(CheckboxEvent::ValueChanged { checked: true }));
        cx.run_until_parked();
        assert!(cx.debug_bounds("popover-panel").is_some(), "open again");
    }
}
