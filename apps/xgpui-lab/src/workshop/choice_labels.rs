//! Localized label examples for the choice and selector design surfaces.

use std::cell::Cell;

use gpui::{AnyElement, App, Context, Entity, EventEmitter, Subscription, Window, div, prelude::*};
use xgpui_luma::controls::button::{ButtonRenderModel, ButtonTemplate};
use xgpui_luma::controls::button_family::ButtonFamilyRole;
use xgpui_luma::prelude::Label;
use xgpui_luma_l10n::{self as l10n, L10nExt, Localizer};

use super::surface_control::{OnSurfaceEvent, SurfaceEvent};
use super::surface_page::ControlSide;
use crate::lab_controls::{Choice, labels};
use crate::theme::Look;

pub(super) mod messages {
    include!(concat!(env!("OUT_DIR"), "/messages.rs"));
}

const LANGUAGES: [(&str, &str); 2] =
    [("en", include_str!("../../locales/en.ftl")), ("ar", include_str!("../../locales/ar.ftl"))];
pub(super) const POSITIONS: [&str; 4] = ["{ ltr: right, rtl: left }", "{ ltr: left, rtl: right }", "left", "right"];

const CONTENT: [&str; 3] = ["No label", "Label", "Label + description"];
const DEFAULT_CONTENT: usize = 2;

const LANGUAGE_NAMES: [&str; 2] = ["English", "العربية"];

fn language_index(cx: &App) -> usize {
    LANGUAGES
        .iter()
        .position(|(tag, _)| cx.locale().is_some_and(|l| l.language_tag() == *tag))
        .unwrap_or(0)
}

pub(super) fn install_messages(cx: &mut App) -> Result<(), l10n::Error> {
    if cx.try_global::<Localizer>().is_none() {
        let mut localizer = Localizer::new("en".parse()?);
        for (tag, resource) in LANGUAGES {
            localizer.add_resource(&tag.parse()?, resource)?;
        }
        l10n::install(localizer, cx)?;
    }
    Ok(())
}

pub(super) fn language_picker(id: &str, look: &Look, cx: &mut Context<ControlSide>) -> Choice {
    install_messages(cx).expect("validated workshop messages");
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
    // The Workshop retains every opened page. A language change on any page updates the other pickers.
    let picker = language.clone();
    cx.observe_global::<Localizer>(move |side, cx| {
        picker.sync(labels(&LANGUAGE_NAMES), language_index(cx), cx);
        side.refresh_inspector_key(cx);
        cx.notify();
    })
    .detach();
    language
}

pub(super) fn position_picker(
    id: impl Into<gpui::SharedString>,
    label: &str,
    look: &Look,
    cx: &mut Context<ControlSide>,
    apply: impl Fn(&mut ControlSide, &str, &mut Context<ControlSide>) + 'static,
) -> Choice {
    Choice::new(id, label, look, labels(&POSITIONS), 0, cx, move |side, index, cx| {
        apply(side, POSITIONS[index], cx);
    })
}

pub(super) struct LabelText {
    pub title: fn() -> l10n::Message<'static>,
    pub description: fn() -> l10n::Message<'static>,
}

impl LabelText {
    fn label(&self, index: usize) -> Option<Label> {
        match index {
            0 => None,
            1 => Some(Label::new((self.title)())),
            _ => Some(Label::new((self.title)()).description((self.description)())),
        }
    }
}

/// Each content option exercises its actual builder configuration. Only the selected entity is mounted.
pub(super) struct ChoiceExamples<C: 'static> {
    controls: [Entity<C>; CONTENT.len()],
    active: Cell<usize>,
    text: LabelText,
    pub language: Choice,
    pub position: Choice,
    pub content: Choice,
}

impl<C: 'static> ChoiceExamples<C> {
    pub fn new(
        id: &str,
        look: &Look,
        text: LabelText,
        cx: &mut Context<ControlSide>,
        build: impl Fn(Option<Label>, &mut Context<ControlSide>) -> Entity<C>,
    ) -> Self {
        let controls = std::array::from_fn(|index| build(text.label(index), cx));
        let language = language_picker(id, look, cx);
        let position = position_picker(format!("{id}-position"), "Label position", look, cx, |side, value, cx| {
            side.set_root_property("label_position", value, cx);
        });
        let position_selector = position.selector.clone();
        let content = Choice::new(
            format!("{id}-content"),
            "Content",
            look,
            labels(&CONTENT),
            DEFAULT_CONTENT,
            cx,
            move |side, index, cx| {
                position_selector.update(cx, |selector, cx| selector.set_enabled(index != 0, cx));
                side.bind_control(cx);
                cx.notify();
            },
        );
        Self { controls, active: Cell::new(DEFAULT_CONTENT), text, language, position, content }
    }

    pub fn current(&self) -> &Entity<C> {
        &self.controls[self.active.get()]
    }

    /// Carry the live value across a content change, independently of Design's pinned state.
    pub fn select(&self, cx: &App) -> Option<&Entity<C>> {
        let index = match self.content.selector.read(cx).selected_id().map(|id| id.as_ref()) {
            Some("0") => 0,
            Some("1") => 1,
            _ => DEFAULT_CONTENT,
        };
        let previous = self.active.replace(index);
        (previous != index).then(|| &self.controls[previous])
    }

    pub fn design_options(&self) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(self.content.clone())
            .child(self.position.clone())
            .into_any_element()
    }

    pub fn subscribe<E: std::fmt::Debug + 'static>(
        &self,
        cx: &mut Context<ControlSide>,
        on_event: OnSurfaceEvent,
        state: fn(&E) -> Option<(&'static str, bool)>,
    ) -> Subscription
    where
        C: EventEmitter<E>,
    {
        let subscriptions = self.controls.each_ref().map(|control| {
            cx.subscribe(control, move |side, _, event: &E, cx| {
                on_event(side, SurfaceEvent { line: format!("{event:?}"), state: state(event) }, cx);
            })
        });
        subscriptions.into_iter().reduce(Subscription::join).expect("choice examples")
    }

    pub fn cell<D>(
        &self,
        template: impl ButtonTemplate<D>,
        mut model: ButtonRenderModel<D>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match self.text.label(self.active.get()) {
            Some(label) => template.render_labeled(&mut model, &label.resolve(cx), window, cx),
            None => {
                model.role = ButtonFamilyRole::Icon;
                template.render(&model, window, cx)
            }
        }
        .into_any_element()
    }
}
