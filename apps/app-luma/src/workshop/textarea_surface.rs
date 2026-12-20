//! SDK and Parley text areas share the textarea style and localized prompts.
//! A digit triggers the invalid state in either editor.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, Entity, Render, SharedString, Subscription, Window, div, prelude::*, px};
use xgpui_luma::controls::text::StyledTextAreaTheme;
use xgpui_luma::controls::textarea::{
    TextArea, TextAreaBuilder, TextAreaEvent, TextAreaRenderModel, TextAreaState, TextAreaTemplate,
    TextAreaTemplateHandlers, TextAreaTheme, ThemedTextAreaTemplate,
};
use xgpui_luma::style::ThemeSource;
use xgpui_luma::style::lss::Theme;

use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl, SurfaceEvent};
use super::surface_page::ControlSide;
use super::textfield_surface::{no_digits, PinnedParleyTemplate};
use super::choice_labels::{language_picker, messages::*};
use crate::lab_controls::Choice;
use xgpui_luma_l10n::L10nExt;
use xgpui_luma::controls::parley_text::{ParleyTextField, ParleyTextFieldEvent, ThemedParleyFieldTemplate};
use crate::theme::Look;

/// The `.lss` states the textarea theme reads.
const STATES: [&str; 4] = ["hover", "focused", "invalid", "disabled"];

/// Rows the textarea shows.
const ROWS: usize = 3;
/// The textarea fills its width: the stage's (scaled with the zoom) and each matrix cell's.
const STAGE_WIDTH: f32 = 360.;
const CELL_WIDTH: f32 = 300.;

pub(super) struct TextAreaSurface {
    language: Choice,
    area: Entity<TextArea>,
    /// The lab's Parley text area, drawn under the SDK one and bound the same way.
    parley: Entity<ParleyTextField>,
    /// The stage view: both areas, each under a small caption.
    stage: Entity<CompareAreas>,
}

/// The two areas on one stage, each under a small caption naming its text engine.
struct CompareAreas {
    sdk: Entity<TextArea>,
    parley: Entity<ParleyTextField>,
}

impl Render for CompareAreas {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let caption = |text: fn() -> xgpui_luma_l10n::Message<'static>| {
            div().text_size(px(11.)).text_color(gpui::rgb(0x6b6b6b)).child(crate::language::label(text))
        };
        // Fill the box the stage gives the area (its width, zoom and resize), as the SDK area did on its own.
        div()
            .debug_selector(|| "workshop-textarea-compare".into())
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(caption(crate::language::messages::msg_wss_sdk_textarea))
                    .child(self.sdk.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(caption(crate::language::messages::msg_wss_parley_textarea))
                    .child(self.parley.clone()),
            )
    }
}

impl TextAreaSurface {
    pub(super) fn make(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let language = language_picker("textarea", look, cx);
        let area = TextAreaBuilder::new("workshop-sdk-textarea")
            .placeholder(msg_textarea_prompt())
            .aria_label(msg_textarea_notes())
            .rows(ROWS)
            .full_width(true)
            .validator(no_digits())
            .spawn(cx);
        let parley = xgpui_luma_look_radix::ParleyTextField::new("workshop-parley-textarea")
            .look(look)
            .placeholder(msg_textarea_prompt())
            .aria_label(msg_textarea_notes())
            .rows(ROWS)
            .full_width(true)
            .validator(no_digits())
            .spawn(cx);
        let stage = cx.new(|_| CompareAreas { sdk: area.clone(), parley: parley.clone() });
        Box::new(Self { language, area, parley, stage })
    }

    /// The Parley text area, for tests.
    #[cfg(all(test, feature = "test-support"))]
    pub(super) fn parley(&self) -> Entity<ParleyTextField> {
        self.parley.clone()
    }

    /// The SDK textarea, for tests.
    #[cfg(all(test, feature = "test-support"))]
    pub(super) fn area(&self) -> Entity<TextArea> {
        self.area.clone()
    }
}

/// The textarea theme for the `textarea` control in `theme`.
fn theme_for(theme: Theme) -> Arc<dyn TextAreaTheme> {
    Arc::new(StyledTextAreaTheme::new(ThemeSource::Fixed(theme)))
}

/// `live` with the picked states in place of its hover, focus and invalid.
fn pinned_state(live: TextAreaState, states: &StateSet) -> TextAreaState {
    let focused = states.has("focused");
    TextAreaState {
        hovered: states.has("hover"),
        focused,
        focus_visible: focused,
        invalid: states.has("invalid"),
        ..live
    }
}

/// Draws the base template with the picked states (Design mode), or as the textarea is.
struct PinnedTextAreaTemplate {
    base: ThemedTextAreaTemplate,
    theme: Arc<dyn TextAreaTheme>,
    pinned: Option<StateSet>,
}

impl TextAreaTemplate for PinnedTextAreaTemplate {
    fn theme(&self) -> Option<Arc<dyn TextAreaTheme>> {
        Some(self.theme.clone())
    }

    fn render(
        &self,
        model: &TextAreaRenderModel<'_>,
        handlers: TextAreaTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Stateful<gpui::Div> {
        let Some(states) = &self.pinned else {
            return self.base.render(model, handlers, window, cx);
        };
        let pinned = TextAreaRenderModel {
            id: model.id,
            placeholder: model.placeholder,
            value: model.value,
            enabled: !states.has("disabled"),
            full_width: model.full_width,
            rows: model.rows,
            state: pinned_state(model.state, states),
            caret_visible: false,
            vertical_scroll: model.vertical_scroll,
            line_metrics: model.line_metrics.clone(),
        };
        let mut handlers = handlers;
        if let Some(content) = handlers.content.as_mut() {
            content.style = self.theme.resolve_style(pinned.state, pinned.enabled);
        }
        self.base.render(&pinned, handlers, window, cx)
    }
}

/// Handlers that do nothing, for a State matrix cell.
fn inert_handlers() -> TextAreaTemplateHandlers {
    TextAreaTemplateHandlers {
        content: None,
        hover: Box::new(|_, _, _| {}),
        mouse_down: Box::new(|_, _, _| {}),
        mouse_move: Box::new(|_, _, _| {}),
        mouse_up: Box::new(|_, _, _| {}),
        mouse_up_out: Box::new(|_, _, _| {}),
        click: Box::new(|_, _, _| {}),
        key_down: Box::new(|_, _, _| {}),
        drag_move: Box::new(|_, _, _| {}),
    }
}

impl SurfaceControl for TextAreaSurface {
    fn title(&self) -> &'static str {
        "Text Area"
    }

    fn options(&self) -> Option<AnyElement> {
        Some(self.language.clone().into_any_element())
    }

    fn view(&self) -> AnyView {
        self.stage.clone().into()
    }

    /// The textarea fills the width it's given.
    fn stage_width(&self) -> Option<f32> {
        Some(STAGE_WIDTH)
    }

    fn bind(&self, theme: Theme, pinned: Option<&StateSet>, cx: &mut App) {
        let theme = theme_for(theme);
        let parley_theme = Arc::new(xgpui_luma::controls::text::StyledTextFieldTheme::sdk().with(|_| theme.style()));
        let field_template = PinnedParleyTemplate {
            base: ThemedParleyFieldTemplate::new(parley_theme.clone()),
            pinned: pinned.cloned(),
        };
        self.parley
            .update(cx, |area, cx| area.set_theme_and_template(parley_theme, Arc::new(field_template), cx));
        let template =
            PinnedTextAreaTemplate { base: ThemedTextAreaTemplate::new(theme.clone()), theme, pinned: pinned.cloned() };
        self.area.update(cx, |area, cx| area.set_template(Arc::new(template), cx));
    }

    fn set_enabled(&self, enabled: bool, cx: &mut App) {
        self.area.update(cx, |area, cx| area.set_enabled(enabled, cx));
        self.parley.update(cx, |area, cx| area.set_enabled(enabled, cx));
    }

    fn template_states(&self) -> Vec<&'static str> {
        STATES.to_vec()
    }

    fn lasting_states(&self, cx: &App) -> Vec<(&'static str, bool)> {
        vec![("invalid", self.area.read(cx).state().invalid)]
    }

    fn subscribe(&self, cx: &mut Context<ControlSide>, on_event: OnSurfaceEvent) -> Subscription {
        let on_parley = on_event;
        let sdk = cx.subscribe(&self.area, move |side: &mut ControlSide, area, event: &TextAreaEvent, cx| {
            let state = match event {
                TextAreaEvent::ValueChanged { .. } => Some(("invalid", area.read(cx).state().invalid)),
                TextAreaEvent::FocusChanged { focused } => Some(("focused", *focused)),
                TextAreaEvent::HoverChanged { hovered } => Some(("hover", *hovered)),
                _ => None,
            };
            on_event(side, SurfaceEvent { line: format!("SDK {event:?}"), state }, cx);
        });
        let parley =
            cx.subscribe(&self.parley, move |side: &mut ControlSide, area, event: &ParleyTextFieldEvent, cx| {
                let state = match event {
                    ParleyTextFieldEvent::ValueChanged { .. } => Some(("invalid", area.read(cx).is_invalid())),
                    ParleyTextFieldEvent::FocusChanged { focused } => Some(("focused", *focused)),
                    ParleyTextFieldEvent::HoverChanged { hovered } => Some(("hover", *hovered)),
                    ParleyTextFieldEvent::Submit { .. } | ParleyTextFieldEvent::Commit { .. } => None,
                    _ => None,
                };
                on_parley(side, SurfaceEvent { line: format!("Parley {event:?}"), state }, cx);
            });
        Subscription::join(sdk, parley)
    }

    fn cell(
        &self,
        theme: &Theme,
        id: SharedString,
        states: &StateSet,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let template = ThemedTextAreaTemplate::new(theme_for(theme.clone()));
        let (placeholder, value) = (cx.tr_message(msg_textarea_prompt()), SharedString::default());
        let model = TextAreaRenderModel {
            id: &id,
            placeholder: &placeholder,
            value: &value,
            enabled: !states.has("disabled"),
            full_width: true,
            rows: ROWS,
            state: pinned_state(
                TextAreaState {
                    reading_direction: xgpui_luma::infra::label::ReadingDirection::of(cx),
                    ..Default::default()
                },
                states,
            ),
            caret_visible: false,
            vertical_scroll: 0.,
            line_metrics: Vec::new(),
        };
        div()
            .w(px(CELL_WIDTH))
            .child(template.render(&model, inert_handlers(), window, cx))
            .into_any_element()
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::{Focusable, TestAppContext};

    use super::*;
    use crate::workshop::surface_page::WorkMode;
    use crate::workshop::tests_support::open_surface;

    #[test]
    fn changing_language_keeps_multiline_edits_focus_and_selection() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "textarea");
        let (sdk, parley, language) = cx.update(|_, cx| {
            let side = page.read(cx).side();
            let surface = side.read(cx).control_as::<TextAreaSurface>().unwrap();
            (surface.area(), surface.parley(), surface.language.clone())
        });
        assert!(cx.debug_bounds("workshop-surface-options").is_some());
        for handle in cx.update(|_, cx| [parley.read(cx).focus_handle(cx), sdk.read(cx).focus_handle(cx)]) {
            cx.update(|window, cx| handle.focus(window, cx));
            cx.run_until_parked();
            cx.simulate_input("First");
            cx.simulate_keystrokes("enter");
            cx.simulate_input("مرحبا Luma");
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("shift-home");
        cx.run_until_parked();
        let before = cx.update(|_, cx| {
            let range = sdk.read(cx).state().selection_range();
            assert!(range.is_some());
            language.select(1, cx);
            range
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert_eq!(cx.tr_message(msg_textarea_notes()).as_ref(), "ملاحظات");
            assert!(sdk.read(cx).focus_handle(cx).is_focused(window));
            assert_eq!(sdk.read(cx).state().selection_range(), before);
            assert_eq!(sdk.read(cx).value(), "First\nمرحبا Luma");
            assert_eq!(parley.read(cx).value(), sdk.read(cx).value());
        });
    }

    #[test]
    fn the_text_area_page_edits_and_pins_its_states() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "textarea");
        let side = cx.update(|_, cx| page.read(cx).side());
        let area = cx.update(|_, cx| side.read(cx).control_as::<TextAreaSurface>().expect("a textarea").area());

        cx.update(|window, cx| area.read(cx).focus_handle(cx).focus(window, cx));
        cx.run_until_parked();
        cx.simulate_input("Quietly");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("typed 2");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(area.read(cx).value(), "Quietly\ntyped 2"));
        assert!(cx.update(|_, cx| side.read(cx).state_on("invalid")), "the key follows :invalid");

        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        side.update(cx, |side, cx| side.choose_interaction("disabled", cx));
        cx.run_until_parked();
        let pinned = cx.update(|_, cx| side.read(cx).pinned()).expect("Design draws picked states");
        assert!(pinned.has("disabled"), "{pinned:?}");

        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some(), "matrix cells draw textareas");
    }

    #[test]
    fn the_parley_area_edits_and_drives_the_state_key_beside_the_sdk_area() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "textarea");
        let side = cx.update(|_, cx| page.read(cx).side());
        let (sdk, parley) = cx.update(|_, cx| {
            let surface = side.read(cx).control_as::<TextAreaSurface>().expect("a textarea");
            (surface.area(), surface.parley())
        });

        cx.update(|window, cx| parley.read(cx).focus_handle(cx).focus(window, cx));
        cx.run_until_parked();
        cx.simulate_input("Quietly");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("typed 2");
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(parley.read(cx).value(), "Quietly\ntyped 2");
            assert!(parley.read(cx).state().invalid);
            assert_eq!(sdk.read(cx).value(), "", "the SDK area beside it is untouched");
        });
        let text = cx.update(|_, cx| side.read(cx).events_text(cx));
        assert!(text.contains("Parley ValueChanged"), "its edits are logged: {text}");
        assert!(cx.update(|_, cx| side.read(cx).state_on("invalid")), "the key follows :invalid");
    }

    #[test]
    fn both_areas_fill_the_stage_as_it_is_zoomed() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "textarea");
        let side = cx.update(|_, cx| page.read(cx).side());
        let widths = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            let stage = cx.debug_bounds("workshop-surface-control").expect("the stage control");
            let compare = cx.debug_bounds("workshop-textarea-compare").expect("the two areas");
            (f32::from(stage.size.width), f32::from(compare.size.width))
        };
        let (stage, compare) = widths(cx);
        assert_eq!(stage, compare, "the areas fill the stage at actual size");

        side.update(cx, |side, cx| side.choose_zoom(2., cx));
        let (stage, compare) = widths(cx);
        assert!(stage > 400., "the stage grows with the zoom: {stage}");
        assert_eq!(stage, compare, "and the areas grow with it");
    }
}
