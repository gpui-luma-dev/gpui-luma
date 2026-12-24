//! Reactive counter: data the button carries, drawn by its presenter.
//!
//! `typed(CounterState)` gives the button a value of its own; a click changes it with `set_data` and
//! the presenter draws the new count.
use std::sync::Arc;

use gpui::{Context, Entity, IntoElement, ParentElement, Styled, div, px};
use xgpui_luma::controls::button::{Button, ButtonEvent, ButtonEventExt};
use xgpui_luma::prelude::UiText;
use xgpui_luma_l10n::L10nExt;
use crate::theme::Look;

use crate::custom_controls::kit::type_scale::sample_header;
use crate::custom_controls::kit::{CardSize, Gallery, Rung, Sample};
use crate::language::{self, messages::*};

#[derive(Clone, Default)]
pub(super) struct CounterState {
    pub(super) count: usize,
}

/// The counter button's name carries its count, like its face.
fn name_counter(button: &Entity<Button<CounterState>>, count: usize, cx: &mut gpui::App) {
    let name = UiText::localized(move |cx| cx.tr_message(msg_cc_button_counter_aria(count)));
    button.update(cx, |button, cx| button.set_aria_label(Some(name), cx));
}

pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    sample_with_handle(look, index, cx).0
}

/// The sample, and the button it holds.
pub(super) fn sample_with_handle(
    look: &Arc<Look>,
    index: usize,
    cx: &mut Context<Gallery>,
) -> (Sample, Entity<Button<CounterState>>) {
    let button = look
        .button("custom-controls-button-counter")
        .typed(CounterState::default())
        // `typed` resets the template for the new data type; follow the look's mode again.
        .template(Arc::new(look.button_template::<CounterState>()))
        .spawn(cx);
    button.update(cx, |button, cx| {
        button.set_presenter(
            Arc::new(|model, _| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(model.data.count.to_string())
                    .child(language::label(msg_cc_button_counter))
                    .into_any_element()
            }),
            cx,
        );
    });
    name_counter(&button, 0, cx);
    let target = button.clone();
    button.clone().on_event(cx, move |this: &mut Gallery, event: &ButtonEvent, cx| {
        if !event.is_activate() {
            return;
        }
        this.activate_index(index, cx);
        target.update(cx, |button, cx| {
            let mut data = button.data().clone();
            data.count += 1;
            button.set_data(data, cx);
        });
        let count = target.read(cx).data().count;
        name_counter(&target, count, cx);
    });
    let shown = button.clone();
    let sample = Sample {
        name: msg_cc_button_counter_name,
        rung: Rung::Builder,
        size: CardSize::STANDARD,
        body: Box::new(move |look, cx| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .w_full()
                .child(sample_header(
                    look,
                    cx.tr_message(msg_cc_button_counter_title()),
                    cx.tr_message(msg_cc_button_counter_subtitle()),
                ))
                .child(shown.clone())
                .into_any_element()
        }),
    };
    (sample, button)
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::custom_controls::kit::PageSpec;
    use gpui::TestAppContext;
    use xgpui_luma::controls::button::ButtonEvent;

    /// A click adds one to the button's own data, and activates the card the button is on.
    #[test]
    fn a_click_counts_and_activates_its_card() {
        let mut app = TestAppContext::single();
        app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            crate::language::install_messages(cx).unwrap();
        });
        let look = crate::theme::default_look();
        let mut handle = None;
        let (gallery, cx) = app.add_window_view(|_, cx| {
            let (sample, button) = sample_with_handle(&look, 2, cx);
            handle = Some(button);
            Gallery::new(
                look.clone(),
                PageSpec {
                    id: "test-page",
                    title: msg_cc_page_buttons,
                    lede: msg_cc_buttons_lede,
                    samples: vec![sample],
                    active: Some(0),
                    attributed: false,
                },
            )
        });
        let button = handle.unwrap();
        for expected in 1..=3 {
            button.update(cx, |_, cx| cx.emit(ButtonEvent::Activate));
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| button.read(cx).data().count), expected);
        }
        assert_eq!(cx.update(|_, cx| gallery.read(cx).active()), Some(2));
    }
}
