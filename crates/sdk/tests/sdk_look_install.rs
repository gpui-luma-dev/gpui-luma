//! Its own test binary: installing a look is process-wide.

use gpui_luma::controls::button::StyledButtonTemplate;
use gpui_luma::controls::button_family::ButtonFamilyRole;
use gpui_luma::look::SdkLook;
use gpui_luma::style::{PartRead, StyleBinding};
use gpui_luma::theme::{InteractionState, ThemeMode};

/// What controls built without a template or theme draw with.
#[test]
fn controls_without_a_template_follow_the_installed_look() {
    // Built before the install, as the cached default templates may be.
    let binding = StyleBinding::sdk("card");
    let template = StyledButtonTemplate::<()>::sdk();
    let read = || {
        let face = template.resolve_face(ButtonFamilyRole::Text, InteractionState::default(), 1.0);
        (binding.resolve(&[], 1.0).root().color("background"), face.root().color("background"))
    };
    let light = read();

    let look = SdkLook::new(ThemeMode::Dark);
    assert_eq!(read(), light, "a look changes nothing until it is installed");
    look.install();
    let dark = read();
    assert_ne!(dark.0, light.0);
    assert_ne!(dark.1, light.1);

    look.set_mode(ThemeMode::Light);
    assert_eq!(read(), light);
}
