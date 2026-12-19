use crate::style::PartRead;
use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};
use std::rc::Rc;
use gpui::accesskit::{Action, ActionData, Orientation};

use gpui::{
    AnyElement, App, ClickEvent, Div, DragMoveEvent, Hsla, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Stateful,
    Window, div, prelude::*, px,
};

use super::{SplitViewRenderModel, SplitViewSeparatorVisibility, control::SplitViewSeparatorDrag};

const CENTERED_CUE_OFFSET_FACTOR: f32 = 0.5;

pub type SplitViewHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
pub type SplitViewMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type SplitViewMouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;
pub type SplitViewClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type SplitViewDragMoveHandler =
    Box<dyn Fn(&DragMoveEvent<SplitViewSeparatorDrag>, &mut Window, &mut App) + 'static>;

pub type SplitViewResizeHandler = Rc<dyn Fn(&Pixels, &mut Window, &mut App)>;

pub struct SplitViewTemplateHandlers {
    /// Report the space for both panes, excluding the separator, after layout.
    pub available_width: SplitViewResizeHandler,
    /// A discrete keyboard or accessibility resize to the requested sidebar width.
    pub separator_resize: SplitViewResizeHandler,
    pub separator_hover: SplitViewHoverHandler,
    pub separator_mouse_down: SplitViewMouseDownHandler,
    pub separator_click: SplitViewClickHandler,
    pub mouse_up: SplitViewMouseUpHandler,
    pub mouse_up_out: SplitViewMouseUpHandler,
    pub drag_move: SplitViewDragMoveHandler,
}

pub type SplitViewTemplateModifier =
    Box<dyn Fn(Stateful<Div>, &SplitViewRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static>;

pub trait SplitViewTemplate: Send + Sync {
    fn render(
        &self,
        model: &SplitViewRenderModel<'_>,
        sidebar: AnyElement,
        content: AnyElement,
        handlers: SplitViewTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

impl RenderModel for dyn SplitViewTemplate {
    type Model<'a> = SplitViewRenderModel<'a>;
}

pub struct ThemedSplitViewTemplate {
    modifiers: RootModifiers<dyn SplitViewTemplate>,
}

impl ThemedSplitViewTemplate {
    pub fn new() -> Self {
        Self { modifiers: RootModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &SplitViewRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

impl Default for ThemedSplitViewTemplate {
    fn default() -> Self {
        Self::new()
    }
}

pub fn default_split_view_template() -> Arc<dyn SplitViewTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn SplitViewTemplate>> = OnceLock::new();

    TEMPLATE.get_or_init(|| Arc::new(ThemedSplitViewTemplate::new())).clone()
}

pub(super) fn modified_split_view_template<F>(
    template: Arc<dyn SplitViewTemplate>,
    modifier: F,
) -> Arc<dyn SplitViewTemplate>
where
    F: Fn(Stateful<Div>, &SplitViewRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl SplitViewTemplate for ModifiedTemplate<dyn SplitViewTemplate> {
    fn render(
        &self,
        model: &SplitViewRenderModel<'_>,
        sidebar: AnyElement,
        content: AnyElement,
        handlers: SplitViewTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, sidebar, content, handlers, window, cx);
        self.apply(root, model)
    }
}

impl SplitViewTemplate for ThemedSplitViewTemplate {
    fn render(
        &self,
        model: &SplitViewRenderModel<'_>,
        sidebar: AnyElement,
        content: AnyElement,
        handlers: SplitViewTemplateHandlers,
        window: &mut Window,
        _cx: &mut App,
    ) -> Stateful<Div> {
        let SplitViewTemplateHandlers {
            available_width,
            separator_resize,
            separator_hover,
            separator_mouse_down,
            separator_click,
            mouse_up,
            mouse_up_out,
            drag_move,
        } = handlers;
        let resolved = super::resolve_split_view(&model.theme.style(), model.enabled);
        let look = resolved.root();
        let geometry = crate::theme::stylesheet::SplitViewGeometry::from_resolved(&resolved);
        let separator_color = model.separator_color_override.unwrap_or(look.color("separator"));
        let separator_hover_color = model.separator_hover_color_override.unwrap_or(look.color("separator_hover"));
        let active = model.separator_hovered
            || (model.enabled && model.separator_focus.is_some_and(|focus| focus.is_focused(window)));
        let cue_color = if active {
            Some(separator_hover_color)
        } else {
            (model.separator_visibility == SplitViewSeparatorVisibility::Always).then_some(separator_color)
        };
        let cue_width = separator_cue_width(active, &geometry);
        let resize_enabled = model.enabled && model.resizable && !model.collapsed;
        let right = model.sidebar_on_right;
        let cue_left = if !model.collapsed {
            centered_separator_cue_left(cue_width, geometry.hitbox_width)
        } else if right {
            geometry.hitbox_width - geometry.expand_cue_left - cue_width
        } else {
            geometry.expand_cue_left
        };

        let mut separator = div()
            .id("separator")
            .debug_selector(|| "split-view-separator".into())
            .w(px(geometry.hitbox_width))
            .flex_none()
            .when(model.enabled, |handle| {
                handle
                    .on_hover(separator_hover)
                    .on_click(separator_click)
                    .on_mouse_down(MouseButton::Left, separator_mouse_down)
            })
            .child(render_separator_cue(cue_left, cue_width, cue_color, &geometry));
        separator = accessible_separator(separator, model, separator_resize);
        if model.collapsed {
            let inset = model.effective_sidebar_width.max(px(0.));
            separator = separator
                .absolute()
                .map(|el| if right { el.right(inset) } else { el.left(inset) })
                .top(px(geometry.expand_inset_y))
                .bottom(px(geometry.expand_inset_y))
                .when(model.enabled, |el| {
                    if right {
                        el.cursor_w_resize()
                    } else {
                        el.cursor_e_resize()
                    }
                });
        } else {
            separator = separator
                .relative()
                .h_full()
                .when(model.enabled && !resize_enabled, |this| this.cursor_pointer())
                .when(resize_enabled, |this| {
                    this.cursor_col_resize().on_drag(
                        SplitViewSeparatorDrag::new(model.id.clone()),
                        |drag: &SplitViewSeparatorDrag, _, _, cx: &mut App| {
                            cx.stop_propagation();
                            cx.new(|_| drag.clone())
                        },
                    )
                });
        }

        let mut row = div().size_full().flex().when(right, |row| row.flex_row_reverse()).child(
            div()
                .h_full()
                .w(model.effective_sidebar_width)
                .min_w_0()
                .flex_shrink(1.)
                .overflow_hidden()
                .when(model.effective_sidebar_width > px(0.), |pane| pane.child(sidebar)),
        );
        let expand_separator = if model.collapsed {
            Some(separator)
        } else {
            row = row.child(separator);
            None
        };
        row = row.child(div().h_full().min_w_0().flex_1().overflow_hidden().child(content));

        let mut root = div()
            .on_children_prepainted(move |bounds, window, cx| {
                if let Some(row) = bounds.first() {
                    let width = (row.size.width - px(geometry.hitbox_width)).max(px(0.));
                    available_width(&width, window, cx);
                }
            })
            .id(model.id.clone())
            .relative()
            .size_full()
            .overflow_hidden()
            .on_mouse_up(MouseButton::Left, mouse_up)
            .on_mouse_up_out(MouseButton::Left, mouse_up_out)
            .on_drag_move(drag_move)
            .child(row);

        if let Some(expand_separator) = expand_separator {
            root = root.child(expand_separator);
        }

        self.modifiers.apply(root, model)
    }
}

fn separator_cue_width(hovered: bool, geometry: &crate::theme::stylesheet::SplitViewGeometry) -> f32 {
    if hovered {
        geometry.cue_hovered_width
    } else {
        geometry.cue_width
    }
}

fn centered_separator_cue_left(width: f32, hitbox_width: f32) -> f32 {
    (hitbox_width - width) * CENTERED_CUE_OFFSET_FACTOR
}

const RESIZE_STEP: f32 = 10.;

pub(super) fn accessible_separator(
    mut node: Stateful<Div>,
    model: &SplitViewRenderModel<'_>,
    resize: SplitViewResizeHandler,
) -> Stateful<Div> {
    let width = model.sidebar_width.min(model.sidebar_max_width);
    let min = model.sidebar_min_width;
    let max = model.sidebar_max_width;
    node = node
        .role(gpui::Role::Splitter)
        .aria_orientation(Orientation::Vertical)
        .aria_expanded(!model.collapsed)
        .when_some(model.separator_aria_label.clone(), |node, label| node.aria_label(label));
    if model.resizable {
        let current = if model.collapsed {
            model.sidebar_collapsed_width.min(max)
        } else {
            width
        };
        node = node
            .aria_min_numeric_value(min.min(current).as_f32().into())
            .aria_max_numeric_value(max.as_f32().into())
            .aria_numeric_value(current.as_f32().into())
            .aria_numeric_value_step(RESIZE_STEP.into());
    }
    if !model.enabled {
        return node.a11y_synthetic_children(|tree| tree.parent_node().set_disabled());
    }
    node = node.when_some(model.separator_focus, |node, focus| node.track_focus(focus));
    if !model.resizable || model.collapsed {
        return node;
    }
    let step = px(RESIZE_STEP);
    let physical_step = if model.sidebar_on_right { -step } else { step };
    for action in [Action::Increment, Action::Decrement, Action::SetValue] {
        let resize = resize.clone();
        node = node.on_a11y_action(action, move |data, window, cx| {
            let next = match (action, data) {
                (Action::Increment, _) => width + step,
                (Action::Decrement, _) => width - step,
                (Action::SetValue, Some(ActionData::NumericValue(value))) if value.is_finite() => px(*value as f32),
                _ => return,
            };
            resize(&next, window, cx);
        });
    }
    node.on_key_down(move |event, window, cx| {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "left" => width - physical_step,
            "right" => width + physical_step,
            "home" => min,
            "end" => max,
            _ => return,
        };
        resize(&next, window, cx);
        window.prevent_default();
        cx.stop_propagation();
    })
}

fn render_separator_cue(
    left: f32,
    width: f32,
    color: Option<Hsla>,
    geometry: &crate::theme::stylesheet::SplitViewGeometry,
) -> Div {
    let mut cue = div()
        .absolute()
        .left(px(left))
        .top(px(geometry.cue_inset_y))
        .bottom(px(geometry.cue_inset_y))
        .w(px(width))
        .rounded(px(geometry.cue_radius));

    if let Some(color) = color {
        cue = cue.bg(color);
    }

    cue
}
