//! Shared language settings for the lab's retained examples.
use gpui::{App, Context};
use xgpui_luma_l10n::{self as l10n, L10nExt, Localizer};
use crate::lab_controls::{Choice, labels};
use crate::theme::Look;

pub(crate) mod messages {
    include!(concat!(env!("OUT_DIR"), "/messages.rs"));
}

const LANGUAGES: [(&str, &str); 2] =
    [("en", include_str!("../locales/en.ftl")), ("ar", include_str!("../locales/ar.ftl"))];
const LANGUAGE_NAMES: [&str; 2] = ["English", "العربية"];

fn language_index(cx: &App) -> usize {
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
        |_, index, cx| {
            l10n::set_locale(LANGUAGES[index].0.parse().expect("known locale"), cx);
        },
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
