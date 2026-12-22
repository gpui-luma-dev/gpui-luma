//! The shell: destination rail, resizable sidebar and workspace canvas under the title bar.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use gpui::{Context, Entity, FocusHandle, Render, Window, div, prelude::*, px};
use lucide_svg_static::Icon;
use xgpui_luma::controls::accordion::{Accordion, AccordionContent, AccordionItem, AccordionTrigger};
use xgpui_luma::controls::button::Button;
use xgpui_luma::controls::resizable_panels::{
    ResizablePanelSpec, ResizablePanels, ResizablePanelsEvent, ResizablePanelsEventExt, ResizeCollapseBehavior,
    ResizeCollapseDirection, ResizeCollapseMode, ResizeHandleVisibility,
};
use xgpui_luma::controls::sidebar::*;
use xgpui_luma::focus::LumaFocusScopeExt;
use xgpui_luma::theme::{LumaThemeSyncExt, ThemeMode};
use xgpui_luma_color::style::{ColorControlTheme, set_active_color_control_theme};
use xgpui_luma_l10n::Message;
use crate::theme::Look;

use crate::language::messages::*;
use crate::language::{label, text};
use crate::compositions::ColorCompositions;
use crate::theme::ColorVizLookExt;

mod nav_accordion;
mod nav_section;
use nav_section::{NavSection, NavigationEntry};
mod shell_style;
mod titlebar;
use shell_style::*;
pub(crate) use titlebar::open_shell;

/// A rail destination that has a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    Home,
    Workshop,
    CustomControls,
    Settings,
}

impl Destination {
    fn rail_id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Workshop => "control-workshop",
            Self::CustomControls => "custom-controls",
            Self::Settings => "settings",
        }
    }

    fn from_rail_id(id: &str) -> Option<Self> {
        [Self::Home, Self::Workshop, Self::CustomControls, Self::Settings]
            .into_iter()
            .find(|destination| destination.rail_id() == id)
    }
}

/// Stable id of Home's explorer section.
const COMPOSITIONS: &str = "Compositions";

/// The Workshop's sidebar rows, shared with the sidebar panel so it can show them once built.
#[derive(Default)]
struct WorkshopSidebars {
    controls: Vec<Entity<Button>>,
    other: Vec<Entity<Button>>,
    color: Vec<Entity<Button>>,
}

/// Stands in for the content area until the first screen is shown.
struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub(crate) struct LumaApp {
    destination: Destination,
    /// The shell window, kept so settings can recolor the title bar like the theme button does.
    shell_window: Option<Entity<xgpui_shell::ShellWindow>>,
    /// The settings screen, built the first time it is opened.
    settings: Option<Entity<crate::settings::SettingsScreen>>,
    /// The destination again, for the sidebar panel's render closure.
    sidebar_destination: Rc<Cell<Destination>>,
    content: Rc<RefCell<gpui::AnyView>>,
    /// The color compositions, built on the first visit and then retained.
    compositions: Option<Entity<ColorCompositions>>,
    active_page: &'static str,
    navigation: Vec<NavigationEntry>,
    /// The Control Workshop, built the first time it is opened.
    workshop: Option<Entity<crate::workshop::Workshop>>,
    workshop_sidebars: Rc<RefCell<WorkshopSidebars>>,
    /// Custom Control Examples, built the first time it is opened.
    custom_controls: Option<Entity<crate::custom_controls::Page>>,
    /// The Custom Control Examples page being shown, shared with its sidebar rows.
    custom_selected: Arc<AtomicUsize>,
    sidebar_hidden: bool,
    rail_navigation: Entity<SidebarControl>,
    rail: Entity<xgpui_luma::controls::frame::FrameControl>,
    focus_scope: FocusHandle,
    look: Arc<Look>,
    panels: Entity<ResizablePanels>,
    sidebar_width: gpui::Pixels,
    body_origin: gpui::Pixels,
    _activation_subscription: gpui::Subscription,
}

impl LumaApp {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Err(error) = window.set_color_mode(gpui::WindowColorMode::WideGamutSdr) {
            log::warn!("wide gamut unavailable: {error}");
        }
        let focus_scope = cx.focus_handle();
        let activation_subscription = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        let look = crate::theme::default_look();
        sync_color_control_theme(&look);

        // Home's explorer: one collapsible section per mini app.
        let pages = ColorCompositions::PAGES;
        let navigation: Vec<NavigationEntry> = pages
            .iter()
            .map(|&(page, _)| NavigationEntry {
                page,
                selected: Arc::new(AtomicBool::new(page == pages[0].0)),
                button: Rc::default(),
            })
            .collect();
        let shell = cx.weak_entity();
        let section = cx.new(|_| NavSection::new(COMPOSITIONS, pages, &navigation, shell, look.clone()));
        let nav_size_look = look.clone();
        let accordion: Accordion = xgpui_luma::controls::accordion::new("shell-explorer")
            .template(nav_accordion::template(&nav_size_look))
            .multiple()
            .collapsible(true)
            .item_dividers(false)
            .content_padding_y(4.)
            .items(vec![
                AccordionItem::new(
                    COMPOSITIONS,
                    AccordionTrigger::new(text(msg_comp_section)),
                    AccordionContent::custom(move |_, _| section.clone().into_any_element()),
                )
                .expanded(true),
            ])
            .spawn(cx);

        let destination = Destination::Workshop;
        let sidebar_destination = Rc::new(Cell::new(destination));
        let panel_destination = sidebar_destination.clone();
        let custom_selected = Arc::new(AtomicUsize::new(0));
        let custom_rows =
            crate::custom_controls::sidebar_rows(&look, &custom_selected, cx, |this: &mut Self, index, cx| {
                this.select_custom_page(index, cx)
            });
        let workshop_sidebars = Rc::new(RefCell::new(WorkshopSidebars::default()));
        let panel_sidebars = workshop_sidebars.clone();
        let content: Rc<RefCell<gpui::AnyView>> = Rc::new(RefCell::new(cx.new(|_| Blank).into()));
        let content_view = content.clone();
        let sidebar_look = look.clone();
        let content_look = look.clone();
        let panels = xgpui_luma::controls::resizable_panels::ResizablePanelsBuilder::new("shell-panels")
            .theme(look.resizable_panels_theme())
            // The shell's rail and sidebar background are anchored to the left edge.
            .layout_direction(xgpui_luma::infra::popup_placement::LayoutDirection::LeftToRight)
            .show_border(false)
            .motion_enabled(true)
            .handle_visibility(ResizeHandleVisibility::Hover)
            .double_click_collapse(Some(ResizeCollapseBehavior::new(
                ResizeCollapseMode::Completely,
                ResizeCollapseDirection::Left,
            )))
            .panel(
                ResizablePanelSpec::new_render(move || match panel_destination.get() {
                    Destination::Workshop => {
                        let rows = panel_sidebars.borrow();
                        let group =
                            |buttons: &[Entity<Button>]| div().flex().flex_col().gap_1().children(buttons.to_vec());
                        div()
                            .id("control-workshop-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .p(px(8.))
                            .text_color(sidebar_look.chrome().body_text)
                            .child(explorer_heading(msg_heading_luma_controls, &sidebar_look))
                            .child(group(&rows.controls))
                            .child(explorer_heading(msg_heading_other_controls, &sidebar_look))
                            .child(group(&rows.other))
                            .child(explorer_heading(msg_heading_color_controls, &sidebar_look))
                            .child(group(&rows.color))
                            .into_any_element()
                    }
                    Destination::CustomControls => crate::custom_controls::sidebar(&sidebar_look, &custom_rows),
                    Destination::Settings => crate::settings::sidebar(&sidebar_look),
                    Destination::Home => div()
                        .id("explorer-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(8.))
                        .text_color(sidebar_look.chrome().body_text)
                        .child(explorer_heading(msg_heading_explorer, &sidebar_look))
                        .child(accordion.clone())
                        .into_any_element(),
                })
                .size(INITIAL_SIDEBAR_WIDTH)
                .min(MIN_SIDEBAR_WIDTH)
                .max(MAX_SIDEBAR_WIDTH),
            )
            .panel(
                ResizablePanelSpec::new_render(move || {
                    div()
                        .debug_selector(|| "shell-workspace".into())
                        .size_full()
                        .min_w_0()
                        .bg(content_look.chrome().content_background)
                        .child(content_view.borrow().clone())
                })
                .weight(1.)
                .min(MIN_WORKSPACE_WIDTH),
            )
            .spawn(cx);
        panels.clone().on_event(cx, |this: &mut Self, event, cx| {
            if let ResizablePanelsEvent::PanelHiddenChanged { panel_index: 0, hidden } = event {
                this.sidebar_hidden = *hidden;
                if let Some(workshop) = &this.workshop {
                    let hidden = *hidden;
                    workshop.update(cx, |workshop, cx| workshop.set_sidebar_hidden(hidden, cx));
                }
            }
            if let ResizablePanelsEvent::SizesChanged { sizes_px } = event
                && let Some(width) = sizes_px.first()
            {
                this.sidebar_width = px(*width);
                cx.notify();
            }
        });
        let (rail, rail_navigation) = spawn_rail(&look, destination, cx);
        let mut this = Self {
            destination,
            shell_window: None,
            settings: None,
            sidebar_destination,
            content,
            compositions: None,
            active_page: pages[0].0,
            navigation,
            workshop: None,
            workshop_sidebars,
            custom_controls: None,
            custom_selected,
            sidebar_hidden: false,
            rail_navigation,
            rail,
            focus_scope,
            look,
            panels,
            sidebar_width: INITIAL_SIDEBAR_WIDTH,
            body_origin: px(0.0),
            _activation_subscription: activation_subscription,
        };
        this.show(destination, cx);
        this
    }

    /// Screens that keep their own theme state follow the shell's.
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

    /// Switch between light and dark, recoloring the shell in the same update. Updated after the next
    /// render instead, the shell-painted traffic-light gutter and right inset change a frame after
    /// everything else (xgpui #565).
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
        // A click means the window is active; the render corrects it if not.
        if let Some(shell) = &self.shell_window {
            let colors = titlebar::shell_colors(&self.look, true, cx.platform_info().os);
            titlebar::set_shell_colors(shell, colors, cx);
        }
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
        if let Some(workshop) = &self.workshop {
            workshop.update(cx, |workshop, cx| workshop.sync_theme(mode, cx));
        }
    }

    fn switch_destination(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if self.destination == destination {
            return;
        }
        // Stop what the destination being left must not keep running (open popovers).
        if self.destination == Destination::CustomControls
            && let Some(page) = &self.custom_controls
        {
            page.update(cx, |page, cx| page.leave(cx));
        }
        self.show(destination, cx);
    }

    /// Put `destination`'s screen in the workspace, building it on first use.
    fn show(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.destination = destination;
        self.sidebar_destination.set(destination);
        let view: gpui::AnyView = match destination {
            Destination::Home => {
                let (look, page) = (self.look.clone(), self.active_page);
                let view =
                    self.compositions.get_or_insert_with(|| cx.new(|cx| ColorCompositions::new(look, cx))).clone();
                view.update(cx, |view, cx| view.activate_page(page, cx));
                view.into()
            }
            Destination::Workshop => self.workshop(cx).into(),
            Destination::CustomControls => self.custom_controls(cx).into(),
            Destination::Settings => self.settings(cx).into(),
        };
        *self.content.borrow_mut() = view;
        self.rail_navigation.update(cx, |rail, cx| rail.set_selected_id(destination.rail_id(), cx));
        self.panels.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Show one color composition from the explorer.
    fn activate(&mut self, page: &'static str, cx: &mut Context<Self>) {
        self.active_page = page;
        self.show(Destination::Home, cx);
        for entry in &self.navigation {
            entry.selected.store(entry.page == page, Ordering::Relaxed);
            if let Some(button) = entry.button.get() {
                button.update(cx, |_, cx| cx.notify());
            }
        }
    }

    /// The Control Workshop, built on first use and then retained.
    fn workshop(&mut self, cx: &mut Context<Self>) -> Entity<crate::workshop::Workshop> {
        if let Some(workshop) = &self.workshop {
            return workshop.clone();
        }
        let workshop = cx.new(|cx| crate::workshop::Workshop::new(Arc::new(self.look.studio()), cx));
        // It was not around for the theme and sidebar changes made before its first visit.
        let (mode, hidden) = (self.look.mode(), self.sidebar_hidden);
        workshop.update(cx, |workshop, cx| {
            workshop.sync_theme(mode, cx);
            workshop.set_sidebar_hidden(hidden, cx);
        });
        let built = workshop.read(cx);
        *self.workshop_sidebars.borrow_mut() = WorkshopSidebars {
            controls: built.controls_sidebar.clone(),
            other: built.other_sidebar.clone(),
            color: built.color_sidebar.clone(),
        };
        self.workshop = Some(workshop.clone());
        workshop
    }

    /// Custom Control Examples, built on first use and then retained.
    fn custom_controls(&mut self, cx: &mut Context<Self>) -> Entity<crate::custom_controls::Page> {
        if let Some(page) = &self.custom_controls {
            return page.clone();
        }
        let (look, selected) = (Arc::new(self.look.studio()), self.custom_selected.clone());
        let page = cx.new(|cx| crate::custom_controls::page(look, selected, cx));
        self.custom_controls = Some(page.clone());
        page
    }

    /// Show page `index` of Custom Control Examples and repaint its sidebar rows.
    fn select_custom_page(&mut self, index: usize, cx: &mut Context<Self>) {
        let page = self.custom_controls(cx);
        page.update(cx, |page, cx| page.select(index, cx));
        self.panels.update(cx, |_, cx| cx.notify());
        cx.notify();
    }
}

fn explorer_heading(message: fn() -> Message<'static>, look: &Look) -> impl IntoElement {
    let color = look.chrome().muted_text;
    div().px_2().py_2().text_size(px(12.)).text_color(color).child(label(message))
}

// The complete destination rail and footer of the 2026 shell.
fn spawn_rail(
    look: &Look,
    selected: Destination,
    cx: &mut Context<LumaApp>,
) -> (Entity<xgpui_luma::controls::frame::FrameControl>, Entity<SidebarControl>) {
    let item = |id: &'static str, label: fn() -> _, icon| {
        SidebarMenuItemBuilder::new(id, text(label)).icon(icon).help(text(label))
    };
    let mut menu = SidebarMenuBuilder::new("shell-destinations");
    for (id, label, icon) in [
        ("control-workshop", msg_nav_control_workshop as fn() -> _, Icon::PanelsTopLeft),
        ("custom-controls", msg_nav_custom_controls, Icon::SlidersHorizontal),
        ("home", msg_nav_color, Icon::Palette),
    ] {
        menu = menu.item(item(id, label, icon));
    }
    let navigation = xgpui_luma::controls::sidebar::new("shell-rail")
        .selected_id(selected.rail_id())
        .on_activate(cx, |app: &mut LumaApp, id, cx| {
            if let Some(destination) = Destination::from_rail_id(id.as_ref()) {
                app.switch_destination(destination, cx);
            }
        })
        .presentation(SidebarPresentation::Icons)
        .panel_template(look.sidebar_template())
        .motion_enabled(false)
        .auto_hide_scrollbar(true)
        .sidebar(
            SidebarBuilder::new("shell-rail-panel")
                .content(SidebarContentBuilder::new().group(SidebarGroupBuilder::new().menu(menu)))
                .footer(SidebarFooterBuilder::new().child(item("settings", msg_nav_settings, Icon::Settings))),
        )
        .spawn(cx);
    // A transparent, square sidebar frame with an 8 px inset.
    let frame = xgpui_luma::controls::frame::FrameBuilder::new("shell-rail-frame")
        .p(px(8.0))
        .bg(gpui::transparent_black())
        .rounded(px(0.0))
        .child(navigation.clone())
        .spawn(cx);
    (frame, navigation)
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
        let app_entity = cx.entity().downgrade();
        let background = shell_background(&self.look, window.is_window_active());
        let canvas = div()
            .size_full()
            .relative()
            .rounded(CANVAS_RADIUS)
            .overflow_hidden()
            .border(CANVAS_BORDER)
            .border_color(canvas_border_color(&self.look))
            .bg(chrome.content_background)
            .child(
                div()
                    .debug_selector(|| "shell-sidebar-fill".into())
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(self.sidebar_width)
                    .rounded_tl(CANVAS_RADIUS - CANVAS_BORDER)
                    .rounded_bl(CANVAS_RADIUS - CANVAS_BORDER)
                    .bg(chrome.panel_background),
            )
            .child(div().relative().size_full().child(self.panels.clone()));
        let body = div()
            .size_full()
            .bg(background)
            .relative()
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let _ = app_entity.update(cx, |app, cx| {
                            if app.body_origin != bounds.origin.x {
                                app.body_origin = bounds.origin.x;
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .flex()
            .child(
                div()
                    .debug_selector(|| "shell-rail-bounds".into())
                    .w(RAIL_WIDTH)
                    .flex_none()
                    .h_full()
                    .child(self.rail.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mt(CANVAS_TOP_INSET)
                    .mr(CANVAS_EDGE_INSET)
                    .mb(CANVAS_EDGE_INSET)
                    .relative()
                    .child(canvas)
                    .child(rounded_corner_mask(
                        CANVAS_RADIUS,
                        CANVAS_BORDER,
                        background,
                        canvas_border_color(&self.look),
                    )),
            );
        div()
            .luma_focus_scope(&self.focus_scope)
            .size_full()
            .flex()
            .flex_col()
            .font_family(self.look.font().unwrap_or_else(|| "System UI".into()))
            .bg(background)
            .text_color(chrome.body_text)
            .child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use xgpui_luma_l10n::{self as l10n, L10nExt};

    #[test]
    fn rail_switches_destinations_by_keyboard_and_follows_the_locale() {
        let mut app = TestAppContext::single();
        app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            xgpui_luma::key_handling::bind_default_control_keys(cx);
            crate::language::install_messages(cx).unwrap();
        });
        let (view, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            LumaApp::new(window, cx)
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.blur(cx);
            window.focus_next(cx);
        });
        cx.run_until_parked();
        // The rail reads Controls, Custom, Color.
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).destination, Destination::CustomControls));
        cx.simulate_keystrokes("up enter");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).destination, Destination::Workshop));

        cx.update(|_, cx| {
            let label = text(msg_nav_control_workshop);
            assert_eq!(label.resolve(cx).as_ref(), "Controls");
            assert!(l10n::set_locale("ar".parse().unwrap(), cx));
            assert_eq!(label.resolve(cx).as_ref(), cx.tr_message(msg_nav_control_workshop()).as_ref());
            assert_ne!(label.resolve(cx).as_ref(), "Controls");
        });
        cx.run_until_parked();

        // The title bar's toggle goes round the languages.
        cx.update(|_, cx| {
            let code = text(msg_titlebar_language_code);
            assert_eq!(code.resolve(cx).as_ref(), "AR");
            for next in ["HE", "FR", "中", "DE", "EN", "AR"] {
                crate::language::toggle_language(cx);
                assert_eq!(code.resolve(cx).as_ref(), next);
            }
        });
        cx.run_until_parked();
    }
}
