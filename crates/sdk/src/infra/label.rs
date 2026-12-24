//! Retained display text. Only the resolved strings cross into a template or presenter.
use std::rc::Rc;
use gpui::{App, Div, IntoElement, RenderOnce, SharedString, TextAlign, div, prelude::*, px};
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

    pub(crate) fn literal(&self) -> Option<&SharedString> {
        match &self.0 {
            Source::Literal(text) => Some(text),
            Source::Localized(_) => None,
        }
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

/// Optional locale provider for whole numbers displayed by SDK controls.
/// Return `None` to use plain decimal digits. Reading direction is independent.
pub struct IntegerFormatter(pub fn(usize, &App) -> Option<SharedString>);

impl gpui::Global for IntegerFormatter {}

impl IntegerFormatter {
    /// Format a count or one-based display number in the current locale.
    pub fn format(value: usize, cx: &App) -> SharedString {
        cx.try_global::<Self>()
            .and_then(|formatter| (formatter.0)(value, cx))
            .unwrap_or_else(|| value.to_string().into())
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
        self.title.literal()
    }

    pub(crate) fn literal_description(&self) -> Option<&SharedString> {
        self.description.as_ref()?.literal()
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

    /// Title and description can have different paragraph directions.
    pub(crate) fn aligned_block(&self, mut detail: Div, gap: f32, right: bool, cx: &App) -> Div {
        if let Some(description) = &self.description {
            detail = detail.text_align(edge_alignment(description, right, cx));
        }
        self.block(detail, gap).text_align(edge_alignment(&self.title, right, cx))
    }

    pub(crate) fn block(&self, description_style: Div, gap: f32) -> Div {
        let mut block = div().min_w(gpui::px(0.)).flex().flex_col().child(self.title.clone());
        if self.direction == LayoutDirection::RightToLeft {
            // Align the two lines as a block. The text system handles each paragraph's text direction.
            block = block.items_end();
        }
        if let Some(description) = &self.description {
            block = block.gap(gpui::px(gap)).child(description_style.child(description.clone()));
        }
        block
    }
}

/// GPUI aligns flat lines to physical edges. Paragraph layout maps left/right to paragraph start/end.
pub(crate) fn edge_alignment(text: &str, right: bool, cx: &App) -> TextAlign {
    let rtl_paragraph = cx.text_system().paragraph_support().supports_bidi()
        && unicode_bidi::get_base_direction_full(text) == unicode_bidi::Direction::Rtl;
    if right != rtl_paragraph {
        TextAlign::Right
    } else {
        TextAlign::Left
    }
}

/// Resolve and align each wrapping message independently, including mixed-script headers.
#[derive(IntoElement)]
pub(crate) struct Message(pub(crate) UiText);

impl RenderOnce for Message {
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let text = self.0.resolve(cx);
        message_block(&text, cx).child(text)
    }
}

pub(crate) fn message_block(text: &str, cx: &App) -> Div {
    let right = ReadingDirection::of(cx) == LayoutDirection::RightToLeft;
    div().min_w(px(0.)).whitespace_normal().text_align(edge_alignment(text, right, cx))
}
