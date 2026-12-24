//! Fluent messages and the app-wide language. English is the reference catalog; `build.rs`
//! checks that the other catalogs match it and generates one constructor per message.
use gpui::{App, Entity, IntoElement, RenderOnce, Window};
use xgpui_luma::controls::button::Button;
use xgpui_luma::prelude::UiText;
use xgpui_luma_l10n::{self as l10n, L10nExt, Localizer, Message};

pub(crate) mod messages {
    include!(concat!(env!("OUT_DIR"), "/messages.rs"));
}

// Every catalog file, as `(tag, source)`; written by `build.rs`.
include!(concat!(env!("OUT_DIR"), "/resources.rs"));
const LANGUAGES: [&str; 6] = ["en", "ar", "he", "fr", "zh-Hans", "de"];

pub(crate) fn language_index(cx: &App) -> usize {
    LANGUAGES.iter().position(|tag| cx.locale().is_some_and(|l| l.language_tag() == *tag)).unwrap_or(0)
}

pub(crate) fn install_messages(cx: &mut App) -> Result<(), l10n::Error> {
    if cx.try_global::<Localizer>().is_none() {
        let mut localizer = Localizer::new("en".parse()?);
        for (tag, resource) in RESOURCES {
            localizer.add_resource(&tag.parse()?, resource)?;
        }
        l10n::install(localizer, cx)?;
    }
    Ok(())
}

/// Move to the next language; the title bar's toggle.
pub(crate) fn toggle_language(cx: &mut App) {
    let next = LANGUAGES[(language_index(cx) + 1) % LANGUAGES.len()];
    l10n::set_locale(next.parse().expect("known locale"), cx);
}

/// Switch to the language at `index` in the supported list (English, Arabic, Hebrew, French, Simplified Chinese, then German).
pub(crate) fn set_language_index(index: usize, cx: &mut App) {
    l10n::set_locale(LANGUAGES[index.min(LANGUAGES.len() - 1)].parse().expect("known locale"), cx);
}

#[cfg(all(test, feature = "test-support"))]
pub(crate) fn set_language(index: usize, cx: &mut App) {
    install_messages(cx).expect("validated messages");
    l10n::set_locale(LANGUAGES[index].parse().expect("known locale"), cx);
}

/// A generated, argument-free message constructor, as kept in static tables.
pub(crate) type MessageFn = fn() -> Message<'static>;

/// Control text that follows the current locale.
pub(crate) fn text(message: fn() -> Message<'static>) -> UiText {
    UiText::localized(move |cx| cx.tr_message(message()))
}

/// Element text that resolves when it renders, so it follows the locale.
#[derive(IntoElement)]
pub(crate) struct Text(UiText);

impl RenderOnce for Text {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0.resolve(cx)
    }
}

/// A child element showing `message`.
pub(crate) fn label(message: fn() -> Message<'static>) -> Text {
    Text(text(message))
}

/// Buttons whose content is an icon or a custom element need a spoken name.
pub(crate) trait Named {
    fn named(self, name: impl Into<UiText>, cx: &mut App) -> Self;
}

impl Named for Entity<Button> {
    fn named(self, name: impl Into<UiText>, cx: &mut App) -> Self {
        let name = name.into();
        self.update(cx, |button, cx| button.set_aria_label(Some(name), cx));
        self
    }
}
