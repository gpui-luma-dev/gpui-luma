//! Button looks: the plain SDK button, the ghost button and the ghost icon button of the title bar.
use std::sync::Arc;

use gpui::{Context, IntoElement, ParentElement};
use lucide_svg_static::Icon;
use xgpui_luma::controls::button::Button;

use super::{row, sample};
use crate::custom_controls::kit::{CardSize, Gallery, Sample};
use crate::language::{self, messages::*};
use crate::theme::Look;

pub(crate) fn button(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let button = look
        .button("look-button")
        .label(msg_cc_look_button_name())
        .aria_label(language::text(msg_cc_look_button_name))
        .on_activate(cx, move |this: &mut Gallery, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_button_name, msg_cc_look_button_sub, CardSize::STANDARD, move |_, _| {
        row().child(button.clone()).into_any_element()
    })
}

pub(crate) fn ghost(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let button = Button::new("look-ghost")
        .template(Arc::new(look.ghost_button_template::<()>()))
        .label(msg_cc_look_ghost_name())
        .aria_label(language::text(msg_cc_look_ghost_name))
        .on_activate(cx, move |this: &mut Gallery, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_ghost_name, msg_cc_look_ghost_sub, CardSize::STANDARD, move |_, _| {
        row().child(button.clone()).into_any_element()
    })
}

pub(crate) fn ghost_icon(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let buttons =
        [("look-ghost-icon-sun", Icon::Sun), ("look-ghost-icon-languages", Icon::Languages)].map(|(id, icon)| {
            crate::theme::icon_button(look, id, icon)
                .template(Arc::new(look.ghost_button_template::<()>()))
                .aria_label(language::text(msg_cc_look_ghost_icon_name))
                .on_activate(cx, move |this: &mut Gallery, cx| this.activate_index(index, cx))
                .spawn(cx)
        });
    sample(msg_cc_look_ghost_icon_name, msg_cc_look_ghost_icon_sub, CardSize::STANDARD, move |_, _| {
        row().children(buttons.clone()).into_any_element()
    })
}
