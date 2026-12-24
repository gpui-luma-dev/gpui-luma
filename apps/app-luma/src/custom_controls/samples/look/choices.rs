//! Choice looks: the joined toggle groups, the switch, the checkbox and the tabs.
use std::sync::Arc;

use gpui::{Context, IntoElement, ParentElement};
use xgpui_luma::controls::control_group::ControlGroupItem;
use xgpui_luma::controls::tabs::TabsItem;

use super::{row, sample};
use crate::custom_controls::kit::{CardSize, Gallery, Sample};
use crate::language::{self, messages::*};
use crate::theme::Look;

pub(crate) fn toggle_group(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let group = crate::lab_controls::toggle_group(look, "look-toggle-group")
        .horizontal()
        .single_required()
        .items([
            ControlGroupItem::new("day").label(msg_cc_look_day()),
            ControlGroupItem::new("week").label(msg_cc_look_week()),
            ControlGroupItem::new("month").label(msg_cc_look_month()),
        ])
        .selected("week")
        .aria_label(language::text(msg_cc_look_toggle_name))
        .on_selection_changed(cx, move |this: &mut Gallery, _, _, _, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_toggle_name, msg_cc_look_toggle_sub, CardSize::STANDARD, move |_, _| {
        row().child(group.clone()).into_any_element()
    })
}

pub(crate) fn toggle_multi(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let group = crate::lab_controls::toggle_group(look, "look-toggle-multi")
        .horizontal()
        .multiple()
        .independent_toggles(true)
        .items([
            ControlGroupItem::new("bold").label(msg_cc_look_bold()),
            ControlGroupItem::new("italic").label(msg_cc_look_italic()),
            ControlGroupItem::new("underline").label(msg_cc_look_underline()),
        ])
        .selected("bold")
        .aria_label(language::text(msg_cc_look_toggle_multi_name))
        .on_selection_changed(cx, move |this: &mut Gallery, _, _, _, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_toggle_multi_name, msg_cc_look_toggle_multi_sub, CardSize::STANDARD, move |_, _| {
        row().child(group.clone()).into_any_element()
    })
}

pub(crate) fn switch(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let switches = [(false, msg_cc_look_off as fn() -> _), (true, msg_cc_look_on)].map(|(on, label)| {
        xgpui_luma::controls::switch::new(format!("look-switch-{on}"))
            .template(look.switch_template())
            .with_data(on)
            .label(label())
            .aria_label(language::text(msg_cc_look_switch_name))
            .on_value_changed(cx, move |this: &mut Gallery, _, cx| this.activate_index(index, cx))
            .spawn(cx)
    });
    sample(msg_cc_look_switch_name, msg_cc_look_switch_sub, CardSize::STANDARD, move |_, _| {
        row().children(switches.clone()).into_any_element()
    })
}

pub(crate) fn checkbox(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let boxes = [false, true].map(|checked| {
        xgpui_luma::controls::checkbox::new(format!("look-checkbox-{checked}"))
            .template(look.checkbox_template())
            .with_data(checked)
            .label(msg_cc_look_agree())
            .aria_label(language::text(msg_cc_look_agree))
            .on_value_changed(cx, move |this: &mut Gallery, _, cx| this.activate_index(index, cx))
            .spawn(cx)
    });
    sample(msg_cc_look_checkbox_name, msg_cc_look_checkbox_sub, CardSize::STANDARD, move |_, _| {
        row().children(boxes.clone()).into_any_element()
    })
}

pub(crate) fn tabs(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let tabs = xgpui_luma::controls::tabs::TabsBuilder::new("look-tabs")
        .template(look.tabs_template())
        .items([
            TabsItem::new("day").label(language::text(msg_cc_look_day)),
            TabsItem::new("week").label(language::text(msg_cc_look_week)),
            TabsItem::new("month").label(language::text(msg_cc_look_month)),
        ])
        .aria_label(language::text(msg_cc_look_tabs_name))
        .active("day")
        .on_selection_changed(cx, move |this: &mut Gallery, _, _, cx| this.activate_index(index, cx))
        .spawn(cx);
    sample(msg_cc_look_tabs_name, msg_cc_look_tabs_sub, CardSize::STANDARD, move |_, _| {
        row().child(tabs.clone()).into_any_element()
    })
}
