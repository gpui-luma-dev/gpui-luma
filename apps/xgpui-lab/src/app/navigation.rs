//! Share the registry's qualified page names with the launch and capture commands.
use super::{Group, Look, REGISTRY, Route, XgpuiLabApp, definition};
use gpui::{Context, Entity};
use std::sync::Arc;
use xgpui_luma::style::{StyleBinding, ThemeSource};
use xgpui_luma::theme::{LumaTypography, MetricTokens, stylesheet::SidebarGeometry};
use xgpui_luma_look_radix as radix;
use lucide_svg_static::Icon;
use xgpui_luma::controls::sidebar::*;

// Sidebar rows use stylesheet lengths rather than the window's rem size.
// Rebind on theme changes so the scaled sheet also tracks palette edits.
struct ScaledSidebar {
    radix: Arc<dyn SidebarTheme>,
    binding: StyleBinding,
}

impl SidebarTheme for ScaledSidebar {
    fn style(&self) -> StyleBinding {
        self.binding.clone()
    }

    fn geometry(&self) -> SidebarGeometry {
        let mut geometry = SidebarGeometry::from_binding(&self.binding);
        // Both folder lists follow navigation rows, including the standalone Introduction.
        geometry.section_padding_top += 12. * self.binding.theme().length_scale();
        geometry
    }

    fn typography(&self) -> LumaTypography {
        let mut typography = self.radix.typography();
        let scale = self.binding.theme().length_scale();
        typography.text.label.size *= scale;
        typography.text.label.line_height *= scale;
        typography
    }

    fn section_font_features(&self) -> gpui::FontFeatures {
        self.radix.section_font_features()
    }

    fn metrics(&self) -> MetricTokens {
        self.radix.metrics()
    }
}

pub(super) fn sidebar_template(look: &Look, percent: u32) -> Arc<dyn SidebarPanelTemplate> {
    let theme = look.style_theme().with_length_scale(percent as f32 / 100.).expect("positive Lab UI scale");
    let binding = StyleBinding::new("sidebar", ThemeSource::Fixed(theme)).attr("size", look.size().key());
    let theme = ScaledSidebar { radix: radix::sidebar_theme(look), binding };
    Arc::new(ThemedSidebarPanelTemplate::new(Arc::new(theme)))
}

impl Route {
    pub(super) fn sidebar_id(self) -> String {
        format!("{}/{}", definition(self.workspace).label, self.page)
    }
}

pub(super) const EXPLORER: &str = "XGPUI Lab Explorer";
pub(super) const DEMOS: &str = "XGPUI Demonstrations";

pub(super) fn sidebar(look: &Look, start: Route, cx: &mut Context<XgpuiLabApp>) -> Entity<SidebarControl> {
    let intro = Route::DEFAULT_START;
    let home = SidebarMenuItemBuilder::new(intro.sidebar_id(), crate::language::ui(intro.page)).icon(Icon::BookOpen);
    let mut content = SidebarContentBuilder::new()
        .group(SidebarGroupBuilder::new().menu(SidebarMenuBuilder::new("start").item(home)));
    for (group, title) in [(Group::Extension, EXPLORER), (Group::Lab, DEMOS)] {
        let mut menu = SidebarMenuBuilder::new(title);
        for app in REGISTRY.iter().filter(|app| app.group == group) {
            let mut sub = SidebarMenuSubBuilder::new();
            for &(page, label) in app.pages {
                let route = Route { workspace: app.id, page };
                sub = sub.item(SidebarMenuItemBuilder::new(route.sidebar_id(), crate::language::ui(label)));
            }
            menu = menu.item(
                SidebarMenuItemBuilder::new(app.label, crate::language::ui(app.label))
                    .icon(Icon::Folder)
                    .expanded(app.id == start.workspace)
                    .sub(sub),
            );
        }
        content = content.group(SidebarGroupBuilder::new().label(crate::language::ui(title)).menu(menu));
    }
    let panel = SidebarBuilder::new("lab-navigation")
        .header(SidebarHeaderBuilder::new().title(crate::language::ui("XGPUI Lab")))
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
    radix::sidebar_builder(look, "lab-sidebar")
        .panel_template(sidebar_template(look, 100))
        .selected_id(start.sidebar_id())
        .motion_enabled(false)
        .auto_hide_scrollbar(false)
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
