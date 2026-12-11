mod app;
mod cli;
mod color_status;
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

actions!(photolab_app, [Quit, Open, ToggleOriginal]);

fn quit(_: &Quit, cx: &mut App) {
    cx.quit();
}

fn main() {
    let path = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Command::Window(path)) => path,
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
    gpui_platform::application().with_assets(Assets).run(move |cx| {
        cx.on_action(quit);
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-o", Open, None),
            // As in Lightroom.
            KeyBinding::new("\\", ToggleOriginal, None),
        ]);
        cx.set_menus([Menu::new("photolab").items([
            MenuItem::action("Open…", Open),
            MenuItem::action("Show Original", ToggleOriginal),
            MenuItem::action("Quit", Quit),
        ])]);
        if let Err(error) = xgpui_luma::init(cx).and_then(|_| {
            xgpui_luma::focus::bind_default_focus_keys(cx);
            xgpui_luma::key_handling::bind_default_control_keys(cx);
            titlebar::open(cx, path).map(|_| ())
        }) {
            eprintln!("failed to open photolab: {error:?}");
        }
    });
}
