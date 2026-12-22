//! Collection looks: the listbox, the accordion, the tooltip and the icon rail sidebar.
use std::sync::Arc;

use gpui::{Context, IntoElement, ParentElement, Styled, div, px};
use lucide_svg_static::Icon;
use xgpui_luma::controls::accordion::{AccordionContent, AccordionItem, AccordionTrigger};
use xgpui_luma::controls::sidebar::{
    SidebarBuilder, SidebarContentBuilder, SidebarGroupBuilder, SidebarMenuBuilder, SidebarMenuItemBuilder,
    SidebarPresentation,
};
use xgpui_luma::controls::tooltip::Tooltip;
use xgpui_luma::infra::attachments::TooltipEntityExt;
use xgpui_luma_l10n::L10nExt;

use super::{row, sample};
use crate::color_stop_list::{ColorStopListBuilder, HeaderActions};
use crate::custom_controls::kit::{CardSize, Gallery, Sample};
use crate::language::{self, messages::*};
use crate::theme::Look;
use xgpui_luma::color::ColorValue;

pub(crate) fn listbox(look: &Arc<Look>, _index: usize, cx: &mut Context<Gallery>) -> Sample {
    let srgb =
        |r: u8, g: u8, b: u8| ColorValue::srgb(f32::from(r) / 255., f32::from(g) / 255., f32::from(b) / 255., 1.0);
    let list = ColorStopListBuilder::new("look-listbox")
        .look(look.clone())
        .colors([srgb(0xf2, 0x6d, 0x5b), srgb(0xf6, 0xc3, 0x4a), srgb(0x5b, 0xc0, 0xbe)])
        .count_limits(1, 6)
        .header_actions(HeaderActions { reverse: false, distribute: false, add: false })
        .spawn(cx);
    sample(msg_cc_look_listbox_name, msg_cc_look_listbox_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().w(px(200.)).child(list.clone())).into_any_element()
    })
}

pub(crate) fn accordion(look: &Arc<Look>, _index: usize, cx: &mut Context<Gallery>) -> Sample {
    let section = |id: &'static str, title: fn() -> _, open: bool| {
        AccordionItem::new(
            id,
            AccordionTrigger::new(language::text(title)),
            AccordionContent::custom(move |_, cx| {
                div().p_2().child(cx.tr_message(msg_cc_look_accordion_body())).into_any_element()
            }),
        )
        .expanded(open)
    };
    let accordion = xgpui_luma::controls::accordion::new("look-accordion")
        .template(look.accordion_template())
        .multiple()
        .collapsible(true)
        .items(vec![
            section("day", msg_cc_look_day as fn() -> _, true),
            section("week", msg_cc_look_week, false),
            section("month", msg_cc_look_month, false),
        ])
        .spawn(cx);
    sample(msg_cc_look_accordion_name, msg_cc_look_accordion_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().w(px(200.)).child(accordion.clone())).into_any_element()
    })
}

pub(crate) fn tooltip(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let button = look
        .button("look-tooltip")
        .label(msg_cc_look_hover_me())
        .aria_label(language::text(msg_cc_look_hover_me))
        .on_activate(cx, move |this: &mut Gallery, cx| this.activate_index(index, cx))
        .spawn(cx)
        .tooltip(Tooltip::new(msg_cc_look_tip()).theme(look.tooltip_theme()), cx);
    sample(msg_cc_look_tooltip_name, msg_cc_look_tooltip_sub, CardSize::STANDARD, move |_, _| {
        row().child(button.clone()).into_any_element()
    })
}

pub(crate) fn sidebar(look: &Arc<Look>, index: usize, cx: &mut Context<Gallery>) -> Sample {
    let item = |id: &'static str, label: fn() -> _, icon| {
        SidebarMenuItemBuilder::new(id, language::text(label)).icon(icon).help(language::text(label))
    };
    let mut menu = SidebarMenuBuilder::new("look-sidebar-menu");
    for (id, label, icon) in [
        ("controls", msg_nav_control_workshop as fn() -> _, Icon::PanelsTopLeft),
        ("custom", msg_nav_custom_controls, Icon::SlidersHorizontal),
        ("color", msg_nav_color, Icon::Palette),
    ] {
        menu = menu.item(item(id, label, icon));
    }
    let sidebar = xgpui_luma::controls::sidebar::new("look-sidebar")
        .selected_id("controls")
        .on_activate(cx, move |this: &mut Gallery, _, cx| this.activate_index(index, cx))
        .presentation(SidebarPresentation::Icons)
        .motion_enabled(false)
        .panel_template(look.sidebar_template())
        .sidebar(
            SidebarBuilder::new("look-sidebar-panel")
                .content(SidebarContentBuilder::new().group(SidebarGroupBuilder::new().menu(menu))),
        )
        .spawn(cx);
    sample(msg_cc_look_sidebar_name, msg_cc_look_sidebar_sub, CardSize::STANDARD, move |_, _| {
        row().child(div().h(px(130.)).w(px(52.)).child(sidebar.clone())).into_any_element()
    })
}
