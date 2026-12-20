//! Display elements styled by `.lss` (issue #285): badge, card, and the color controls' chrome. Looks render them; the
//! SDK declares their properties and defaults and reads them.

use gpui::{App, IntoElement, RenderOnce, SharedString, Window, prelude::*};
use crate::infra::label::{UiText, message_block};

#[derive(IntoElement)]
struct Message(UiText);

impl RenderOnce for Message {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = self.0.resolve(cx);
        message_block(&text, cx).child(display_text(text, window, cx))
    }
}

// Passive elements don't require caller IDs. Give siblings separate slots in
// their GPUI parent, even when two translated strings are identical.
fn display_text(text: SharedString, window: &mut Window, cx: &mut App) -> gpui::Text {
    if window.is_a11y_active() {
        accessible_text(text, window, cx)
    } else {
        gpui::Text::new_inaccessible(text)
    }
}

fn accessible_text(text: SharedString, window: &mut Window, cx: &mut App) -> gpui::Text {
    use std::{cell::Cell, rc::Rc};
    let index = window.with_global_id("luma-display-text".into(), |id, window| {
        window.with_element_state(id, |state: Option<Rc<Cell<usize>>>, _| {
            let counter = state.unwrap_or_default();
            let index = counter.get();
            if index == 0 {
                let reset = counter.clone();
                cx.defer(move |_| reset.set(0));
            }
            counter.set(index + 1);
            (index, counter)
        })
    });
    gpui::text!(id = ("luma-display-text", index), text)
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn repeated_display_messages_have_separate_labels_in_the_same_parent() {
    use gpui::{Context, Element, Render, Role, accesskit::Node, div};

    struct Labels;
    impl Render for Labels {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let first = accessible_text("متاح".into(), window, cx);
            let second = accessible_text("متاح".into(), window, cx);
            assert_ne!(first.id(), second.id());
            for label in [&first, &second] {
                assert_eq!(label.a11y_role(), Some(Role::Label));
                let mut node = Node::new(Role::Label);
                label.write_a11y_info(&mut node);
                assert_eq!(node.value(), Some("متاح"));
            }
            div().child(first).child(second)
        }
    }
    let mut app = gpui::TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| Labels);
    cx.run_until_parked();
}

pub mod avatar;
pub mod badge;
pub mod callout;
pub mod card;
pub mod color_chrome;
pub mod segmented;
