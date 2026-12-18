use gpui::SharedString;
use lucide_svg_static::Icon as LucideIcon;

/// An option shared by ComboBox, SearchSelector and Autocomplete.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectionItem {
    /// Stable application identity, independent of the label and filter order.
    pub id: SharedString,
    /// Display and search text. Multiple options may share a label.
    pub label: SharedString,
    /// Optional supporting text in SearchSelector rows. Never part of filtering or completion.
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
