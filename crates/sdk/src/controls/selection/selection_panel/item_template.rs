use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Div, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, SharedString, Stateful,
    Window, div, prelude::*, px,
};

use crate::controls::selector_list::render_selection_checkmark;
use crate::style::lss::{InlinePosition, Prop};
use crate::infra::icon::{SelectionStatusIcons, render_icon_source};
use super::model::SelectionPanelItemLike;
use super::super::accessibility;

#[derive(Clone, Debug)]
pub struct SelectionPanelItemRenderModel<'a, T>
where
    T: SelectionPanelItemLike + 'static,
{
    pub panel_id: &'a SharedString,
    pub control_id: &'a SharedString,
    pub item: &'a T,
    pub source_index: usize,
    pub visible_index: usize,
    pub selected: bool,
    pub active: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub focus_visible: bool,
    pub enabled: bool,
    pub sibling_count: usize,
}

pub type SelectionPanelItemTemplate<T> =
    Arc<dyn for<'a> Fn(&SelectionPanelItemRenderModel<'a, T>, &mut App) -> AnyElement + Send + Sync + 'static>;

pub fn make_selection_panel_item_template<T, F, E>(template: F) -> SelectionPanelItemTemplate<T>
where
    T: SelectionPanelItemLike + 'static,
    F: for<'a> Fn(&SelectionPanelItemRenderModel<'a, T>, &mut App) -> E + Send + Sync + 'static,
    E: IntoElement + 'static,
{
    Arc::new(move |model, cx| template(model, cx).into_any_element())
}

pub(super) fn default_item_template<T: SelectionPanelItemLike + 'static>() -> SelectionPanelItemTemplate<T> {
    make_selection_panel_item_template(|model: &SelectionPanelItemRenderModel<T>, cx| {
        model.item.resolve_label(cx).block(div(), 0.)
    })
}

pub type SelectionPanelItemTemplateModifier<T> = Box<
    dyn for<'a> Fn(AnyElement, &SelectionPanelItemRenderModel<'a, T>, &mut App) -> AnyElement + Send + Sync + 'static,
>;

pub(super) fn item_template_with_modifier<T, F>(
    template: SelectionPanelItemTemplate<T>,
    modifier: F,
) -> SelectionPanelItemTemplate<T>
where
    T: SelectionPanelItemLike + 'static,
    F: for<'a> Fn(AnyElement, &SelectionPanelItemRenderModel<'a, T>, &mut App) -> AnyElement + Send + Sync + 'static,
{
    Arc::new(move |model, cx| {
        let element = template(model, cx);
        modifier(element, model, cx)
    })
}

pub type SelectionPanelClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type SelectionPanelHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
pub type SelectionPanelMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type SelectionPanelMouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;

pub(crate) struct SelectionPanelItemRowHandlers {
    pub hover: SelectionPanelHoverHandler,
    pub mouse_down: Option<SelectionPanelMouseDownHandler>,
    pub mouse_up: Option<SelectionPanelMouseUpHandler>,
    pub mouse_up_out: Option<SelectionPanelMouseUpHandler>,
    pub click: Option<SelectionPanelClickHandler>,
}

pub(crate) struct SelectionPanelItemRowModel<'a, T>
where
    T: SelectionPanelItemLike + 'static,
{
    pub panel_id: &'a SharedString,
    pub control_id: &'a SharedString,
    pub item: &'a T,
    pub source_index: usize,
    pub visible_index: usize,
    pub selected: bool,
    pub active: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub focus_visible: bool,
    pub enabled: bool,
    pub sibling_count: usize,
    pub item_template: Option<&'a SelectionPanelItemTemplate<T>>,
    /// The panel's resolved style (#433): rows draw from its `item` part.
    pub style: &'a crate::controls::floating_menu::MenuStyle,
    pub show_selection_marker: bool,
    pub icons: SelectionStatusIcons,
}

pub(crate) fn render_selection_panel_item_row<T>(
    model: SelectionPanelItemRowModel<'_, T>,
    handlers: SelectionPanelItemRowHandlers,
    cx: &mut App,
) -> Stateful<Div>
where
    T: SelectionPanelItemLike + 'static,
{
    let SelectionPanelItemRowHandlers { hover, mouse_down, mouse_up, mouse_up_out, click } = handlers;

    let colors = model.style.row_colors();
    let icon_size = model.style.icon_size();
    let color = if model.enabled {
        colors.foreground
    } else {
        colors.disabled_foreground
    };

    let label = model.item.resolve_label(cx);
    let content = if let Some(item_template) = model.item_template {
        item_template(
            &SelectionPanelItemRenderModel {
                panel_id: model.panel_id,
                control_id: model.control_id,
                item: model.item,
                source_index: model.source_index,
                visible_index: model.visible_index,
                selected: model.selected,
                active: model.active,
                hovered: model.hovered,
                pressed: model.pressed,
                focused: model.focused,
                focus_visible: model.focus_visible,
                enabled: model.enabled,
                sibling_count: model.sibling_count,
            },
            cx,
        )
    } else {
        model.style.selector_label(&label, model.control_id, model.visible_index).into_any_element()
    };

    let id = model.control_id;
    let index = model.visible_index;
    let icon = model.item.icon().map(|icon| {
        div()
            .flex_none()
            .debug_selector(|| format!("{id}-icon-{index}"))
            .child(render_icon_source(icon, color, icon_size))
    });
    let check = model.show_selection_marker.then(|| {
        div().flex_none().debug_selector(|| format!("{id}-check-{index}")).child(render_selection_checkmark(
            model.selected,
            color,
            icon_size,
            &model.icons.selected,
        ))
    });
    let content = div().flex_1().min_w(px(0.)).child(content);
    let row = model
        .style
        .row(div().id((model.item.id().clone(), 0usize)), color)
        .flex_shrink_0()
        .debug_selector(|| format!("{id}-row-{index}"));
    let row = accessibility::option(row, label, index, model.selected, model.enabled, model.active && model.focused);
    let panel = model.style.panel();
    let icon_right = panel.get(Prop::new("item_icon_position")) == Some(InlinePosition::Right);
    let check_left = panel.get(Prop::new("checkmark_position")) == Some(InlinePosition::Left);
    // Keep the selection mark outermost when the two share a side.
    let mut row = match (icon_right, check_left) {
        (false, false) => row.children(icon).child(content).children(check),
        (true, true) => row.children(check).child(content).children(icon),
        (true, false) => row.child(content).children(icon).children(check),
        (false, true) => row.children(check).children(icon).child(content),
    };

    if model.enabled {
        row = row.cursor_pointer().on_hover(hover).hover({
            let (hover_background, hover_foreground) = (colors.hover_background, colors.hover_foreground);
            move |style| style.bg(hover_background).text_color(hover_foreground)
        });

        if model.active || model.pressed {
            row = row.bg(colors.hover_background).text_color(colors.hover_foreground);
        }

        if let Some(mouse_down) = mouse_down {
            row = row.on_mouse_down(MouseButton::Left, mouse_down);
        }
        if let Some(mouse_up) = mouse_up {
            row = row.on_mouse_up(MouseButton::Left, mouse_up);
        }
        if let Some(mouse_up_out) = mouse_up_out {
            row = row.on_mouse_up_out(MouseButton::Left, mouse_up_out);
        }
        if let Some(click) = click {
            row = accessibility::option_click(row, click);
        }
    } else {
        row = crate::style::fade(row, model.style.disabled_opacity());
    }

    row
}
