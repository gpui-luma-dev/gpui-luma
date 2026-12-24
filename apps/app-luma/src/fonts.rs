//! Fonts for the Parley text system, which the app uses for all text.
use std::sync::Arc;

use xgpui_parley::parley::{
    FontContext,
    fontique::{Blob, FallbackKey, FontInfoOverride, Script},
};

const FONTS: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/InterVariable.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansArabic-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansArabic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSansHebrew-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansHebrew.ttf"),
];

/// A script's faces in `FONTS`, in fallback order: a matched IBM Plex face, then Noto for what Plex lacks.
struct ScriptFaces {
    script: [u8; 4],
    faces: [usize; 2],
}

const SCRIPT_FACES: [ScriptFaces; 2] =
    [ScriptFaces { script: *b"Arab", faces: [2, 3] }, ScriptFaces { script: *b"Hebr", faces: [4, 5] }];

pub(crate) fn parley_text_system() -> anyhow::Result<Arc<xgpui_parley::ParleyTextSystem>> {
    let mut fonts = FontContext::new();
    let mut families = Vec::new();
    for data in FONTS {
        families.push(
            fonts
                .collection
                .register_fonts(Blob::new(Arc::new(data.to_vec())), None)
                .into_iter()
                .map(|(family, _)| family)
                .collect::<Vec<_>>(),
        );
    }
    // The SDK theme and the app ask for "System UI", which names no installed font: GPUI would fall back to
    // the platform's (Helvetica on macOS). Register Plex Sans under that name too, so every platform draws the
    // same face, the one the Arabic and Hebrew faces are drawn to match.
    fonts.collection.register_fonts(
        Blob::new(Arc::new(FONTS[0].to_vec())),
        Some(FontInfoOverride { family_name: Some("System UI"), ..FontInfoOverride::default() }),
    );
    // The system's own face for these scripts would otherwise win the script fallback. IBM Plex Sans Arabic and
    // Hebrew are drawn to sit beside IBM Plex Sans at the same size.
    for ScriptFaces { script, faces } in SCRIPT_FACES {
        let list = faces.into_iter().flat_map(|index| families[index].clone());
        fonts.collection.set_fallbacks(FallbackKey::new(Script::from_bytes(script), None), list);
    }
    Ok(Arc::new(xgpui_parley::ParleyTextSystem::new(fonts, "IBM Plex Sans")?))
}

#[cfg(test)]
mod tests {
    use gpui::{FontRun, PlatformTextSystem, font, px};

    /// The SDK theme and the app ask for "System UI"; no installed font has that name, so without the alias
    /// GPUI falls back to whatever the platform has (Helvetica on macOS).
    #[test]
    fn system_ui_is_plex_sans() {
        let system = super::parley_text_system().unwrap();
        let text = "Sphinx of black quartz, judge my vow";
        let width = |family: &'static str| {
            let font_id = system.font_id(&font(family)).unwrap_or_else(|error| panic!("{family}: {error}"));
            system.layout_line(text, px(100.), &[FontRun { len: text.len(), font_id }]).width
        };
        assert_eq!(width("System UI"), width("IBM Plex Sans"));
    }
}
