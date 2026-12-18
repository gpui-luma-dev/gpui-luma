//! Page navigation with app-supplied messages. Page indices and events are zero-based.
//! [`PagerBuilder::page_indicator`] receives one-based display numbers. Without it,
//! compact styles omit the page message and numeric buttons use their target number.
//! Supply navigation labels even for icons, then use [`PagerBuilder::show_navigation_labels`]
//! to control their visibility independently of their accessible names.
//!
//! The pager has one tab stop. Left and Right follow the reading direction. Home and
//! End go to the first and last pages. Page Up and Page Down go back and forward.
//! With a page-size label and options, Up, Down, Enter or Space opens the size picker.
//! Browse with Up, Down, Home or End. Enter or Space accepts and Escape cancels.
//! Setters stay silent. User interaction emits [`PagerEvent`] only for changes.

fn is_rtl(cx: &gpui::App) -> bool {
    crate::infra::label::ReadingDirection::of(cx) == crate::infra::popup_placement::LayoutDirection::RightToLeft
}

mod styled;

pub use styled::{PagerButtonSource, StyledPagerTheme, resolve_pager};
mod control;
mod model;
mod template;
pub(crate) mod theme;

pub use control::{PagerControl, PagerEvent};
pub use model::{
    PagerBuilder, PagerIcons, PagerInfoSlot, PagerModel, PagerPageIndicatorFormatter, PagerPageItem, PagerRenderModel,
    PagerStyle, PagerTemplateParameters, new,
};
pub use template::{PagerTemplate, PagerTemplateHandlers, ThemedPagerTemplate, default_pager_template, numeric_page_items};
pub(crate) use template::{render_info_slot, render_nav_group, render_page_indicator, render_page_size_select};

pub use theme::{PagerTheme, default_pager_theme};

use gpui::Entity;

pub type Pager = Entity<PagerControl>;

mod callback;
pub use callback::PagerEventExt;
