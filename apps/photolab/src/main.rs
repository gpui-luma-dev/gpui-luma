//! photolab: a GPU raw develop app, built on the Luma SDK with the Radix look and the shell-2026 layout.
//!
//! - `engine/`: decode, color science and the GPU pipeline. It takes plain data and renders into a
//!   texture, with no UI types except `engine::present`, so it can become its own crate.
//! - `viewport/`: the image view: camera, histogram, original toggle and the crop editor.
//! - `develop_panel/`: the sidebar of sliders and pickers bound to the viewport's adjustments.
//! - `app`, `titlebar`, `style`, `theme`: the shell around them.
//! - `cli`, `render`: `photolab --render` draws one frame headlessly to a PNG.

mod app;
mod cli;
mod color_status;
mod darkroom;
mod develop_panel;
mod engine;
mod histogram_view;
mod render;
#[path = "assets.rs"]
mod assets;
#[cfg(target_os = "macos")]
mod native_appearance;
mod style;
mod theme;
#[cfg(test)]
mod tests;
mod titlebar;
mod viewport;

use assets::Assets;
use gpui::{App, KeyBinding, Menu, MenuItem, actions};

actions!(
    photolab_app,
    [
        Quit,
        Open,
        ToggleOriginal,
        ToggleCrop,
        ApplyCrop,
        CancelCrop,
        SwapCropRatio,
        RotateLeft,
        RotateRight,
        FlipHorizontal,
        FlipVertical
    ]
);

fn quit(_: &Quit, cx: &mut App) {
    cx.quit();
}

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-o", Open, None),
        // As in Lightroom.
        KeyBinding::new("\\", ToggleOriginal, None),
        KeyBinding::new("r", ToggleCrop, None),
        KeyBinding::new("enter", ApplyCrop, None),
        KeyBinding::new("escape", CancelCrop, None),
        KeyBinding::new("x", SwapCropRatio, None),
        KeyBinding::new("cmd-[", RotateLeft, None),
        KeyBinding::new("cmd-]", RotateRight, None),
    ]);
}

fn main() {
    // Warnings from everything, and photolab's own notes; `RUST_LOG` overrides both.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,photolab=info")).init();
    let (path, darkroom) = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Command::Window(path)) => (path, false),
        Ok(cli::Command::Darkroom(path)) => (path, true),
        Ok(cli::Command::Render(options)) => {
            if let Err(error) = render::run(&options) {
                eprintln!("photolab --render: {error:#}");
                std::process::exit(1);
            }
            return;
        }
        Err(error) => {
            eprintln!("photolab: {error:#}");
            std::process::exit(2);
        }
    };
    // The first `Look` built in a process pays a one-time setup cost; do it while the platform starts.
    std::thread::spawn(|| drop(theme::default_look()));
    luma_app_parley::application().with_assets(Assets).run(move |cx| {
        luma_app_parley::install(cx);
        cx.on_action(quit);
        bind_keys(cx);
        cx.set_menus([
            Menu::new("photolab").items([MenuItem::action("Open…", Open), MenuItem::action("Quit", Quit)]),
            Menu::new("Image").items([
                MenuItem::action("Show Original", ToggleOriginal),
                MenuItem::action("Crop", ToggleCrop),
                MenuItem::action("Rotate Left", RotateLeft),
                MenuItem::action("Rotate Right", RotateRight),
                MenuItem::action("Flip Horizontal", FlipHorizontal),
                MenuItem::action("Flip Vertical", FlipVertical),
            ]),
        ]);
        if let Err(error) = xgpui_luma::init(cx).and_then(|_| {
            xgpui_luma::focus::bind_default_focus_keys(cx);
            xgpui_luma::key_handling::bind_default_control_keys(cx);
            if darkroom {
                darkroom::open(cx, path).map(|_| ())
            } else {
                titlebar::open(cx, path).map(|_| ())
            }
        }) {
            eprintln!("failed to open photolab: {error:?}");
        }
    });
}
