use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};
use std::rc::Rc;
use gpui::{
    Pixels,
    accesskit::{Action, ActionData, Orientation},
};

use gpui::{App, Div, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, Stateful, Window, div, px, prelude::*};

use crate::style::PartRead;
use crate::style::lss::PartView;
use super::{DockSplitterDrag, DockSplitterRenderModel, SplitterOrientation};

pub type DockSplitterHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
pub type DockSplitterMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type DockSplitterMouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;
pub type DockSplitterKeyDownHandler = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App) + 'static>;

pub type SetPaneSizeHandler = Rc<dyn Fn(&Pixels, &mut Window, &mut App)>;

pub struct DockSplitterTemplateHandlers {
    /// Request an absolute pane size using the normal resize event stream.
    pub set_value: SetPaneSizeHandler,
    pub hover: DockSplitterHoverHandler,
    pub mouse_down: DockSplitterMouseDownHandler,
    pub mouse_up: DockSplitterMouseUpHandler,
    pub mouse_up_out: DockSplitterMouseUpHandler,
    pub key_down: DockSplitterKeyDownHandler,
}

pub trait DockSplitterTemplate: Send + Sync {
    fn render(
        &self,
        model: &DockSplitterRenderModel<'_>,
        look: PartView<'_>,
        handlers: DockSplitterTemplateHandlers,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Stateful<Div>;
}

impl RenderModel for dyn DockSplitterTemplate {
    type Model<'a> = DockSplitterRenderModel<'a>;
}

pub struct ThemedDockSplitterTemplate {
    show_thumb: bool,
    modifiers: RootModifiers<dyn DockSplitterTemplate>,
}

impl ThemedDockSplitterTemplate {
    pub fn new(show_thumb: bool) -> Self {
        Self { show_thumb, modifiers: RootModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &DockSplitterRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

impl Default for ThemedDockSplitterTemplate {
    fn default() -> Self {
        Self::new(false)
    }
}

pub fn default_dock_splitter_template() -> Arc<dyn DockSplitterTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn DockSplitterTemplate>> = OnceLock::new();

    TEMPLATE.get_or_init(|| Arc::new(ThemedDockSplitterTemplate::new(false))).clone()
}

pub(super) fn template_with_modifier<F>(
    template: Arc<dyn DockSplitterTemplate>,
    modifier: F,
) -> Arc<dyn DockSplitterTemplate>
where
    F: Fn(Stateful<Div>, &DockSplitterRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl DockSplitterTemplate for ModifiedTemplate<dyn DockSplitterTemplate> {
    fn render(
        &self,
        model: &DockSplitterRenderModel<'_>,
        look: PartView<'_>,
        handlers: DockSplitterTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, look, handlers, window, cx);
        self.apply(root, model)
    }
}

impl DockSplitterTemplate for ThemedDockSplitterTemplate {
    fn render(
        &self,
        model: &DockSplitterRenderModel<'_>,
        look: PartView<'_>,
        handlers: DockSplitterTemplateHandlers,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Stateful<Div> {
        let root = render_splitter(model, look, handlers, self.show_thumb);
        self.modifiers.apply(root, model)
    }
}

fn render_splitter(
    model: &DockSplitterRenderModel<'_>,
    look: PartView<'_>,
    handlers: DockSplitterTemplateHandlers,
    show_thumb: bool,
) -> Stateful<Div> {
    let DockSplitterTemplateHandlers { set_value, hover, mouse_down, mouse_up, mouse_up_out, key_down } = handlers;
    let line_color = if model.dragging || model.hovered || model.focused {
        look.color("hover_line")
    } else {
        look.color("line")
    };
    let half_inset = ((look.number("hit_target") - look.number("visible_line")) * 0.5).max(0.0);

    let mut root = div().id((model.id.clone(), 0usize)).relative().flex_shrink_0();

    root = match model.orientation {
        SplitterOrientation::Vertical => root.w(px(look.number("visible_line"))).h_full(),
        SplitterOrientation::Horizontal => root.h(px(look.number("visible_line"))).w_full(),
    };

    let hit = div().id(model.id.clone()).absolute();
    let line = div().absolute().bg(line_color);
    let hitbox = px(look.number("hit_target"));
    let thickness = px(look.number("visible_line"));
    let mut hit_target = match model.orientation {
        SplitterOrientation::Vertical => hit
            .left(px(-half_inset))
            .top_0()
            .bottom_0()
            .w(hitbox)
            .when(model.enabled, |hit| hit.cursor_col_resize())
            .child(line.left(px(half_inset)).top_0().bottom_0().w(thickness)),
        SplitterOrientation::Horizontal => hit
            .top(px(-half_inset))
            .left_0()
            .right_0()
            .h(hitbox)
            .when(model.enabled, |hit| hit.cursor_row_resize())
            .child(line.top(px(half_inset)).left_0().right_0().h(thickness)),
    };
    hit_target = accessible_hit_target(hit_target, model, set_value);
    if model.enabled {
        hit_target = hit_target
            .on_hover(hover)
            .on_mouse_down(MouseButton::Left, mouse_down)
            .on_mouse_up(MouseButton::Left, mouse_up)
            .on_mouse_up_out(MouseButton::Left, mouse_up_out)
            .on_key_down(key_down)
            .on_drag(DockSplitterDrag { id: model.id.clone() }, |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            });
    }

    if show_thumb && model.orientation == SplitterOrientation::Vertical {
        hit_target = hit_target.child(
            div().absolute().inset_0().flex().justify_center().items_center().child(
                div()
                    .rounded(px(look.number("thumb_radius")))
                    .bg(if model.hovered || model.dragging || model.focused {
                        look.color("thumb")
                    } else {
                        look.color("thumb").opacity(look.number("thumb_rest_opacity"))
                    })
                    .w(px(look.number("thumb_width")))
                    .h(px(look.number("thumb_height"))),
            ),
        );
    }

    root.child(hit_target)
}

pub(super) fn accessible_hit_target(
    mut hit: Stateful<Div>,
    model: &DockSplitterRenderModel<'_>,
    set_value: SetPaneSizeHandler,
) -> Stateful<Div> {
    hit = hit
        .role(gpui::Role::Splitter)
        .aria_orientation(match model.orientation {
            SplitterOrientation::Horizontal => Orientation::Horizontal,
            SplitterOrientation::Vertical => Orientation::Vertical,
        })
        .when_some(model.aria_label.clone(), |hit, name| hit.aria_label(name));
    if model.enabled {
        hit = hit.track_focus(model.focus_handle).tab_index(0);
    } else {
        hit = hit.a11y_synthetic_children(|tree| tree.parent_node().set_disabled());
    }
    let Some(pane) = model.pane else {
        return hit;
    };
    let step = px(model.keyboard_step);
    hit = hit
        .aria_numeric_value(pane.size.as_f32().into())
        .aria_min_numeric_value(pane.min.as_f32().into())
        .aria_max_numeric_value(pane.max.as_f32().into())
        .aria_numeric_value_step(model.keyboard_step.into());
    if model.enabled {
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            let set_value = set_value.clone();
            hit = hit.on_a11y_action(action, move |data, window, cx| {
                let size = match (action, data) {
                    (Action::Increment, _) => pane.size + step,
                    (Action::Decrement, _) => pane.size - step,
                    (Action::SetValue, Some(ActionData::NumericValue(v))) if v.is_finite() => px(*v as f32),
                    _ => return,
                };
                set_value(&size, window, cx);
            });
        }
    }
    hit
}
