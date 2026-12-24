//! Starts an app on the Parley text system, with plain text laid out as Parley paragraphs (#220).
//!
//! Set `LUMA_TEXT_SYSTEM=native` to run on the platform's text system instead, to compare.
//!
//! ```ignore
//! luma_app_parley::application().with_assets(Assets).run(|cx| {
//!     luma_app_parley::install(cx);
//!     // ...
//! });
//! ```

use std::sync::{Arc, OnceLock};

use anyhow::{Result, anyhow};
use gpui::{App, Application};
use xgpui_parley::{ParleyTextSystem, parley::FontContext};

/// The backend `application()` started on, for `install` to lay plain text out with.
static BACKEND: OnceLock<Arc<ParleyTextSystem>> = OnceLock::new();

/// Families to use for `.SystemUIFont`, in order: the platform's interface font, then stand-ins.
const DEFAULT_FAMILIES: &[&str] = if cfg!(target_os = "macos") {
    &["System Font", ".AppleSystemUIFont", "Helvetica Neue", "Helvetica"]
} else if cfg!(target_os = "windows") {
    &["Segoe UI", "Arial"]
} else {
    &["Noto Sans", "DejaVu Sans", "Liberation Sans"]
};

/// An application on Parley, or on the platform's text system when `LUMA_TEXT_SYSTEM=native` or no
/// Parley backend can be made.
pub fn application() -> Application {
    if std::env::var("LUMA_TEXT_SYSTEM").is_ok_and(|value| value == "native") {
        return gpui_platform::application();
    }
    match backend() {
        Ok((backend, _)) => {
            let backend = BACKEND.get_or_init(|| backend).clone();
            Application::with_platform_and_text_system(gpui_platform::current_platform(false), backend)
        }
        Err(error) => {
            eprintln!("Parley text system unavailable, using the native one: {error:#}");
            gpui_platform::application()
        }
    }
}

/// Lays plain text out as Parley paragraphs. Does nothing on the platform's text system.
pub fn install(cx: &mut App) {
    if let Some(backend) = BACKEND.get() {
        xgpui_parley::install_text_layout(backend.clone(), cx);
    }
}

/// A backend over the system's fonts, and the default family it took.
fn backend() -> Result<(Arc<ParleyTextSystem>, &'static str)> {
    let mut failure = anyhow!("no default font family to try");
    for &family in DEFAULT_FAMILIES {
        match ParleyTextSystem::new(FontContext::new(), family) {
            Ok(backend) => return Ok((Arc::new(backend), family)),
            Err(error) => failure = error.context(family),
        }
    }
    Err(failure)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_fonts_provide_a_default_family() {
        let (_, family) = super::backend().expect("a Parley backend");
        println!("default family: {family}");
    }
}
