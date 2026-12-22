//! Fonts for the Parley text system, which the app uses for all text.
use std::sync::Arc;

use xgpui_parley::parley::{
    FontContext,
    fontique::{Blob, FallbackKey, Script},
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
    // The system's own face for these scripts would otherwise win the script fallback. IBM Plex Sans Arabic and
    // Hebrew are drawn to sit beside IBM Plex Sans at the same size.
    for ScriptFaces { script, faces } in SCRIPT_FACES {
        let list = faces.into_iter().flat_map(|index| families[index].clone());
        fonts.collection.set_fallbacks(FallbackKey::new(Script::from_bytes(script), None), list);
    }
    Ok(Arc::new(xgpui_parley::ParleyTextSystem::new(fonts, "IBM Plex Sans")?))
}
