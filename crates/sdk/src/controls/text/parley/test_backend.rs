//! A real Parley text system for the headless tests, with sample fonts for Latin, Hebrew and Arabic so shaping,
//! bidirectional reordering and fallback behave the same on every platform.
use std::sync::Arc;

use gpui::{Font, FontFallbacks};

const PLEX: &[u8] = include_bytes!("../../../../tests/fonts/IBMPlexSans-Regular.ttf");
const INTER: &[u8] = include_bytes!("../../../../tests/fonts/InterVariable.ttf");
const ARABIC: &[u8] = include_bytes!("../../../../tests/fonts/NotoSansArabic.ttf");
const HEBREW: &[u8] = include_bytes!("../../../../tests/fonts/NotoSansHebrew.ttf");

/// The Parley text system the tests run on.
pub(in crate::controls) fn backend() -> Arc<xgpui_parley::ParleyTextSystem> {
    let mut fonts = xgpui_parley::parley::FontContext::new();
    for data in [PLEX, INTER, ARABIC, HEBREW] {
        fonts
            .collection
            .register_fonts(xgpui_parley::parley::fontique::Blob::new(Arc::new(data.to_vec())), None);
    }
    Arc::new(xgpui_parley::ParleyTextSystem::new(fonts, "IBM Plex Sans").expect("Parley text system"))
}

/// The tests' font: Plex with Hebrew and Arabic fallbacks.
pub(in crate::controls) fn font() -> Font {
    let mut font = gpui::font("IBM Plex Sans");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec!["Noto Sans Hebrew".into(), "Noto Sans Arabic".into()]));
    font
}
