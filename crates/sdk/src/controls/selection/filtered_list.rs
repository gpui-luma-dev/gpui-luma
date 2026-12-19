//! Shared popup layout and empty rows for filtered selection controls.
use gpui::{AnyElement, App, Div, Hsla, SharedString, Stateful, div, prelude::*, px};
use crate::controls::floating_menu::MenuStyle;
use crate::controls::selector_list::{SelectorPanelClickHandler, SelectorPanelHoverHandler};
use crate::infra::label::{ReadingDirection, ResolvedLabel};
use crate::infra::popup_placement::LayoutDirection;
use crate::style::{PartRead, StyleBinding};
use crate::style::lss::{InlinePosition, Prop};
use super::item::SelectionItem;
use super::accessibility;

pub(super) fn render_empty_row(
    id: &'static str,
    text: &SharedString,
    panel: &crate::controls::selector_list::PanelGeometry,
    muted_text_color: Hsla,
    direction: LayoutDirection,
) -> AnyElement {
    div()
        .debug_selector(|| id.into())
        .flex()
        .when(direction == LayoutDirection::RightToLeft, |row| row.justify_end())
        .items_center()
        .min_h(px(panel.item_height))
        .px(px(panel.item_padding_x))
        .text_size(px(panel.item_typography.size))
        .line_height(px(panel.item_typography.line_height))
        .font_weight(panel.item_typography.weight)
        .text_color(muted_text_color)
        .child(text.clone())
        .into_any_element()
}

pub(super) fn render_empty_status(
    id: &'static str,
    text: SharedString,
    panel: &crate::controls::selector_list::PanelGeometry,
    muted_text_color: Hsla,
    direction: LayoutDirection,
    open: bool,
) -> AnyElement {
    let empty = render_empty_row(id, &text, panel, muted_text_color, direction);
    if open && !text.is_empty() {
        accessibility::status(div().id(id), text).child(empty).into_any_element()
    } else {
        empty
    }
}

/// Scrolling, placement and row layout all need the same stride, including in mixed lists.
pub(super) fn row_height(style: &MenuStyle, items: &[SelectionItem], visible: &[usize]) -> f32 {
    if visible.iter().any(|&index| items.get(index).is_some_and(|item| item.description.is_some())) {
        style.described_row_height()
    } else {
        style.item().number("height")
    }
}

pub(super) struct FilteredList<'a> {
    pub id: &'a SharedString,
    pub menu_id: &'a SharedString,
    pub menu: &'a StyleBinding,
    pub items: &'a [SelectionItem],
    pub visible_indices: &'a [usize],
    pub selected_source_index: Option<usize>,
    pub active_visible_index: Option<usize>,
    pub enabled: bool,
    pub trailing_icon_size: Option<f32>,
    pub open: bool,
}

pub(super) struct FilteredRow<'a> {
    pub item: &'a SelectionItem,
    pub source_index: usize,
    pub visible_index: usize,
    pub selected: bool,
    pub active: bool,
    pub enabled: bool,
}

pub(super) fn render(
    model: FilteredList<'_>,
    item_hovers: Vec<SelectorPanelHoverHandler>,
    item_clicks: Vec<SelectorPanelClickHandler>,
    cx: &mut App,
    custom: impl Fn(FilteredRow<'_>, &mut App) -> Option<AnyElement>,
) -> Stateful<Div> {
    let style = crate::controls::floating_menu::MenuStyle::resolve(model.menu);
    let colors = style.row_colors();
    let direction = ReadingDirection::of(cx);
    let check_left = style.panel().get(Prop::new("checkmark_position")) == Some(InlinePosition::Left);
    let mark = crate::infra::icon::SelectionStatusIcons::default().selected;
    let height = row_height(&style, model.items, model.visible_indices);

    let root = div()
        .id((model.menu_id.clone(), 0usize))
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .p(px(style.panel().number("padding")));
    let mut root = accessibility::listbox(root, model.visible_indices.len(), model.open, model.active_visible_index);
    let mut clicks = item_clicks.into_iter();

    for (visible_index, (source_index, hover)) in model.visible_indices.iter().copied().zip(item_hovers).enumerate() {
        let click = clicks.next();
        let Some(item) = model.items.get(source_index) else {
            continue;
        };

        let enabled_item = model.enabled && item.enabled;
        let color = if enabled_item {
            colors.foreground
        } else {
            colors.disabled_foreground
        };
        let selected = model.selected_source_index == Some(source_index);
        let active = enabled_item && model.active_visible_index == Some(visible_index);
        let row = FilteredRow { item, source_index, visible_index, selected, active, enabled: enabled_item };
        let label = ResolvedLabel { title: item.label.clone(), description: item.description.clone(), direction };
        let content = custom(row, cx).unwrap_or_else(|| {
            let mut content = div()
                .flex()
                .items_center()
                // The scroll surface advances by one fixed row per item.
                .child(
                    style.selector_label(&label, model.id, source_index).flex_1().whitespace_nowrap().overflow_hidden(),
                );
            if let Some(icon) = item.trailing_icon {
                content = content.child(crate::infra::icon::lucide_icon(
                    icon,
                    style.panel().color("positive"),
                    model.trailing_icon_size.unwrap_or_else(|| style.icon_size()),
                ));
            }
            content.into_any_element()
        });

        let mut row = style
            .row(div().id(item.id.clone()), color)
            .flex_shrink_0()
            .min_h(px(height))
            .when(check_left, |row| row.flex_row_reverse())
            .child(div().flex_1().min_w(px(0.)).child(content))
            .child(div().flex_none().debug_selector(|| format!("{}-check-{source_index}", model.id)).child(
                crate::controls::selector_list::render_selection_checkmark(selected, color, style.icon_size(), &mark),
            ));

        row = accessibility::option(row, label, visible_index, selected, enabled_item, active);
        if enabled_item {
            row = row.cursor_pointer().on_hover(hover).hover({
                let hover_background = colors.hover_background;
                let hover_foreground = colors.hover_foreground;
                move |style| style.bg(hover_background).text_color(hover_foreground)
            });

            if active {
                row = row.bg(colors.hover_background).text_color(colors.hover_foreground);
            }

            if let Some(click) = click {
                row = accessibility::option_click(row, click);
            }
        } else {
            row = crate::style::fade(row, style.disabled_opacity());
        }

        root = root.child(row);
    }

    root
}
