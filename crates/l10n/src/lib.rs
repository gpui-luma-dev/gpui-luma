//! Fluent localization for Luma applications.
//!
//! The app supplies Fluent resources. Later resources override earlier messages
//! for the same locale. Disable the default `gpui` feature to use the engine headlessly.
//!
//! ```
//! use xgpui_luma_l10n::{FluentArgs, Locale, Localizer};
//!
//! # fn main() -> Result<(), xgpui_luma_l10n::Error> {
//! let english: Locale = "en".parse()?;
//! let mut localizer = Localizer::new("de-DE".parse()?);
//! localizer.add_resource(&english, "welcome = Welcome, { $name }!")?;
//! let mut args = FluentArgs::new();
//! args.set("name", "Ada");
//! assert_eq!(localizer.tr_args("welcome", &args), "Welcome, \u{2068}Ada\u{2069}!");
//! # Ok(())
//! # }
//! ```
//!
//! # Retained controls
//!
//! With `gpui`, call `install` once at startup. Use `set_locale` to switch
//! languages and refresh all windows. It returns `false` if no localizer is installed.
//!
//! Enable `sdk` to pass a [`Message`] directly to a builder that accepts `UiText`
//! or `Label`. The conversion owns the arguments and resolves the message when
//! the control renders. The call `cx.tr("save")` returns a string in the
//! current language. Use it when you need the translation immediately.
//!
//! The `build-support` feature checks catalogs and generates typed constructors
//! from English. For example, a message named `notifications` with a
//! `.description` attribute generates `msg_notifications()` and
//! `msg_notifications_description()`. Pass the pair to
//! `Label::new(msg_notifications()).description(msg_notifications_description())`.
//! A checkbox uses the title for its accessible name and the second line for
//! its description. For a compact checkbox, omit the visible label and supply
//! `.aria_label(msg_notifications())`.
//!
//! With `sdk`, installation also supplies the active locale's reading direction
//! to the style resolver. A checkbox can follow `{ ltr: right, rtl: left }` or
//! use a fixed side. Add `format-numbers` to localize integer displays such as
//! page numbers. Other formatting features add ICU helpers on [`Locale`].
//!
//! # Startup and fallback
//!
//! Resolve startup preferences with `LocaleRequest` before creating the localizer.
//! Explicit CLI and saved-setting values are validated strictly. Unusable OS
//! locale entries are skipped, with English as the final default. Resource
//! availability is independent. An untranslated locale retains its direction
//! and formatting identity while message lookup falls back to English.

mod locale;
mod localizer;
mod selection;
mod message;
#[cfg(any(
    feature = "format-numbers",
    feature = "format-duration",
    feature = "format-datetime",
    feature = "format-lists"
))]
pub mod formatting;
#[cfg(feature = "build-support")]
pub mod build_support;
#[cfg(feature = "gpui")]
mod integration;

pub use fluent_bundle::{FluentArgs, FluentValue};
pub use locale::{LayoutDirection, Locale};
pub use localizer::{Error, Localizer};
pub use selection::{LocaleRequest, LocaleSource, SelectedLocale};
pub use message::Message;
#[cfg(feature = "gpui")]
pub use integration::{L10nExt, install, set_locale};
