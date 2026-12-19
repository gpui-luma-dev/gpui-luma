//! Field chrome and semantics use the UI language independently of the editable text.
use gpui::{AnyElement, App, Div, SharedString, Stateful, TextDirection, div, px, prelude::*, svg};
use crate::controls::button::ControlIcon;
use crate::style::lss::{InlinePosition, Prop, Resolved};

fn rtl(cx: &App) -> bool {
    crate::infra::label::ReadingDirection::of(cx) == crate::infra::popup_placement::LayoutDirection::RightToLeft
}

pub(super) fn field_direction(direction: TextDirection, empty: bool, cx: &App) -> TextDirection {
    if empty && direction == TextDirection::Auto && rtl(cx) {
        TextDirection::RightToLeft
    } else {
        direction
    }
}

pub(super) fn accessible(
    root: Stateful<Div>,
    value: SharedString,
    placeholder: &SharedString,
    label: Option<SharedString>,
    enabled: bool,
    invalid: bool,
) -> Stateful<Div> {
    root.aria_value(value)
        .when(!placeholder.is_empty(), |root| root.aria_placeholder(placeholder.clone()))
        .when_some(label.filter(|name| !name.is_empty()), |root, name| root.aria_label(name))
        .when(!enabled || invalid, |root| {
            root.a11y_synthetic_children(move |tree| {
                if !enabled {
                    tree.parent_node().set_disabled();
                }
                if invalid {
                    tree.parent_node().set_invalid(gpui::accesskit::Invalid::True);
                }
            })
        })
}

pub(super) fn content(
    style: &Resolved,
    placeholder: &SharedString,
    opacity: f32,
    prefix: Option<&ControlIcon>,
    editor: AnyElement,
    cx: &App,
) -> Div {
    use crate::style::PartRead;
    let root = style.root();
    let rtl = rtl(cx);
    // The prompt measures the field even when hidden. Align its whole box so the
    // writing direction of the prompt cannot change its placement.
    let hint = div()
        .flex()
        .w_full()
        .when(rtl, |row| row.justify_end())
        .text_color(root.color("placeholder"))
        .opacity(opacity)
        .child(div().flex_none().whitespace_nowrap().child(placeholder.clone()));
    let viewport = div()
        .relative()
        .min_w(px(0.))
        .flex_1()
        .h(px(super::input_typography(root).line_height))
        .overflow_hidden()
        .child(hint)
        .child(div().absolute().inset_0().child(editor));
    let Some(icon) = prefix else { return viewport };
    div()
        .min_w(px(0.))
        .flex_1()
        .flex()
        .items_center()
        .gap(px(root.gap().unwrap_or_default()))
        .when(root.get(Prop::new("prefix_icon_position")) == Some(InlinePosition::Right), |row| {
            row.flex_row_reverse()
        })
        .child(render_prefix_icon(icon, root.color("icon"), root.number("icon_size")))
        .child(viewport)
}

fn render_prefix_icon(icon: &ControlIcon, color: gpui::Hsla, size: f32) -> AnyElement {
    match icon {
        ControlIcon::Lucide(icon) => div()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size))
            .line_height(px(size))
            .text_color(color)
            .child(crate::infra::icon::lucide_icon(*icon, color, size))
            .into_any_element(),
        ControlIcon::SvgPath(path) => svg().size(px(size)).text_color(color).path(path.clone()).into_any_element(),
    }
}
