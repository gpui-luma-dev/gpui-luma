//! Shell composition: window setup, toolbar layout, controls and callbacks.
#[cfg(target_os = "macos")]
mod native_appearance;
use std::collections::HashMap;
use gpui::{prelude::*, *};
use xgpui_shell::{ShellApp, ShellColors, ShellOptions, ShellWindow, ShellWindowTitle, ShellDragRegion};
use xgpui_luma::focus::LumaFocusScopeExt;
use xgpui_luma_look_radix::Look;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma::theme::{LumaThemeSyncExt, ThemeMode};
use xgpui_luma::controls::resizable_panels::PanelHideMode;
use xgpui_luma_l10n::{L10nExt, Localizer};
use crate::language::messages::*;
use crate::language::{Named, label, text, toggle_language};
use crate::theme::ColorVizLookExt;
use lucide_svg_static::Icon;
use super::{LumaApp, shell_style::*};

// The Radix size-two icon button's own face. A modifier cannot shrink it: modifiers apply to the
// button root, so a smaller root clips nothing and the face overflows it, shifting the glyph.
const BUTTON_SIZE: f32 = 32.0;
const BUTTON_GAP: f32 = 6.0;
const NAVIGATION_LEADING_INSET: f32 = 4.0;
pub(super) const CLOSED_TITLEBAR_WIDTH: Pixels = px(BUTTON_SIZE + NAVIGATION_LEADING_INSET + 12.0);

pub(crate) fn open_shell(cx: &mut App) -> anyhow::Result<()> {
    let bounds = Bounds::centered(None, size(px(1400.0), px(1000.0)), cx);
    cx.open_shell_window_with_titlebar(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            #[cfg(target_os = "macos")]
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(720.0), px(480.0))),
            ..Default::default()
        },
        ShellOptions::default(),
        |window, cx| {
            window.set_shell_title(cx.tr_message(msg_app_title()).as_ref());
            let app = cx.new(|cx| LumaApp::new(window, cx));
            let titlebar = cx.new(|cx| {
                AppTitlebar::new(&app, window, cx, |titlebar, app, window, cx| {
                    let shell = window.root::<ShellWindow>().flatten();
                    let chrome = app.look.chrome();
                    let compartment_width =
                        titlebar_compartment_width(app.sidebar_width, titlebar.content_origin - app.body_origin);
                    div()
                        .size_full()
                        // The app chooses its toolbar background from Radix.
                        .bg(shell_background(&app.look, window.is_window_active()))
                        // Optical alignment with the native macOS traffic lights.
                        // Bottom padding raises the row center without shifting its background.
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
                                        .child(titlebar.button("shell-toggle-sidebar", cx, |cx| {
                                            icon_button("shell-toggle-sidebar", Icon::PanelLeft, &app.look)
                                                .on_activate(cx, |app: &mut LumaApp, cx| {
                                                    app.panels.update(cx, |panels, cx| {
                                                        panels.toggle_panel_hidden(0, PanelHideMode::Completely, cx)
                                                    });
                                                })
                                                .spawn(cx)
                                                .named(text(msg_titlebar_toggle_sidebar), cx)
                                        })),
                                )
                                .child(ShellDragRegion::new("app-navigation-drag", div().size_full()))
                                // The short separator is independent of the full-height body splitter.
                                .child(
                                    div()
                                        .debug_selector(|| "shell-separator".into())
                                        .flex_none()
                                        .w(px(1.0))
                                        .h(px(20.0))
                                        .bg(chrome.border),
                                ),
                        )
                        .child(ShellDragRegion::new(
                            "app-title-drag",
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .px_3()
                                .text_size(px(13.0))
                                .text_color(chrome.title_text)
                                .child(
                                    div()
                                        .debug_selector(|| "app-title-label".into())
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(cx.tr_message(msg_app_title())),
                                ),
                        ))
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(BUTTON_GAP))
                                .pr_2()
                                .child(titlebar.button("shell-language", cx, |cx| {
                                    icon_button("shell-language", Icon::Languages, &app.look)
                                        .content(|model, _| {
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(model.foreground())
                                                .child(label(msg_titlebar_language_code))
                                        })
                                        .on_activate(cx, |_: &mut LumaApp, cx| toggle_language(cx))
                                        .spawn(cx)
                                        .named(text(msg_titlebar_toggle_language), cx)
                                }))
                                .child(titlebar.button("shell-theme", cx, |cx| {
                                    icon_button("shell-theme", Icon::Sun, &app.look)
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
                                        .on_activate(cx, move |app: &mut LumaApp, cx| {
                                            let mode = match app.look.mode() {
                                                ThemeMode::Light => ThemeMode::Dark,
                                                ThemeMode::Dark => ThemeMode::Light,
                                            };
                                            app.look.set_mode(mode);
                                            app.sync_theme(mode, cx);
                                            super::sync_color_control_theme(&app.look);
                                            cx.bump_luma_theme_revision();
                                            cx.notify();
                                            // Recolor the shell in this same update. Updated after the next
                                            // render instead, the shell-painted traffic-light gutter and right
                                            // inset change a frame after everything else (xgpui #565). A click
                                            // means the window is active; the render below corrects it if not.
                                            if let Some(shell) = &shell {
                                                let colors = shell_colors(&app.look, true, cx.platform_info().os);
                                                set_shell_colors(shell, colors, cx);
                                            }
                                        })
                                        .spawn(cx)
                                        .named(text(msg_titlebar_toggle_theme), cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            (titlebar, app)
        },
    )?;
    cx.activate(true);
    Ok(())
}

// The splitter's one-pixel stroke starts at the panel boundary. The titlebar
// stroke occupies the last pixel of its compartment, hence the extra pixel.
pub(super) fn titlebar_compartment_width(sidebar_width: Pixels, content_origin: Pixels) -> Pixels {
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
        // Dense: the focus ring paints inside the face. A ring gutter would make the button taller
        // than the 32 px title bar row, and layout would top-align it instead of centering it.
        .compact()
        .size(xgpui_luma_look_radix::ButtonSize::Two)
        .with_template_modifier(move |root, _| root.debug_selector(move || id.into()))
}

type Button = xgpui_luma::controls::button::Button;

type TitlebarTemplate = Box<dyn Fn(&mut TitlebarState, &mut LumaApp, &mut Window, &mut Context<LumaApp>) -> AnyElement>;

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
        cx: &mut Context<LumaApp>,
        build: impl FnOnce(&mut Context<LumaApp>) -> Entity<Button>,
    ) -> Entity<Button> {
        self.buttons.entry(id).or_insert_with(|| build(cx)).clone()
    }
}

/// The shell's header colors for the app's look.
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

/// Rendering/lifecycle adapter; all application UI is declared above at the shell call.
struct AppTitlebar {
    app: WeakEntity<LumaApp>,
    state: TitlebarState,
    template: TitlebarTemplate,
    focus_scope: FocusHandle,
    colors: Option<ShellColors>,
    _subscription: Subscription,
    _activation_subscription: Subscription,
    _locale_subscription: Subscription,
    #[cfg(target_os = "macos")]
    native_mode: Option<ThemeMode>,
}

impl AppTitlebar {
    fn new(
        app: &Entity<LumaApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
        template: impl Fn(&mut TitlebarState, &mut LumaApp, &mut Window, &mut Context<LumaApp>) -> AnyElement + 'static,
    ) -> Self {
        Self {
            app: app.downgrade(),
            state: TitlebarState::default(),
            template: Box::new(template),
            focus_scope: cx.focus_handle(),
            colors: None,
            _subscription: cx.observe(app, |_, _, cx| cx.notify()),
            _activation_subscription: cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            _locale_subscription: cx.observe_global_in::<Localizer>(window, |_, window, cx| {
                window.set_shell_title(cx.tr_message(msg_app_title()).as_ref());
                cx.notify();
            }),
            #[cfg(target_os = "macos")]
            native_mode: None,
        }
    }
}

impl Render for AppTitlebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                _window.defer(cx, move |window, _cx| {
                    if let Err(error) = native_appearance::sync(window, mode) {
                        log::warn!("could not synchronize native appearance: {error:#}");
                    }
                    window.refresh();
                });
            }
        }
        let colors = shell_colors(&app.read(cx).look, _window.is_window_active(), cx.platform_info().os);
        if self.colors != Some(colors) {
            self.colors = Some(colors);
            // Update the shell after rendering, when its root entity is available.
            // The shell owns the entire header, including native-control gutters.
            _window.defer(cx, move |window, cx| {
                if let Some(shell) = window.root::<ShellWindow>().flatten() {
                    set_shell_colors(&shell, colors, cx);
                }
            });
        }
        let composition = app.update(cx, |app, cx| (self.template)(&mut self.state, app, _window, cx));
        let header = cx.entity().downgrade();
        div()
            .luma_focus_scope(&self.focus_scope)
            .size_full()
            .font_family("System UI")
            .relative()
            .debug_selector(|| "app-toolbar-bounds".into())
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
