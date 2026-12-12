//! Window setup and title bar: the shell paints the header; photolab declares its controls.
use std::collections::HashMap;

use gpui::{prelude::*, *};
use lucide_svg_static::Icon;
use xgpui_luma::controls::resizable_panels::PanelHideMode;
use xgpui_luma::focus::LumaFocusScopeExt;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma::theme::{LumaThemeSyncExt, ThemeMode};
use xgpui_luma_look_radix::Look;
use xgpui_shell::{ShellApp, ShellColors, ShellDragRegion, ShellOptions, ShellWindow, ShellWindowTitle};

use crate::app::PhotolabApp;
use crate::style::*;
use crate::theme::PhotolabLookExt;

const BUTTON_SIZE: f32 = 28.0;
const BUTTON_GAP: f32 = 6.0;
const NAVIGATION_LEADING_INSET: f32 = 4.0;
const WINDOW_TITLE: &str = "photolab";
/// The title bar compartment never narrows past the sidebar toggle.
pub(crate) const CLOSED_TITLEBAR_WIDTH: Pixels = px(BUTTON_SIZE + NAVIGATION_LEADING_INSET + 12.0);

pub(crate) fn open(
    cx: &mut App,
    path: Option<std::path::PathBuf>,
) -> anyhow::Result<(WindowHandle<ShellWindow>, Entity<PhotolabApp>)> {
    let bounds = Bounds::centered(None, size(px(1400.0), px(1000.0)), cx);
    let mut content = None;
    let window = cx.open_shell_window_with_titlebar(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            #[cfg(target_os = "macos")]
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(720.0), px(480.0))),
            ..Default::default()
        },
        ShellOptions::default(),
        |window, cx| {
            window.set_shell_title(WINDOW_TITLE);
            let app = cx.new(|cx| PhotolabApp::new(window, cx));
            content = Some(app.clone());
            let titlebar = cx.new(|cx| {
                Titlebar::new(&app, window, cx, |titlebar, app, window, cx| {
                    let shell = window.root::<ShellWindow>().flatten();
                    let chrome = app.look.chrome();
                    let compartment_width =
                        titlebar_compartment_width(app.sidebar_width, titlebar.content_origin - app.body_origin);
                    div()
                        .size_full()
                        .bg(shell_background(&app.look, window.is_window_active()))
                        // Optical alignment with the native macOS traffic lights.
                        .pb(if cx.platform_info().os == OperatingSystem::Mac && !window.is_fullscreen() {
                            px(4.)
                        } else {
                            px(0.)
                        })
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .h_full()
                                .w(compartment_width)
                                .flex_none()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .pl(px(NAVIGATION_LEADING_INSET))
                                        .flex()
                                        .items_center()
                                        .gap(px(BUTTON_GAP))
                                        .child(titlebar.button("photolab-toggle-sidebar", cx, |cx| {
                                            icon_button("photolab-toggle-sidebar", Icon::PanelLeft, &app.look)
                                                .on_activate(cx, |app: &mut PhotolabApp, cx| {
                                                    app.panels.update(cx, |panels, cx| {
                                                        panels.toggle_panel_hidden(0, PanelHideMode::Completely, cx)
                                                    });
                                                })
                                                .spawn(cx)
                                        })),
                                )
                                .child(ShellDragRegion::new("photolab-navigation-drag", div().size_full()))
                                // The short separator is independent of the full-height body splitter.
                                .child(
                                    div()
                                        .debug_selector(|| "photolab-separator".into())
                                        .flex_none()
                                        .w(px(1.0))
                                        .h(px(20.0))
                                        .bg(chrome.border),
                                ),
                        )
                        .child(ShellDragRegion::new(
                            "photolab-title-drag",
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .px_3()
                                .text_size(px(13.0))
                                .text_color(chrome.title_text)
                                .child(
                                    div()
                                        .debug_selector(|| "photolab-title-label".into())
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(window.shell_title()),
                                ),
                        ))
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(BUTTON_GAP))
                                .pr_2()
                                .child(titlebar.button("photolab-open", cx, |cx| {
                                    icon_button("photolab-open", Icon::FolderOpen, &app.look)
                                        .on_activate(cx, |app: &mut PhotolabApp, cx| app.open_file(cx))
                                        .spawn(cx)
                                }))
                                .child(titlebar.button("photolab-theme", cx, |cx| {
                                    icon_button("photolab-theme", Icon::Sun, &app.look)
                                        .content({
                                            let look = app.look.clone();
                                            move |model, _| {
                                                let icon = if look.mode() == ThemeMode::Dark {
                                                    Icon::Sun
                                                } else {
                                                    Icon::Moon
                                                };
                                                xgpui_luma::infra::icon::lucide_icon(
                                                    icon,
                                                    model.foreground(),
                                                    model.icon_size(),
                                                )
                                            }
                                        })
                                        .on_activate(cx, move |app: &mut PhotolabApp, cx| {
                                            let mode = match app.look.mode() {
                                                ThemeMode::Light => ThemeMode::Dark,
                                                ThemeMode::Dark => ThemeMode::Light,
                                            };
                                            app.look.set_mode(mode);
                                            crate::theme::sync_color_controls(&app.look);
                                            cx.bump_luma_theme_revision();
                                            cx.notify();
                                            // Recolor the shell in this same update; updated after the next render,
                                            // the traffic-light gutter and right inset change a frame late.
                                            if let Some(shell) = &shell {
                                                let colors = shell_colors(&app.look, true, cx.platform_info().os);
                                                set_shell_colors(shell, colors, cx);
                                            }
                                        })
                                        .spawn(cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            (titlebar, app)
        },
    )?;
    // The shell invokes its content builder synchronously on successful open.
    let content = content.ok_or_else(|| anyhow::anyhow!("shell did not construct photolab content"))?;
    if let Some(path) = path {
        content.update(cx, |app, cx| app.open_path(path, cx));
    }
    cx.activate(true);
    Ok((window, content))
}

// The splitter's one-pixel stroke starts at the panel boundary. The title bar
// stroke occupies the last pixel of its compartment, hence the extra pixel.
pub(crate) fn titlebar_compartment_width(sidebar_width: Pixels, content_origin: Pixels) -> Pixels {
    // Follow the shrinking pane until reaching the parked position, keeping
    // the separator clear of the navigation controls throughout the transition.
    (RAIL_WIDTH + CANVAS_BORDER + sidebar_width - content_origin + px(1.0)).max(CLOSED_TITLEBAR_WIDTH)
}

fn icon_button(id: &'static str, icon: Icon, look: &Look) -> xgpui_luma_look_radix::Button {
    xgpui_luma_look_radix::Button::new(id)
        .role(xgpui_luma::controls::button_family::ButtonFamilyRole::Icon)
        .content(move |model, _| xgpui_luma::infra::icon::lucide_icon(icon, model.foreground(), model.icon_size()))
        .look(look)
        .content_only()
        .size(xgpui_luma_look_radix::ButtonSize::Two)
        .with_template_modifier(move |root, _| root.debug_selector(move || id.into()).size(px(BUTTON_SIZE)))
}

type Button = xgpui_luma::controls::button::Button;
type TitlebarTemplate =
    Box<dyn Fn(&mut TitlebarState, &mut PhotolabApp, &mut Window, &mut Context<PhotolabApp>) -> AnyElement>;

/// Retain controls across renders, so inline declarations bind callbacks only once.
#[derive(Default)]
struct TitlebarState {
    buttons: HashMap<&'static str, Entity<Button>>,
    content_origin: Pixels,
}

impl TitlebarState {
    fn button(
        &mut self,
        id: &'static str,
        cx: &mut Context<PhotolabApp>,
        build: impl FnOnce(&mut Context<PhotolabApp>) -> Entity<Button>,
    ) -> Entity<Button> {
        self.buttons.entry(id).or_insert_with(|| build(cx)).clone()
    }
}

/// The shell's header colors for photolab's look.
fn shell_colors(look: &Look, active: bool, os: OperatingSystem) -> ShellColors {
    let background = shell_rgb(shell_background(look, active));
    let chrome = look.chrome();
    ShellColors {
        header: background,
        text: shell_rgb(chrome.title_text),
        // Preserve the seamless macOS header without painting over shell chrome.
        border: if os == OperatingSystem::Mac {
            background
        } else {
            shell_rgb(chrome.border)
        },
        hover: shell_rgb(look.interaction_colors().hovered),
    }
}

/// The shell paints the whole header, including the native-control gutters.
fn set_shell_colors(shell: &Entity<ShellWindow>, colors: ShellColors, cx: &mut App) {
    shell.update(cx, |shell, cx| {
        shell.set_options(
            ShellOptions { titlebar_background: Some(colors.header), colors: Some(colors), ..Default::default() },
            cx,
        );
    });
}

/// Rendering and lifecycle adapter; all application UI is declared above at the shell call.
struct Titlebar {
    app: WeakEntity<PhotolabApp>,
    state: TitlebarState,
    template: TitlebarTemplate,
    focus_scope: FocusHandle,
    colors: Option<ShellColors>,
    _subscription: Subscription,
    _activation_subscription: Subscription,
    #[cfg(target_os = "macos")]
    native_mode: Option<ThemeMode>,
}

impl Titlebar {
    fn new(
        app: &Entity<PhotolabApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
        template: impl Fn(&mut TitlebarState, &mut PhotolabApp, &mut Window, &mut Context<PhotolabApp>) -> AnyElement
        + 'static,
    ) -> Self {
        Self {
            app: app.downgrade(),
            state: TitlebarState::default(),
            template: Box::new(template),
            focus_scope: cx.focus_handle(),
            colors: None,
            _subscription: cx.observe(app, |_, _, cx| cx.notify()),
            _activation_subscription: cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            #[cfg(target_os = "macos")]
            native_mode: None,
        }
    }
}

impl Render for Titlebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app) = self.app.upgrade() else {
            return div().into_any_element();
        };
        #[cfg(target_os = "macos")]
        {
            let mode = app.read(cx).look.mode();
            if !cx.is_test() && self.native_mode != Some(mode) {
                self.native_mode = Some(mode);
                // Apply after rendering, outside AppKit's layout callbacks. This changes
                // this window's native controls, never the system or other app windows.
                window.defer(cx, move |window, _cx| {
                    if let Err(error) = crate::native_appearance::sync(window, mode) {
                        log::warn!("could not synchronize photolab native appearance: {error:#}");
                    }
                    window.refresh();
                });
            }
        }
        let colors = shell_colors(&app.read(cx).look, window.is_window_active(), cx.platform_info().os);
        if self.colors != Some(colors) {
            self.colors = Some(colors);
            // Update the shell after rendering, when its root entity is available.
            window.defer(cx, move |window, cx| {
                if let Some(shell) = window.root::<ShellWindow>().flatten() {
                    set_shell_colors(&shell, colors, cx);
                }
            });
        }
        let composition = app.update(cx, |app, cx| (self.template)(&mut self.state, app, window, cx));
        let header = cx.entity().downgrade();
        div()
            .luma_focus_scope(&self.focus_scope)
            .size_full()
            .font_family("System UI")
            .relative()
            .debug_selector(|| "photolab-toolbar-bounds".into())
            .child(composition)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = header.update(cx, |header, cx| {
                            if header.state.content_origin != bounds.origin.x {
                                header.state.content_origin = bounds.origin.x;
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }
}

/// The shell API accepts opaque sRGB 0xRRGGBB values.
fn shell_rgb(color: Hsla) -> u32 {
    let color = color.to_rgb();
    ((color.r * 255.).round() as u32) << 16 | ((color.g * 255.).round() as u32) << 8 | (color.b * 255.).round() as u32
}
