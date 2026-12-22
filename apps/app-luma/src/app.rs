//! Full-height navigation and workspace with the Chat shell's overlay title bar.
use std::{sync::Arc, time::Duration};
use gpui::{AnyView, Context, Entity, FocusHandle, Pixels, Render, Window, div, prelude::*, px};
use xgpui_luma::controls::resizable_panels::{
    PanelHideMode, ResizablePanelSpec, ResizablePanels, ResizablePanelsEvent, ResizeCollapseBehavior,
    ResizeCollapseDirection, ResizeCollapseMode, ResizeHandleVisibility,
};
use xgpui_luma::focus::LumaFocusScopeExt;
use xgpui_luma::motion::{Easing, Transition};
use xgpui_luma::theme::{LumaThemeSyncExt, ThemeMode};
use xgpui_luma_color::style::{ColorControlTheme, set_active_color_control_theme};

use crate::compositions::ColorCompositions;
use crate::theme::{ColorVizLookExt, Look};
use crate::workshop::{Workshop, START_CONTROL};

mod navigation;
mod titlebar;
#[cfg(all(test, feature = "test-support"))]
mod tests;
use navigation::Page;
pub(crate) use titlebar::open_shell;

const SIDEBAR_WIDTH: Pixels = px(340.);

pub(crate) struct LumaApp {
    focus_scope: FocusHandle,
    look: Arc<Look>,
    toolbar: titlebar::Toolbar,
    panels: Entity<ResizablePanels>,
    sidebar_width: Pixels,
    expanded_width: Pixels,
    preview: bool,
    page: Page,
    content: AnyView,
    workshop: Entity<Workshop>,
    compositions: Option<Entity<ColorCompositions>>,
    custom_controls: Option<Entity<crate::custom_controls::Page>>,
    settings: Option<Entity<crate::settings::SettingsScreen>>,
}

impl LumaApp {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Err(error) = window.set_color_mode(gpui::WindowColorMode::WideGamutSdr) {
            log::warn!("wide gamut unavailable: {error}");
        }
        let focus_scope = cx.focus_handle();
        let look = crate::theme::default_look();
        sync_color_control_theme(&look);
        let toolbar = titlebar::Toolbar::new(&look, window, cx);
        let workshop = cx.new(|cx| Workshop::new(Arc::new(look.studio()), cx));
        workshop.update(cx, |workshop, cx| workshop.sync_theme(look.mode(), cx));
        let panels = Self::panels(&look, cx);
        Self {
            focus_scope,
            look,
            toolbar,
            panels,
            sidebar_width: SIDEBAR_WIDTH,
            expanded_width: SIDEBAR_WIDTH,
            preview: false,
            page: Page::Control(START_CONTROL),
            content: workshop.clone().into(),
            workshop,
            compositions: None,
            custom_controls: None,
            settings: None,
        }
    }

    fn panels(look: &Look, cx: &mut Context<Self>) -> Entity<ResizablePanels> {
        let sidebar = navigation::sidebar(look, cx);
        let shell = cx.weak_entity();
        let navigation = ResizablePanelSpec::new_render_with(move |cx| {
            // Slide the rows with the seam instead of reflowing them during collapse.
            let Some(app) = shell.upgrade() else { return div() };
            let app = app.read(cx);
            let width = app.expanded_width;
            div().relative().size_full().bg(app.look.chrome().panel_background).child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .size_full()
                    .when(!cx.has_active_drag(), |row| row.min_w(width))
                    .pt(titlebar::HEIGHT)
                    .px_2()
                    .pb_2()
                    .child(sidebar.clone()),
            )
        })
        .size(SIDEBAR_WIDTH)
        .min(px(220.))
        .max(px(480.));
        let shell = cx.weak_entity();
        let workspace = ResizablePanelSpec::new_render_with(move |cx| {
            let view = shell.upgrade().map(|app| app.read(cx).content.clone());
            div().debug_selector(|| "shell-workspace".into()).size_full().pt(titlebar::HEIGHT).children(view)
        })
        .min(px(380.));
        ResizablePanels::horizontal("shell-panels")
            .theme(look.resizable_panels_theme())
            .layout_direction(xgpui_luma::infra::popup_placement::LayoutDirection::LeftToRight)
            .show_border(false)
            .motion(|motion| motion.extent = Transition::timed(Duration::from_millis(260), Easing::InOutCubic))
            .handle_visibility(ResizeHandleVisibility::Hover)
            .double_click_collapse(Some(ResizeCollapseBehavior::new(
                ResizeCollapseMode::Completely,
                ResizeCollapseDirection::Left,
            )))
            .panels([navigation, workspace])
            .on_event(cx, |app, event, cx| {
                match event {
                    ResizablePanelsEvent::SizesChanged { sizes_px } => app.sidebar_width = px(sizes_px[0]),
                    ResizablePanelsEvent::ResizeEnded { sizes_px } if sizes_px[0] > 0. => {
                        app.expanded_width = px(sizes_px[0])
                    }
                    ResizablePanelsEvent::ResizeEnded { .. } => app.preview = false,
                    _ => return,
                }
                cx.notify();
            })
            .spawn(cx)
    }

    fn preview_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_width == px(0.) {
            self.preview = true;
            self.panels.update(cx, |panels, cx| panels.show_panel(0, cx));
        }
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.preview) {
            self.panels.update(cx, |panels, cx| panels.toggle_panel_hidden(0, PanelHideMode::Completely, cx));
        }
    }

    fn dismiss_preview(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.preview) {
            self.panels.update(cx, |panels, cx| panels.hide_panel(0, PanelHideMode::Completely, cx));
        }
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.dismiss_preview(cx);
        if self.page == page {
            return;
        }
        if matches!(self.page, Page::Custom(_))
            && let Some(custom) = &self.custom_controls
        {
            custom.update(cx, |custom, cx| custom.leave(cx));
        }
        self.content = match page {
            Page::Control(id) => {
                self.workshop.update(cx, |workshop, cx| workshop.select(id, cx));
                self.workshop.clone().into()
            }
            Page::Custom(index) => {
                let custom = self
                    .custom_controls
                    .get_or_insert_with(|| cx.new(|cx| crate::custom_controls::page(Arc::new(self.look.studio()), cx)));
                custom.update(cx, |custom, cx| custom.select(index, cx));
                custom.clone().into()
            }
            Page::Composition(id) => {
                let view =
                    self.compositions.get_or_insert_with(|| cx.new(|cx| ColorCompositions::new(self.look.clone(), cx)));
                view.update(cx, |view, cx| view.activate_page(id, cx));
                view.clone().into()
            }
            Page::Settings => self.settings(cx).into(),
        };
        self.page = page;
        self.panels.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// The settings screen, built on first use and then retained.
    pub(super) fn settings(&mut self, cx: &mut Context<Self>) -> Entity<crate::settings::SettingsScreen> {
        if let Some(settings) = &self.settings {
            return settings.clone();
        }
        let (look, app) = (Arc::new(self.look.studio()), cx.weak_entity());
        let settings = cx.new(|cx| crate::settings::SettingsScreen::new(look, app, cx));
        self.settings = Some(settings.clone());
        settings
    }

    pub(super) fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.look.set_mode(mode);
        self.refresh_theme(cx);
    }

    /// Redraw everything after the theme changed: the mode, a chosen color or the font.
    pub(super) fn refresh_theme(&mut self, cx: &mut Context<Self>) {
        let mode = self.look.mode();
        self.sync_theme(mode, cx);
        sync_color_control_theme(&self.look);
        cx.bump_luma_theme_revision();
        cx.notify();
        self.sync_settings(cx);
    }

    /// Tell the settings screen that a setting changed elsewhere (the title bar, a language switch).
    pub(super) fn sync_settings(&mut self, cx: &mut Context<Self>) {
        // Deferred: the change may come from the settings screen itself, which is being updated.
        let settings = self.settings.clone();
        cx.defer(move |cx| {
            if let Some(settings) = settings {
                settings.update(cx, |settings, cx| settings.sync(cx));
            }
        });
    }

    /// Apply the text-and-layout size the user picked in Settings.
    pub(super) fn set_ui_scale(&mut self, scale: crate::theme::Scale, cx: &mut Context<Self>) {
        if self.look.ui_scale() == scale {
            return;
        }
        self.look.set_ui_scale(scale);
        self.sync_theme(self.look.mode(), cx);
        cx.bump_luma_theme_revision();
        cx.notify();
        self.sync_settings(cx);
    }

    fn sync_theme(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.workshop.update(cx, |workshop, cx| workshop.sync_theme(mode, cx));
    }
}

fn sync_color_control_theme(look: &Look) {
    let chrome = look.chrome();
    set_active_color_control_theme(ColorControlTheme::new(
        chrome.border,
        chrome.panel_background,
        matches!(look.mode(), ThemeMode::Dark),
    ));
}

impl Render for LumaApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chrome = self.look.chrome();
        let title = self.toolbar.render(&self.look, window, cx);
        div()
            .id("luma-shell")
            .on_hover(cx.listener(|app, hovered: &bool, _, cx| {
                if !hovered {
                    app.dismiss_preview(cx);
                }
            }))
            .on_mouse_move(cx.listener(|app, event: &gpui::MouseMoveEvent, _, cx| {
                if event.position.x >= app.expanded_width {
                    app.dismiss_preview(cx);
                }
            }))
            .luma_focus_scope(&self.focus_scope)
            .size_full()
            .relative()
            .font_family(self.look.font().unwrap_or_else(|| "System UI".into()))
            .text_color(chrome.body_text)
            .bg(chrome.content_background)
            .child(self.panels.clone())
            .child(div().absolute().top_0().left_0().w_full().h(titlebar::HEIGHT).child(title))
    }
}
