//! Fonts for the Parley text system, which the app uses for all text.
use std::sync::Arc;

use xgpui_parley::parley::{FontContext, fontique::Blob};

const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/InterVariable.ttf"),
    include_bytes!("../assets/fonts/NotoSansArabic.ttf"),
    include_bytes!("../assets/fonts/NotoSansHebrew.ttf"),
];

pub(crate) fn parley_text_system() -> anyhow::Result<Arc<xgpui_parley::ParleyTextSystem>> {
    let mut fonts = FontContext::new();
    for data in FONTS {
        fonts.collection.register_fonts(Blob::new(Arc::new(data.to_vec())), None);
    }
    Ok(Arc::new(xgpui_parley::ParleyTextSystem::new(fonts, "IBM Plex Sans")?))
}
