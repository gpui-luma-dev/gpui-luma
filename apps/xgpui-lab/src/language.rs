//! Shared language settings for the lab's retained examples.
use gpui::{App, Context, IntoElement, RenderOnce, Window};
use xgpui_luma::prelude::UiText;
use xgpui_luma_l10n::{self as l10n, L10nExt, Localizer, Message};
use crate::lab_controls::{Choice, labels};
use crate::theme::Look;

pub(crate) mod messages {
    include!(concat!(env!("OUT_DIR"), "/messages.rs"));
}

const LANGUAGES: [(&str, &str); 2] =
    [("en", include_str!("../locales/en.ftl")), ("ar", include_str!("../locales/ar.ftl"))];
const LANGUAGE_NAMES: [&str; 2] = ["English", "العربية"];

pub(crate) fn language_index(cx: &App) -> usize {
    LANGUAGES
        .iter()
        .position(|(tag, _)| cx.locale().is_some_and(|l| l.language_tag() == *tag))
        .unwrap_or(0)
}

pub(crate) fn install_messages(cx: &mut App) -> Result<(), l10n::Error> {
    if cx.try_global::<Localizer>().is_none() {
        let mut localizer = Localizer::new("en".parse()?);
        for (tag, resource) in LANGUAGES {
            localizer.add_resource(&tag.parse()?, resource)?;
        }
        l10n::install(localizer, cx)?;
    }
    Ok(())
}

pub(crate) fn language_picker<M: 'static>(id: &str, look: &Look, cx: &mut Context<M>) -> Choice {
    install_messages(cx).expect("validated lab messages");
    let language = Choice::new(
        format!("{id}-language"),
        "Language",
        look,
        labels(&LANGUAGE_NAMES),
        language_index(cx),
        cx,
        |_, index, cx| set_language_index(index, cx),
    );
    // Retained pages share one locale.
    let picker = language.clone();
    cx.observe_global::<Localizer>(move |_, cx| {
        picker.sync(labels(&LANGUAGE_NAMES), language_index(cx), cx);
        cx.notify();
    })
    .detach();
    language
}

pub(crate) fn set_language_index(index: usize, cx: &mut App) {
    if let Some((tag, _)) = LANGUAGES.get(index) {
        l10n::set_locale(tag.parse().expect("known locale"), cx);
    }
}

pub(crate) fn toggle_language(cx: &mut App) {
    set_language_index((language_index(cx) + 1) % LANGUAGES.len(), cx);
}

/// A generated, argument-free message constructor, as kept in static tables.
pub(crate) type MessageFn = fn() -> Message<'static>;

/// Control text that follows the current locale.
pub(crate) fn text(message: MessageFn) -> UiText {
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
pub(crate) fn label(message: MessageFn) -> Text {
    Text(text(message))
}
