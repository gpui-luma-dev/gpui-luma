//! Bundled fonts, so text renders the same on every platform.
use std::borrow::Cow;

const FONTS: [&[u8]; 7] = [
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/InterVariable.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansArabic-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansArabic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansHebrew-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansHebrew.ttf"),
    include_bytes!("../assets/fonts/ibm-plex-mono/IBMPlexMono-IBMPlexMonoRegular.ttf"),
];

/// Register the bundled fonts with GPUI. Call once at startup, before any window opens.
pub(crate) fn register(cx: &mut gpui::App) -> anyhow::Result<()> {
    cx.text_system().add_fonts(FONTS.into_iter().map(Cow::Borrowed).collect())
}
