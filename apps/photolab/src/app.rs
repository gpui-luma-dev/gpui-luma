//! photolab's content: the shell-2026 layout (rail, resizable sidebar, rounded workspace) on Radix.
use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{Context, Entity, FocusHandle, IntoElement, Pixels, Render, Window, div, prelude::*, px, transparent_black};
use lucide_svg_static::Icon;
use xgpui_luma::controls::frame::{FrameBuilder, FrameControl};
use xgpui_luma::controls::resizable_panels::{
    ResizablePanelSpec, ResizablePanels, ResizablePanelsEvent, ResizablePanelsEventExt, ResizeCollapseBehavior,
    ResizeCollapseDirection, ResizeCollapseMode, ResizeHandleVisibility,
};
use xgpui_luma::controls::sidebar::{
    SidebarBuilder, SidebarContentBuilder, SidebarControl, SidebarFooterBuilder, SidebarGroupBuilder,
    SidebarMenuBuilder, SidebarMenuItemBuilder, SidebarPresentation,
};
use xgpui_luma::focus::LumaFocusScopeExt;
use xgpui_luma::key_handling::ActivateControl;
use xgpui_luma_look_radix::{Look, RadixSize};

use crate::style::*;
use crate::theme::PhotolabLookExt;
use crate::develop_panel::DevelopPanel;
use crate::viewport::Viewport;

/// A module of the develop workflow, one rail destination each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Develop,
    Masks,
    Curves,
}

impl Destination {
    pub(crate) const ALL: [Destination; 3] = [Self::Develop, Self::Masks, Self::Curves];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Develop => "develop",
            Self::Masks => "masks",
            Self::Curves => "curves",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Develop => "Develop",
            Self::Masks => "Masks",
            Self::Curves => "Curves / HSL",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Develop => Icon::SlidersHorizontal,
            Self::Masks => Icon::Layers,
            Self::Curves => Icon::Spline,
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|destination| destination.id() == id)
    }
}

pub struct PhotolabApp {
    focus_scope: FocusHandle,
    pub(crate) look: Arc<Look>,
    pub(crate) panels: Entity<ResizablePanels>,
    rail: Entity<FrameControl>,
    pub(crate) viewport: Entity<Viewport>,
    rail_navigation: Entity<SidebarControl>,
    destination: Rc<Cell<Destination>>,
    pub(crate) sidebar_width: Pixels,
    /// Left edge of the body in window coordinates; the title bar aligns its separator to it.
    pub(crate) body_origin: Pixels,
}

impl PhotolabApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_scope = cx.focus_handle();
        window.focus(&focus_scope, cx);
        let look = crate::theme::default_look();
        crate::theme::sync_color_controls(&look);
        let destination = Rc::new(Cell::new(Destination::Develop));

        // Wide gamut, so the linear Display P3 surface shows its full range where the display allows it.
        // A window that cannot honor it falls back to sRGB; the status reports what applied.
        let _ = window.set_color_mode(gpui::WindowColorMode::WideGamutSdr);
        let viewport = cx.new(|_| Viewport::new(look.clone()));
        let develop = cx.new(|cx| DevelopPanel::new(&look, viewport.clone(), cx));
        let panels = spawn_panels(&look, &destination, &viewport, &develop, cx);
        let (rail, rail_navigation) = spawn_rail(&look, cx);
        panels.clone().on_event(cx, |this: &mut Self, event, cx| {
            if let ResizablePanelsEvent::SizesChanged { sizes_px } = event
                && let Some(width) = sizes_px.first()
            {
                this.sidebar_width = px(*width);
                cx.notify();
            }
        });
        Self {
            focus_scope,
            look,
            panels,
            rail,
            viewport,
            rail_navigation,
            destination,
            sidebar_width: INITIAL_SIDEBAR_WIDTH,
            body_origin: px(0.0),
        }
    }

    #[cfg(test)]
    pub(crate) fn rail_navigation(&self) -> &Entity<SidebarControl> {
        &self.rail_navigation
    }

    #[cfg(test)]
    pub(crate) fn destination(&self) -> Destination {
        self.destination.get()
    }

    /// Ask for a file, then open it in the viewport.
    pub(crate) fn open_file(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open raw photo".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.open_path(path, cx));
            }
        })
        .detach();
    }

    pub(crate) fn open_path(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.viewport.update(cx, |viewport, cx| viewport.open_path(path, cx));
    }

    pub(crate) fn switch_destination(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if self.destination.get() == destination {
            return;
        }
        self.destination.set(destination);
        self.rail_navigation.update(cx, |rail, cx| rail.set_selected_id(destination.id(), cx));
        // The panels render from the shared destination; ask them to re-render.
        self.panels.update(cx, |_, cx| cx.notify());
        cx.notify();
    }
}

impl Render for PhotolabApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chrome = self.look.chrome();
        let app = cx.entity().downgrade();
        let body = div()
            .size_full()
            .bg(shell_background(&self.look, window.is_window_active()))
            .relative()
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let _ = app.update(cx, |app, cx| {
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
                    .debug_selector(|| "photolab-rail-bounds".into())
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
                    .rounded(CANVAS_RADIUS)
                    .overflow_hidden()
                    .border(CANVAS_BORDER)
                    .border_color(canvas_border_color(&self.look))
                    // Paint the canvas here: GPUI cannot clip child fills to rounded corners.
                    .bg(chrome.content_background)
                    .child(
                        div()
                            .debug_selector(|| "photolab-sidebar-fill".into())
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(self.sidebar_width)
                            .rounded_tl(CANVAS_RADIUS - CANVAS_BORDER)
                            .rounded_bl(CANVAS_RADIUS - CANVAS_BORDER)
                            .bg(chrome.panel_background),
                    )
                    .child(div().relative().size_full().child(self.panels.clone())),
            );
        div()
            .luma_focus_scope(&self.focus_scope)
            // While cropping, Return applies the crop. A button clicked earlier keeps the keyboard
            // focus and would otherwise be pressed again, so take the key before it gets there. An
            // open list keeps it, to choose its item.
            .capture_action(cx.listener(|this, action: &ActivateControl, _, cx| {
                this.viewport.update(cx, |viewport, cx| {
                    if action.key.as_ref() == "enter" && viewport.is_cropping() && !viewport.is_menu_open() {
                        viewport.finish_crop(cx);
                        cx.stop_propagation();
                    }
                });
            }))
            .on_action(cx.listener(|this, _: &crate::Open, _, cx| this.open_file(cx)))
            .on_action(cx.listener(|this, _: &crate::ToggleOriginal, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.toggle_original(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::ToggleCrop, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.toggle_crop(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::ApplyCrop, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.finish_crop(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::CancelCrop, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.cancel_crop(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::SwapCropRatio, _, cx| {
                this.viewport.update(cx, |viewport, cx| {
                    if viewport.is_cropping() {
                        viewport.swap_crop_ratio(cx)
                    }
                });
            }))
            .on_action(cx.listener(|this, _: &crate::RotateLeft, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.rotate_left(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::RotateRight, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.rotate_right(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::FlipHorizontal, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.flip_horizontal(cx));
            }))
            .on_action(cx.listener(|this, _: &crate::FlipVertical, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.flip_vertical(cx));
            }))
            .size_full()
            .flex()
            .flex_col()
            .font_family("System UI")
            .bg(shell_background(&self.look, window.is_window_active()))
            .text_color(chrome.body_text)
            .child(div().flex_1().min_h_0().child(body))
    }
}

/// Placeholder text for a region whose content arrives with the engine.
fn placeholder(look: &Look, text: String) -> gpui::Div {
    div().size_full().p(px(12.0)).text_size(px(12.0)).text_color(look.chrome().muted_text).child(text)
}

fn spawn_panels(
    look: &Arc<Look>,
    destination: &Rc<Cell<Destination>>,
    viewport: &Entity<Viewport>,
    develop: &Entity<DevelopPanel>,
    cx: &mut Context<PhotolabApp>,
) -> Entity<ResizablePanels> {
    let sidebar_look = look.clone();
    let sidebar_destination = destination.clone();
    let (viewport, develop) = (viewport.clone(), develop.clone());
    // Radix size 1: the compact handle.
    xgpui_luma_look_radix::resizable_panels_builder(&look.with_size(RadixSize::One), "photolab-panels")
        .show_border(false)
        .motion_enabled(true)
        .handle_visibility(ResizeHandleVisibility::Hover)
        .double_click_collapse(Some(ResizeCollapseBehavior::new(
            ResizeCollapseMode::Completely,
            ResizeCollapseDirection::Left,
        )))
        .panel(
            ResizablePanelSpec::new_render(move || {
                let content = match sidebar_destination.get() {
                    Destination::Develop => develop.clone().into_any_element(),
                    other => placeholder(&sidebar_look, format!("{} controls", other.label())).into_any_element(),
                };
                div().debug_selector(|| "photolab-sidebar".into()).size_full().child(content)
            })
            .size(INITIAL_SIDEBAR_WIDTH)
            .min(MIN_SIDEBAR_WIDTH)
            .max(MAX_SIDEBAR_WIDTH),
        )
        .panel(
            ResizablePanelSpec::new_render(move || {
                div().debug_selector(|| "photolab-workspace".into()).size_full().min_w_0().child(viewport.clone())
            })
            .weight(1.0)
            .min(MIN_WORKSPACE_WIDTH),
        )
        .spawn(cx)
}

fn spawn_rail(look: &Look, cx: &mut Context<PhotolabApp>) -> (Entity<FrameControl>, Entity<SidebarControl>) {
    let mut menu = SidebarMenuBuilder::new("photolab-destinations");
    for destination in Destination::ALL {
        menu = menu.item(
            SidebarMenuItemBuilder::new(destination.id(), destination.label())
                .icon(destination.icon())
                .help(destination.label()),
        );
    }
    let navigation = xgpui_luma_look_radix::sidebar_builder(look, "photolab-rail")
        .selected_id(Destination::Develop.id())
        .on_activate(cx, |app: &mut PhotolabApp, id, cx| {
            if let Some(destination) = Destination::from_id(id.as_ref()) {
                app.switch_destination(destination, cx);
            }
        })
        // Keep the rail in icon mode independently of the inner resizable sidebar.
        .presentation(SidebarPresentation::Icons)
        .motion_enabled(false)
        .auto_hide_scrollbar(true)
        .sidebar(
            SidebarBuilder::new("photolab-rail-panel")
                .content(SidebarContentBuilder::new().group(SidebarGroupBuilder::new().menu(menu)))
                .footer(
                    SidebarFooterBuilder::new()
                        .child(SidebarMenuItemBuilder::new("help", "Help").icon(Icon::CircleQuestionMark)),
                ),
        )
        .spawn(cx);
    // shell-2026's transparent, square sidebar frame has an 8 px inset.
    let frame = FrameBuilder::new("photolab-rail-frame")
        .p(px(8.0))
        .bg(transparent_black())
        .rounded(px(0.0))
        .child(navigation.clone())
        .spawn(cx);
    (frame, navigation)
}
