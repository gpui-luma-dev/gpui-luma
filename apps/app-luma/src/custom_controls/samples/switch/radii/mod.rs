//! Corner radii: the Corner radius options on one switch, from square to a pill (#311).

use std::sync::Arc;

use gpui::{prelude::*, *};
use xgpui_luma::prelude::UiText;
use crate::theme::Look;

use crate::language::messages::*;
use xgpui_luma_l10n::L10nExt;
use crate::custom_controls::kit::type_scale::*;
use crate::custom_controls::kit::{Body, CardSize, Gallery, Rung, Sample};
use crate::screen::TextRole;

pub(crate) fn sample(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let switches =
        [("none", 0.0_f32), ("small", 4.0), ("medium", 8.0), ("large", 12.0), ("full", 999.0)].map(|(name, radius)| {
            let sheet = look
                .style_theme()
                .stylesheet()
                .with_source(
                    "app",
                    xgpui_luma::style::lss::Source::new(
                        "radii-switch.lss",
                        format!("switch {{ track_radius := exact({radius}) }}"),
                    ),
                )
                .expect("radii-switch.lss compiles");
            let follow = look.clone();
            let template: Arc<
                dyn xgpui_luma::controls::button::ButtonTemplate<xgpui_luma::controls::switch::SwitchData>,
            > = Arc::new(xgpui_luma::controls::switch::StyledSwitchTemplate::live(Arc::new(move || {
                follow.style_theme().with_stylesheet(&sheet).expect("radii-switch.lss binds")
            })));
            let switch = xgpui_luma::controls::switch::new(format!("custom-controls-radii-{name}"))
                .template(template)
                .aria_label(UiText::localized(move |cx| cx.tr_message(msg_cc_radii_switch(name))))
                .with_data(name != "none" && name != "large")
                .on_value_changed(cx, move |this: &mut Gallery, _, cx| this.activate_index(index, cx))
                .spawn(cx);
            (name, switch)
        });
    let body: Body = Box::new(move |look, cx| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .w_full()
            .child(sample_header(look, cx.tr_message(msg_cc_radii_title()), cx.tr_message(msg_cc_radii_subtitle())))
            .child(div().flex().items_start().gap_4().children(switches.clone().map(|(name, switch)| {
                div().flex().flex_col().items_center().gap_2().child(switch).child(card_text(
                    look,
                    TextRole::Caption,
                    FIELD_LABEL,
                    FontWeight::NORMAL,
                    name,
                ))
            })))
            .into_any_element()
    });
    Sample { name: msg_cc_radii_name, rung: Rung::Builder, size: CardSize::WIDE, body }
}
