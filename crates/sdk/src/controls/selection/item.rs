use gpui::{App, SharedString};
use super::selector::{SelectorItem, SelectorItemLike};
use lucide_svg_static::Icon as LucideIcon;

/// An option shared by ComboBox, SearchSelector and Autocomplete.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectionItem {
    /// Stable application identity, independent of the label and filter order.
    pub id: SharedString,
    /// Display and search text. Multiple options may share a label.
    pub label: SharedString,
    /// Optional supporting text in SearchSelector and ComboBox rows. Never part of filtering or completion.
    pub description: Option<SharedString>,
    pub enabled: bool,
    pub trailing_icon: Option<LucideIcon>,
}

impl SelectionItem {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), description: None, enabled: true, trailing_icon: None }
    }

    /// Plain text used for display, matching and selection event snapshots.
    pub fn label_text(&self) -> &SharedString {
        &self.label
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn trailing_icon(mut self, icon: LucideIcon) -> Self {
        self.trailing_icon = Some(icon);
        self
    }
}

/// SearchSelector and ComboBox filter the same plain rows that templates and events receive.
/// Localized choices retain their source messages in the same order as those rows.
#[derive(Clone)]
pub(crate) struct SelectionItems {
    rows: Vec<SelectionItem>,
    sources: Vec<SelectorItem>,
}

impl std::ops::Deref for SelectionItems {
    type Target = [SelectionItem];

    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

impl SelectionItems {
    pub fn plain(items: impl IntoIterator<Item = SelectionItem>) -> Self {
        Self { rows: items.into_iter().collect(), sources: Vec::new() }
    }

    pub fn from_selector_items(items: impl IntoIterator<Item = SelectorItem>) -> Self {
        let sources: Vec<_> = items.into_iter().collect();
        let rows = sources
            .iter()
            .map(|source| {
                let mut item = SelectionItem::new(source.id().clone(), "").enabled(source.is_enabled());
                item.trailing_icon = source.icon_ref().and_then(|icon| icon.lucide());
                item
            })
            .collect();
        Self { rows, sources }
    }

    pub fn initial_selection(&self) -> Option<usize> {
        self.sources.iter().position(|source| source.is_selected() && source.is_enabled())
    }

    pub fn index_by_id(&self, id: &SharedString) -> Option<usize> {
        self.rows.iter().position(|item| item.id == *id && item.enabled)
    }

    /// Resolve just the selected title when the rest of the list is off screen.
    pub fn title(&self, index: usize, cx: &App) -> SharedString {
        match self.sources.get(index) {
            Some(source) => source.resolve_label(cx).title,
            None => self.rows[index].label.clone(),
        }
    }

    /// Keep the filter's plain text in sync with the displayed rows. Only titles affect matching.
    pub fn resolve_labels(&mut self, cx: &App) -> bool {
        let mut changed = false;
        for (source, item) in self.sources.iter().zip(&mut self.rows) {
            let label = source.resolve_label(cx);
            changed |= item.label != label.title;
            item.label = label.title;
            item.description = label.description;
        }
        changed
    }
}
