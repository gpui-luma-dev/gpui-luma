//! The SDK's own look: the SDK stylesheet, an optional app `.lss` layer and a light or dark mode, with
//! templates and themes that follow all three (#641).
//!
//! It is deliberately basic: usable as it is, and the skeleton an app or a look crate builds on. Add `.lss`
//! rules and tokens through [`SdkLookSource`], and wrap [`SdkLook`] in a type of your own to name choices.
//!
//! ```
//! use xgpui_luma::look::SdkLook;
//! use xgpui_luma::theme::ThemeMode;
//!
//! let look = SdkLook::new(ThemeMode::Dark);
//! look.install(); // controls built without a template follow it
//! let tabs = look.tabs_template();
//! # let _ = tabs;
//! // later, with a `cx`: look.switch_mode(ThemeMode::Light, cx);
//! ```
//!
//! Without [`SdkLook::install`], controls built without a template keep the SDK's fixed light theme.

mod controls;
#[cfg(test)]
mod tests;

use std::sync::{Arc, RwLock};

use gpui::App;

use crate::style::lss::{Diagnostics, NoNativeTokens, Source, Theme, TokenSource};
use crate::style::{StyleBinding, ThemeSource, dark_theme, default_theme, scheme_name, stylesheet};
use crate::theme::ThemeMode;

/// What an app adds to the SDK stylesheet. Both methods have empty defaults.
///
/// They are read again after [`SdkLook::refresh`], so they may return different values over time.
pub trait SdkLookSource: Send + Sync {
    /// The app's `.lss` files for `mode`, compiled into the `app` layer over the SDK's.
    fn layer(&self, mode: ThemeMode) -> Vec<Source> {
        let _ = mode;
        Vec::new()
    }

    /// Values for token roots the app's `.lss` reads, such as its own color scales.
    fn tokens(&self) -> Arc<dyn TokenSource> {
        Arc::new(NoNativeTokens)
    }
}

/// The SDK's look. Clones share the mode and the themes.
#[derive(Clone)]
pub struct SdkLook {
    mode: Arc<RwLock<ThemeMode>>,
    themes: Arc<Themes>,
}

struct Themes {
    source: Option<Arc<dyn SdkLookSource>>,
    /// Light and dark, built on first use.
    slots: RwLock<[Slot; 2]>,
}

#[derive(Clone, Default)]
struct Slot {
    theme: Option<Theme>,
    /// Set by a refresh: rebuild on the next read, keeping `theme` if that fails.
    stale: bool,
}

const fn index(mode: ThemeMode) -> usize {
    match mode {
        ThemeMode::Light => 0,
        ThemeMode::Dark => 1,
    }
}

fn build(source: &dyn SdkLookSource, mode: ThemeMode) -> Result<Theme, Diagnostics> {
    let mut sheet = stylesheet();
    for file in source.layer(mode) {
        sheet = sheet.with_source("app", file)?;
    }
    Theme::bind(&sheet, source.tokens(), scheme_name(mode))
}

fn sdk_theme(mode: ThemeMode) -> Theme {
    match mode {
        ThemeMode::Light => default_theme(),
        ThemeMode::Dark => dark_theme(),
    }
}

impl SdkLook {
    /// The SDK alone, in `mode`.
    pub fn new(mode: ThemeMode) -> Self {
        Self {
            mode: Arc::new(RwLock::new(mode)),
            themes: Arc::new(Themes { source: None, slots: Default::default() }),
        }
    }

    /// The SDK with an app's additions. Fails if the app's `.lss` does not compile or bind in either mode.
    pub fn with_source(mode: ThemeMode, source: Arc<dyn SdkLookSource>) -> Result<Self, Diagnostics> {
        Self::sharing(Arc::new(RwLock::new(mode)), source)
    }

    /// Another look with its own additions that shares this one's mode, for example a denser profile.
    pub fn variant(&self, source: Arc<dyn SdkLookSource>) -> Result<Self, Diagnostics> {
        Self::sharing(self.mode.clone(), source)
    }

    fn sharing(mode: Arc<RwLock<ThemeMode>>, source: Arc<dyn SdkLookSource>) -> Result<Self, Diagnostics> {
        let slot = |mode| Ok::<_, Diagnostics>(Slot { theme: Some(build(source.as_ref(), mode)?), stale: false });
        let slots = RwLock::new([slot(ThemeMode::Light)?, slot(ThemeMode::Dark)?]);
        Ok(Self { mode, themes: Arc::new(Themes { source: Some(source), slots }) })
    }

    pub fn mode(&self) -> ThemeMode {
        *self.mode.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the mode of this look, its clones and its variants. The caller refreshes the app.
    pub fn set_mode(&self, mode: ThemeMode) {
        *self.mode.write().unwrap_or_else(|e| e.into_inner()) = mode;
    }

    /// Make this the look of every control built without a template or theme, in place of the SDK's fixed
    /// light theme. It applies to the whole process and follows this look's mode; installing another
    /// replaces it. Call it at startup, before building controls.
    pub fn install(&self) {
        crate::style::install_theme(self.theme_provider());
    }

    /// [`Self::set_mode`], then redraw every window.
    pub fn switch_mode(&self, mode: ThemeMode, cx: &mut App) {
        self.set_mode(mode);
        cx.refresh_windows();
    }

    /// [`Self::refresh`], then redraw every window.
    pub fn reload(&self, cx: &mut App) -> Result<(), Diagnostics> {
        self.refresh()?;
        cx.refresh_windows();
        Ok(())
    }

    /// Call after the values an [`SdkLookSource`] returns have changed. The current mode is rebuilt now and
    /// the other on its next use. On error every theme stays as it was. The caller refreshes the app.
    pub fn refresh(&self) -> Result<(), Diagnostics> {
        let Some(source) = &self.themes.source else {
            return Ok(());
        };
        let mode = self.mode();
        let theme = build(source.as_ref(), mode)?;
        let mut slots = self.themes.slots.write().unwrap_or_else(|e| e.into_inner());
        for slot in slots.iter_mut() {
            slot.stale = true;
        }
        slots[index(mode)] = Slot { theme: Some(theme), stale: false };
        Ok(())
    }

    /// The theme for the current mode.
    pub fn style_theme(&self) -> Theme {
        let mode = self.mode();
        let slot = self.themes.slots.read().unwrap_or_else(|e| e.into_inner())[index(mode)].clone();
        if let (Some(theme), false) = (&slot.theme, slot.stale) {
            return theme.clone();
        }
        // Built outside the lock: the source may read app state of its own.
        let built = self.themes.source.as_ref().map(|source| build(source.as_ref(), mode));
        let theme = match built {
            Some(Ok(theme)) => theme,
            // A rebuild that fails keeps what was on screen.
            Some(Err(_)) => slot.theme.unwrap_or_else(|| sdk_theme(mode)),
            None => sdk_theme(mode),
        };
        self.themes.slots.write().unwrap_or_else(|e| e.into_inner())[index(mode)] =
            Slot { theme: Some(theme.clone()), stale: false };
        theme
    }

    /// A provider of the current theme, for the SDK's `live` templates.
    pub fn theme_provider(&self) -> Arc<dyn Fn() -> Theme + Send + Sync> {
        let look = self.clone();
        Arc::new(move || look.style_theme())
    }

    pub fn style_source(&self) -> ThemeSource {
        ThemeSource::Live(self.theme_provider())
    }

    /// `control`'s styles from this look, following its mode. Use it for anything without a method here.
    pub fn binding(&self, control: &'static str) -> StyleBinding {
        StyleBinding::new(control, self.style_source())
    }
}
