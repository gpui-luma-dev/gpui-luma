//! Retained display text. Only the resolved strings cross into a template or presenter.
use std::rc::Rc;
use gpui::{App, Div, SharedString, div, prelude::*};
use super::popup_placement::{LayoutDirection, layout_direction};

/// Literal or localized display text, resolved against the app at render time.
#[derive(Clone)]
pub struct UiText(Source);

impl std::fmt::Debug for UiText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Source::Literal(text) => text.fmt(f),
            Source::Localized(_) => f.write_str("Localized"),
        }
    }
}

#[derive(Clone)]
enum Source {
    Literal(SharedString),
    // Cloned selector items share their UI-thread-only resolver. Only resolved text enters a presenter.
    Localized(Rc<dyn Fn(&App) -> SharedString>),
}

impl UiText {
    /// Adapter for localization providers. Keep the message and its arguments until render.
    pub fn localized(resolve: impl Fn(&App) -> SharedString + 'static) -> Self {
        Self(Source::Localized(Rc::new(resolve)))
    }

    /// Resolve once for both visible text and accessibility in this render.
    pub fn resolve(&self, cx: &App) -> SharedString {
        match &self.0 {
            Source::Literal(text) => text.clone(),
            Source::Localized(resolve) => resolve(cx),
        }
    }
}

impl<T: Into<SharedString>> From<T> for UiText {
    fn from(text: T) -> Self {
        Self(Source::Literal(text.into()))
    }
}

/// The application's natural reading direction, queried at render time.
/// Localization providers install this once so a change of locale needs no per-control update.
pub struct ReadingDirection(pub fn(&App) -> LayoutDirection);

impl gpui::Global for ReadingDirection {}

impl ReadingDirection {
    /// Use the localization provider when installed, otherwise use the SDK layout default.
    pub fn of(cx: &App) -> LayoutDirection {
        cx.try_global::<Self>().map_or_else(|| layout_direction(cx), |source| (source.0)(cx))
    }
}

/// Control label content. The template owns its placement and visual treatment.
#[derive(Clone, Debug)]
pub struct Label {
    title: UiText,
    description: Option<UiText>,
}

impl<T: Into<UiText>> From<T> for Label {
    fn from(title: T) -> Self {
        Self::new(title)
    }
}

impl Label {
    /// A literal or localized control title.
    pub fn new(title: impl Into<UiText>) -> Self {
        Self { title: title.into(), description: None }
    }

    /// Supporting text below the title, also used as the accessible description.
    pub fn description(mut self, text: impl Into<UiText>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub(crate) fn literal_title(&self) -> Option<&SharedString> {
        match &self.title.0 {
            Source::Literal(title) => Some(title),
            Source::Localized(_) => None,
        }
    }

    pub(crate) fn literal_description(&self) -> Option<&SharedString> {
        match &self.description.as_ref()?.0 {
            Source::Literal(text) => Some(text),
            Source::Localized(_) => None,
        }
    }

    /// Resolve the title and description for the current render.
    pub fn resolve(&self, cx: &App) -> ResolvedLabel {
        ResolvedLabel {
            title: self.title.resolve(cx),
            description: self.description.as_ref().map(|text| text.resolve(cx)),
            direction: ReadingDirection::of(cx),
        }
    }
}

/// A control label in the active locale, shared by the template and accessibility.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ResolvedLabel {
    pub title: SharedString,
    pub description: Option<SharedString>,
    pub direction: LayoutDirection,
}

impl ResolvedLabel {
    pub(crate) fn presenter<M>(&self) -> super::presenter::ControlPresenter<M> {
        let label = self.clone();
        std::sync::Arc::new(move |_, _| label.block(div(), 0.).into_any_element())
    }

    pub(crate) fn block(&self, description_style: Div, gap: f32) -> Div {
        let mut block = div().min_w(gpui::px(0.)).flex().flex_col().child(self.title.clone());
        if self.direction == LayoutDirection::RightToLeft {
            // Align the two lines as a block. Parley handles each paragraph's text direction.
            block = block.items_end();
        }
        if let Some(description) = &self.description {
            block = block.gap(gpui::px(gap)).child(description_style.child(description.clone()));
        }
        block
    }
}
