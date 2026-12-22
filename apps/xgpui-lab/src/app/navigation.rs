//! Share the registry's qualified page names with the launch and capture commands.
use super::{Group, Look, REGISTRY, Route, XgpuiLabApp, definition};
use gpui::{Context, Entity};
use lucide_svg_static::Icon;
use xgpui_luma::controls::sidebar::*;

impl Route {
    pub(super) fn sidebar_id(self) -> String {
        format!("{}/{}", definition(self.workspace).label, self.page)
    }
}

pub(super) fn sidebar(look: &Look, start: Route, cx: &mut Context<XgpuiLabApp>) -> Entity<SidebarControl> {
    let mut content = SidebarContentBuilder::new();
    for (group, title) in [(Group::Lab, "Lab Explorer"), (Group::Extension, "XGPUI Lab Explorer")] {
        let mut menu = SidebarMenuBuilder::new(title);
        for app in REGISTRY.iter().filter(|app| app.group == group) {
            let mut sub = SidebarMenuSubBuilder::new();
            for &(page, label) in app.pages {
                let route = Route { workspace: app.id, page };
                sub = sub.item(SidebarMenuItemBuilder::new(route.sidebar_id(), label));
            }
            menu = menu.item(
                SidebarMenuItemBuilder::new(app.label, app.label)
                    .icon(Icon::Folder)
                    .expanded(app.id == start.workspace)
                    .sub(sub),
            );
        }
        content = content.group(SidebarGroupBuilder::new().label(title).menu(menu));
    }
    let panel = SidebarBuilder::new("lab-navigation")
        .header(SidebarHeaderBuilder::new().title("XGPUI Lab"))
        .content(content)
        .footer(
            SidebarFooterBuilder::new().child(
                SidebarMenuItemBuilder::new(
                    "lab-settings",
                    crate::language::text(crate::language::messages::msg_nav_settings),
                )
                .icon(Icon::Settings),
            ),
        );
    xgpui_luma_look_radix::sidebar_builder(look, "lab-sidebar")
        .selected_id(start.sidebar_id())
        .motion_enabled(false)
        .auto_hide_scrollbar(true)
        .sidebar(panel)
        .on_activate(cx, |app, id, cx| {
            if id.as_str() == "lab-settings" {
                app.show(None, cx);
            } else if let Ok(route) = Route::resolve(id.as_str()) {
                app.activate(route.workspace, route.page, cx);
            }
        })
        .spawn(cx)
}
