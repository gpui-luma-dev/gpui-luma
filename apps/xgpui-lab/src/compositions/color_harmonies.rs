//! Color harmonies composition exposition — wheel, lightness ring, harmony selector, and palette readout.

use std::sync::Arc;

use gpui::{Context, Entity, Render, Subscription, Window, prelude::*};
use xgpui_luma_color::color_field::ColorFieldEvent;
use xgpui_luma::controls::slider::SliderEvent;
use xgpui_luma_look_radix::Look;

use super::color_compositions::color_harmonies::ColorHarmoniesDemo;
use super::color_exposition_common::{format_color_field_event, format_slider_event};
use super::event_stream::ControlEventStream;
use super::template::{color_caption, composition_screen, control_hero};

pub struct ColorHarmoniesControlExposition {
    look: Arc<Look>,
    state: Entity<ColorHarmoniesDemo>,
    language: crate::lab_controls::Choice,
    event_stream: Entity<ControlEventStream>,
    _subscriptions: Vec<Subscription>,
}

impl ColorHarmoniesControlExposition {
    pub fn new(cx: &mut Context<Self>, look: Arc<Look>) -> Self {
        xgpui_luma::theme::observe_theme_revision(cx, |this, cx| this.sync_look(this.look.clone(), cx)).detach();

        let language = crate::language::language_picker("color-harmonies", &look, cx);
        let state = cx.new(|cx| ColorHarmoniesDemo::new(look.clone(), cx));

        let event_stream = cx.new(|cx| {
            ControlEventStream::new(
                cx,
                look.clone(),
                "controls-color-harmonies-event-log",
                "Edit the harmonies demo; ColorFieldEvent and SliderEvent variants appear below.",
            )
        });

        let subscriptions = wire_harmonies_events(&state, &event_stream, cx);

        Self { look, state, language, event_stream, _subscriptions: subscriptions }
    }

    pub fn sync_look(&mut self, look: Arc<Look>, cx: &mut Context<Self>) {
        self.look = look.clone();
        self.state.update(cx, |demo, cx| demo.sync_look(look, cx));
        self.event_stream.update(cx, |stream, cx| stream.sync_look(self.look.clone(), cx));
        cx.notify();
    }
}

impl Render for ColorHarmoniesControlExposition {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let color = self.state.read(cx).color();
        composition_screen(
            "color-harmonies",
            &self.look,
            "Color Harmonies",
            "Pick a base color and a harmony to get a matching palette. The wheel marks each palette color.",
            &self.event_stream,
            cx,
        )
        .control(self.language.clone())
        .hero(control_hero(&self.look, ColorHarmoniesDemo::card_width(), self.state.clone()))
        .caption(color_caption(color))
    }
}

fn wire_harmonies_events(
    state: &Entity<ColorHarmoniesDemo>,
    event_stream: &Entity<ControlEventStream>,
    cx: &mut Context<ColorHarmoniesControlExposition>,
) -> Vec<Subscription> {
    let wheel = state.read(cx).wheel();
    let lightness_ring = state.read(cx).lightness_ring();
    let event_stream = event_stream.clone();

    vec![
        cx.subscribe(&wheel, {
            let event_stream = event_stream.clone();
            move |_, _, event: &ColorFieldEvent, cx| {
                if let Some(line) = format_color_field_event(event) {
                    event_stream.update(cx, |stream, cx| stream.append_line(&line, cx));
                }
            }
        }),
        cx.subscribe(&lightness_ring, move |_, _, event: &SliderEvent, cx| {
            if let Some(line) = format_slider_event("Lightness Ring", event) {
                event_stream.update(cx, |stream, cx| stream.append_line(&line, cx));
            }
        }),
    ]
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{Focusable, TestAppContext, px};
    use xgpui_luma_l10n::L10nExt;
    use crate::language::messages::msg_harmony_combination;

    #[test]
    fn harmonies_wraps_the_caption_and_keeps_the_edited_color_on_language_change() {
        let mut app = TestAppContext::single();
        app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            xgpui_luma::key_handling::bind_default_control_keys(cx);
        });
        let (page, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            ColorHarmoniesControlExposition::new(cx, Arc::new(Look::built_in()))
        });
        cx.run_until_parked();
        let (language, state) = page.read_with(cx, |p, _| (p.language.clone(), p.state.clone()));
        let (ring, original) = state.read_with(cx, |demo, _| (demo.lightness_ring(), demo.color()));
        cx.update(|window, cx| ring.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        let edited = state.read_with(cx, |demo, _| demo.color());
        assert_ne!(original, edited);
        for (index, title) in [(0, "Color combination"), (1, "توليفة الألوان"), (0, "Color combination")] {
            cx.update(|_, cx| language.select(index, cx));
            cx.run_until_parked();
            let field = cx.debug_bounds("harmony-base-field").unwrap();
            let row = cx.debug_bounds("harmony-color-row").unwrap();
            let swatch = cx.debug_bounds("harmony-base-swatch").unwrap();
            assert!(
                row.top() - field.top()
                    > px(xgpui_luma::theme::LumaTypography::default().text.caption.line_height * 2. - 1.),
                "{field:?} {row:?}"
            );
            assert_eq!(swatch.center().x > row.center().x, index == 1);
            cx.update(|window, cx| {
                assert_eq!(cx.tr_message(msg_harmony_combination()).as_ref(), title);
                assert_eq!(state.read(cx).color(), edited);
                assert!(ring.read(cx).focus_handle(cx).is_focused(window));
            });
        }
    }
}
