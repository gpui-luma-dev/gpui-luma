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
    let listbox = gpui::Element::a11y_role(&root) == Some(gpui::Role::EditableComboBox);
    root.aria_value(value)
        .when(!placeholder.is_empty(), |root| root.aria_placeholder(placeholder.clone()))
        .when_some(label.filter(|name| !name.is_empty()), |root, name| root.aria_label(name))
        .when(listbox || !enabled || invalid, |root| {
            root.a11y_synthetic_children(move |tree| {
                if listbox {
                    tree.parent_node().set_has_popup(gpui::accesskit::HasPopup::Listbox);
                }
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

/// Both editors reserve space on the same side that hosts the bar. The bottom
/// corner grip moves independently and never reverses the vertical drag axis.
pub(super) struct AreaPlacement {
    pub bar_left: bool,
    pub grip_left: bool,
}

impl AreaPlacement {
    pub(super) fn read(style: &Resolved) -> Self {
        let left = |name| style.root().get(Prop::new(name)) == Some(InlinePosition::Left);
        Self { bar_left: left("scrollbar_position"), grip_left: left("resize_handle_position") }
    }

    pub(super) fn decorate(
        &self,
        control: Stateful<Div>,
        padding: f32,
        bar: Option<AnyElement>,
        grip: Option<Stateful<Div>>,
    ) -> Stateful<Div> {
        let geometry = crate::theme::stylesheet::SharedGeometry::sdk();
        let width = px(geometry.textarea_scrollbar_width);
        let inset = px(geometry.textarea_scrollbar_inset);
        let grip_inset = px(geometry.textarea_resize_inset);
        let reserved = if bar.is_some() { width } else { px(0.) };
        let shared_corner = grip.is_some() && self.bar_left == self.grip_left;
        control
            .pl(px(padding) + if self.bar_left { reserved } else { px(0.) })
            .pr(px(padding) + if self.bar_left { px(0.) } else { reserved })
            .when_some(bar, |control, bar| {
                control.child(
                    div()
                        .absolute()
                        .top(inset)
                        .bottom(if shared_corner {
                            px(geometry.textarea_resize_hit_size) + grip_inset
                        } else {
                            inset
                        })
                        .when(self.bar_left, |bar| bar.left(inset))
                        .when(!self.bar_left, |bar| bar.right(inset))
                        .w(width)
                        .flex()
                        .justify_center()
                        .child(bar),
                )
            })
            .when_some(grip, |control, grip| {
                control.child(
                    grip.absolute()
                        .bottom(grip_inset)
                        .when(self.grip_left, |grip| grip.left(grip_inset))
                        .when(!self.grip_left, |grip| grip.right(grip_inset)),
                )
            })
    }
}

pub(super) fn area_viewport(
    height: gpui::Pixels,
    editor: AnyElement,
    hint: &SharedString,
    show_hint: bool,
    color: gpui::Hsla,
    cx: &App,
) -> Div {
    div()
        .relative()
        .min_w(px(0.))
        .flex_1()
        .w_full()
        .h(height)
        .overflow_hidden()
        .when(show_hint, |viewport| {
            viewport.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .overflow_hidden()
                    .when(rtl(cx), |row| row.justify_end())
                    .text_color(color)
                    .child(div().min_w(px(0.)).child(hint.clone())),
            )
        })
        .child(div().absolute().inset_0().overflow_hidden().child(editor))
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
