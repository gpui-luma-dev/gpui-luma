//! Shared language settings for the lab's retained examples.
use std::{collections::HashMap, sync::LazyLock};
use gpui::{SharedString, ParentElement, App, Context, IntoElement, RenderOnce, Window};
use xgpui_luma::prelude::UiText;
use xgpui_luma_l10n::{self as l10n, FluentArgs, L10nExt, Localizer, Message};
use crate::lab_controls::{Choice, labels};
use crate::theme::Look;

pub(crate) mod messages {
    include!(concat!(env!("OUT_DIR"), "/messages.rs"));
}

const LANGUAGES: [(&str, &str); 2] = [
    ("en", concat!(include_str!("../locales/en.ftl"), "\n", include_str!("../locales/screens/en.ftl"))),
    ("ar", concat!(include_str!("../locales/ar.ftl"), "\n", include_str!("../locales/screens/ar.ftl"))),
];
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

/// Screen definitions use English captions alongside stable route and control IDs.
/// Index only the single-line screen catalog, never the general Fluent resources.
#[derive(Default)]
struct ScreenMessages {
    labels: HashMap<&'static str, &'static str>,
    captions: Vec<Caption>,
}

struct Caption {
    prefix: &'static str,
    separator: Option<&'static str>,
    suffix: &'static str,
    id: &'static str,
}

static SCREENS: LazyLock<ScreenMessages> = LazyLock::new(|| {
    let mut messages = ScreenMessages::default();
    for line in include_str!("../locales/screens/en.ftl").lines() {
        if let Some((id, source)) = line.split_once(" = ") {
            if let Some((prefix, suffix)) = source.split_once("{ $value }") {
                let (separator, suffix) =
                    suffix.split_once("{ $other }").map_or((None, suffix), |(s, end)| (Some(s), end));
                messages.captions.push(Caption { prefix, separator, suffix, id });
            } else {
                messages.labels.insert(source, id);
            }
        }
    }
    // Prefer a specific caption like "Requested: …" over "Requested …".
    messages
        .captions
        .sort_by_key(|c| std::cmp::Reverse(c.prefix.len() + c.suffix.len() + c.separator.unwrap_or_default().len()));
    messages
});

// The UI assembles status lines from independent metrics. Localize each metric
// and its nested labels, keeping the numeric formatting from the renderer.
fn translate(source: &str, cx: &App, depth: u8) -> SharedString {
    if depth == 0 || !source.bytes().any(|b| b.is_ascii_alphabetic()) {
        return source.to_owned().into();
    }
    let nested = |s: &str| translate(s, cx, depth - 1);
    if let Some(id) = SCREENS.labels.get(source) {
        return cx.tr(id);
    }
    for separator in ["  /  ", " · ", " | ", " / "] {
        if source.contains(separator) {
            return source.split(separator).map(nested).collect::<Vec<_>>().join(separator).into();
        }
    }
    for caption in &SCREENS.captions {
        let Some(value) = source.strip_prefix(caption.prefix).and_then(|s| s.strip_suffix(caption.suffix)) else {
            continue;
        };
        let mut args = FluentArgs::new();
        let value = if let Some(separator) = caption.separator {
            let Some((first, second)) = value.split_once(separator) else {
                continue;
            };
            args.set("other", nested(second).to_string());
            first
        } else {
            value
        };
        args.set("value", nested(value).to_string());
        return cx.tr_args(caption.id, &args);
    }
    source.to_owned().into()
}

/// Resolve at render time so retained controls follow changes in the title bar.
pub(crate) fn ui(source: impl Into<SharedString>) -> UiText {
    let source = source.into();
    UiText::localized(move |cx| {
        if language_index(cx) == 0 {
            source.clone()
        } else {
            translate(source.trim(), cx, 6)
        }
    })
}

pub(crate) fn display(source: impl Into<SharedString>) -> Text {
    Text(ui(source))
}

/// Radix presenters accept plain strings through label(), so use a live child.
pub(crate) trait LabLabel<M>: xgpui_luma::prelude::HasPresenter<M> + Sized {
    fn lab_label(self, source: impl Into<SharedString>) -> Self {
        let label = source.into();
        self.content(move |_, _| gpui::div().child(display(label.clone())))
    }
}
impl<M, T: xgpui_luma::prelude::HasPresenter<M>> LabLabel<M> for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_screen_labels_and_live_values_follow_the_title_bar() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            install_messages(cx).unwrap();
            let captions = [
                ("Introduction", "مقدمة"),
                ("XGPUI Lab Explorer", "مستكشف مختبر XGPUI"),
                ("XGPUI Demonstrations", "عروض XGPUI التوضيحية"),
                ("Compositions  /  Color Picker", "منتقي الألوان"),
                ("Opacity 0.65", "العتامة"),
                ("point row 7, column 3", "العمود"),
                ("Paused · opacity 82%", "متوقف مؤقتًا"),
                ("In", "داخل"),
            ]
            .map(|(source, arabic)| (source, arabic, ui(source)));
            toggle_language(cx);
            for (source, arabic, label) in &captions {
                let translated = label.resolve(cx);
                assert!(translated.contains(arabic), "{source} resolved to {translated}");
                for digit in source.chars().filter(char::is_ascii_digit) {
                    assert!(translated.contains(digit));
                }
            }
            assert_eq!(ui("Display P3").resolve(cx).as_str(), "Display P3");
            toggle_language(cx);
            for (source, _, label) in captions {
                assert_eq!(label.resolve(cx).as_str(), source);
            }
        });
    }
}
