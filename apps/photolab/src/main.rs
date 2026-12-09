mod app;
#[path = "assets.rs"]
mod assets;
#[cfg(target_os = "macos")]
mod native_appearance;
mod style;
mod theme;
#[cfg(test)]
mod tests;
mod titlebar;

use assets::Assets;
use gpui::{App, KeyBinding, Menu, MenuItem, actions};

actions!(photolab_app, [Quit]);

fn quit(_: &Quit, cx: &mut App) {
    cx.quit();
}

fn main() {
    // The first `Look` built in a process pays a one-time setup cost; do it while the platform starts.
    std::thread::spawn(|| drop(theme::default_look()));
    gpui_platform::application().with_assets(Assets).run(|cx| {
        cx.on_action(quit);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus([Menu::new("photolab").items([MenuItem::action("Quit", Quit)])]);
        if let Err(error) = xgpui_luma::init(cx).and_then(|_| {
            xgpui_luma::focus::bind_default_focus_keys(cx);
            xgpui_luma::key_handling::bind_default_control_keys(cx);
            titlebar::open(cx).map(|_| ())
        }) {
            eprintln!("failed to open photolab: {error:?}");
        }
    });
}
