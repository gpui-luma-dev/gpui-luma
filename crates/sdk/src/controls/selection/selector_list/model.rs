use gpui::{App, SharedString};
use crate::infra::label::{Label, ResolvedLabel};

use crate::infra::icon::IconSource;

pub trait SelectorItemLike {
    fn id(&self) -> &SharedString;

    /// Plain display text. Custom items without a label default to empty text.
    fn label(&self) -> &SharedString {
        &super::super::EMPTY_LABEL
    }

    /// Resolve display content for the current locale. Plain custom items use their existing label.
    fn resolve_label(&self, cx: &App) -> ResolvedLabel {
        Label::new(self.label().clone()).resolve(cx)
    }

    fn is_enabled(&self) -> bool {
        true
    }

    fn is_selected(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
pub struct SelectorItem {
    id: SharedString,
    label: Label,
    pub(crate) icon: Option<IconSource>,
    pub(crate) enabled: bool,
    pub(crate) selected: bool,
}

impl SelectorItem {
    /// Create an unlabeled item. Use `label` to supply display text independently of its stable ID.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: Label::new(""), icon: None, enabled: true, selected: false }
    }

    /// The selected value shows the title. Default popup rows also show the optional description.
    pub fn label(mut self, label: impl Into<Label>) -> Self {
        self.label = label.into();
        self
    }

    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// Literal title, or empty for localized messages. Use [`SelectorItemLike::resolve_label`] for display.
    pub fn label_text(&self) -> &SharedString {
        self.label.literal_title().unwrap_or(&super::super::EMPTY_LABEL)
    }

    /// Literal supporting text, including resolved Autocomplete suggestions.
    /// Use `SelectorItemLike::resolve_label` for localized source items.
    pub fn description_text(&self) -> Option<&SharedString> {
        self.label.literal_description()
    }

    pub fn icon_ref(&self) -> Option<&IconSource> {
        self.icon.as_ref()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_selected(&self) -> bool {
        self.selected
    }
}

impl SelectorItemLike for SelectorItem {
    fn id(&self) -> &SharedString {
        &self.id
    }

    fn label(&self) -> &SharedString {
        self.label_text()
    }

    fn resolve_label(&self, cx: &App) -> ResolvedLabel {
        self.label.resolve(cx)
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

pub fn normalize_selector_items<T: SelectorItemLike>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    items.into_iter().collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectorPath {
    Item(usize),
}

impl SelectorPath {
    pub fn is_item(self, index: usize) -> bool {
        matches!(self, Self::Item(active) if active == index)
    }
}
