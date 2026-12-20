use crate::infra::focus_report::ReportsFocus as _;
use gpui::{
    App, Bounds, Context, DragMoveEvent, Empty, EventEmitter, FocusOutEvent, Focusable, IntoElement, MouseDownEvent,
    MouseUpEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString, Window, div, prelude::*, px,
};

use super::{
    ScrollbarBuilder, ScrollbarOrientation, ScrollbarRenderModel, ScrollbarStyle, ScrollbarTemplateHandlers,
    ScrollbarViewport,
};
use crate::infra::interaction::ControlInteraction;
use crate::infra::{
    label::{ReadingDirection, UiText},
    popup_placement::LayoutDirection,
};
use gpui::{
    Div, Stateful,
    accesskit::{Action, ActionData, Orientation},
};
use crate::controls::scrollbar::model::{ScrollbarModel, normalized_thumb_fraction};
use crate::infra::value::{ControlRange, value_from_input};
use crate::key_handling::{
    ControlKeyProfile, DecreaseValue, DecreaseValueLarge, IncreaseValue, IncreaseValueLarge, MoveToEnd, MoveToStart,
};
use crate::theme::observe_theme_revision;

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ScrollbarEvent {
    ValueChanged {
        value: f32,
    },
    DragStarted,
    DragEnded,
    /// The final value of a drag, a key step or a wheel step.
    Commit {
        value: f32,
    },
    FocusChanged {
        focused: bool,
    },
    HoverChanged {
        hovered: bool,
    },
}

#[derive(Clone, Debug)]
pub struct ScrollbarDrag {
    id: SharedString,
}

impl ScrollbarDrag {
    pub(crate) fn new(id: SharedString) -> Self {
        Self { id }
    }
}

impl Render for ScrollbarDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub struct Scrollbar {
    model: ScrollbarModel,
    interaction: ControlInteraction,
    track_bounds: Option<Bounds<Pixels>>,
    thumb_length: Option<f32>,
    drag_anchor: Option<f32>,
    scroll_remainder: f32,
    reversed: bool,
    focus_subscriptions: crate::infra::focus_report::FocusSubscriptions,
    focus_report: crate::infra::focus_report::FocusReport,
}

impl EventEmitter<ScrollbarEvent> for Scrollbar {}

impl Scrollbar {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> ScrollbarBuilder {
        ScrollbarBuilder::new(id)
    }

    pub(crate) fn from_builder(builder: ScrollbarBuilder, cx: &mut Context<Self>) -> Self {
        let enabled = builder.model.enabled;

        observe_theme_revision(cx, |_, cx| cx.notify()).detach();
        Self {
            reversed: builder.model.orientation == ScrollbarOrientation::Horizontal
                && ReadingDirection::of(cx) == LayoutDirection::RightToLeft,
            model: builder.model,
            interaction: ControlInteraction::new(enabled, cx),
            track_bounds: None,
            thumb_length: None,
            drag_anchor: None,
            scroll_remainder: 0.0,
            focus_subscriptions: Default::default(),
            focus_report: Default::default(),
        }
    }

    pub fn value(&self) -> f32 {
        self.model.value
    }

    pub fn range(&self) -> ControlRange {
        self.model.range
    }

    pub fn orientation(&self) -> ScrollbarOrientation {
        self.model.orientation
    }

    pub fn step(&self) -> f32 {
        self.model.step
    }

    pub fn page_step(&self) -> f32 {
        self.model.page_step
    }

    pub fn thumb_fraction(&self) -> f32 {
        self.model.thumb_fraction
    }

    pub fn style(&self) -> ScrollbarStyle {
        self.model.style
    }

    /// Name an existing scrollbar, including one hosted by a scroll container or popup.
    pub fn set_aria_label(&mut self, name: impl Into<UiText>, cx: &mut Context<Self>) {
        self.model.aria_label = Some(name.into());
        cx.notify();
    }

    pub fn set_value(&mut self, value: impl Into<f64>, cx: &mut Context<Self>) {
        let value = value_from_input(value);
        self.set_value_internal(value, false, cx);
    }

    pub fn set_range(&mut self, range: impl Into<ControlRange>, cx: &mut Context<Self>) {
        let range = range.into();
        let changed = self.model.range != range || self.model.viewport;
        self.model.viewport = false;
        self.model.range = range;
        let value = self.model.constrained_value(self.model.value);
        if changed || (self.model.value - value).abs() > f32::EPSILON {
            self.model.value = value;
            cx.notify();
        }
    }

    pub fn set_orientation(&mut self, orientation: ScrollbarOrientation, cx: &mut Context<Self>) {
        if self.model.orientation == orientation {
            return;
        }
        self.cancel_drag(cx);
        self.model.orientation = orientation;
        self.reversed = self.is_reversed(cx);
        self.track_bounds = None;
        self.thumb_length = None;
        cx.notify();
    }

    pub fn set_step(&mut self, step: impl Into<f64>, cx: &mut Context<Self>) {
        let step = crate::infra::value::normalized_step(value_from_input(step));
        if (self.model.step - step).abs() > f32::EPSILON {
            self.model.step = step;
            self.model.value = self.model.constrained_value(self.model.value);
            self.scroll_remainder = 0.0;
            cx.notify();
        }
    }

    pub fn set_page_step(&mut self, page_step: impl Into<f64>, cx: &mut Context<Self>) {
        let page_step = crate::infra::value::normalized_step(value_from_input(page_step));
        if (self.model.page_step - page_step).abs() > f32::EPSILON {
            self.model.page_step = page_step;
            cx.notify();
        }
    }

    pub fn set_thumb_fraction(&mut self, thumb_fraction: impl Into<f64>, cx: &mut Context<Self>) {
        let thumb_fraction = normalized_thumb_fraction(value_from_input(thumb_fraction));
        if (self.model.thumb_fraction - thumb_fraction).abs() > f32::EPSILON {
            self.model.thumb_fraction = thumb_fraction;
            cx.notify();
        }
    }

    pub fn set_viewport(
        &mut self,
        content_start: impl Into<f64>,
        content_end: impl Into<f64>,
        visible_start: impl Into<f64>,
        visible_end: impl Into<f64>,
        cx: &mut Context<Self>,
    ) {
        let viewport = ScrollbarViewport::new(
            value_from_input(content_start),
            value_from_input(content_end),
            value_from_input(visible_start),
            value_from_input(visible_end),
        );
        self.model.viewport = true;
        let range = viewport.scroll_range();
        let value = viewport.value(self.model.step);
        let thumb_fraction = viewport.thumb_fraction();
        let changed = self.model.range != range
            || (self.model.value - value).abs() > f32::EPSILON
            || (self.model.thumb_fraction - thumb_fraction).abs() > f32::EPSILON;

        self.model.range = range;
        self.model.value = value;
        self.model.thumb_fraction = thumb_fraction;

        if changed {
            cx.notify();
        }
    }

    pub fn set_length(&mut self, length: impl Into<f64>, cx: &mut Context<Self>) {
        let length = value_from_input(length);
        let length = (length.is_finite() && length > 0.0).then_some(length);
        if self.model.length != length {
            self.model.length = length;
            cx.notify();
        }
    }

    pub fn set_style(&mut self, style: ScrollbarStyle, cx: &mut Context<Self>) {
        if self.model.style != style {
            self.model.style = style;
            cx.notify();
        }
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn super::ScrollbarTemplate>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }

        let was_hovered = self.interaction.hovered();
        let was_pressed = self.interaction.is_pressed();
        self.model.enabled = enabled;
        self.interaction.set_enabled(enabled);
        if !enabled {
            self.drag_anchor = None;
            self.scroll_remainder = 0.0;
            if was_pressed {
                cx.emit(ScrollbarEvent::DragEnded);
            }
            if was_hovered {
                cx.emit(ScrollbarEvent::HoverChanged { hovered: false });
            }
            self.emit_focus_changed(false, cx);
        }
        cx.notify();
    }

    fn is_reversed(&self, cx: &App) -> bool {
        self.model.orientation == ScrollbarOrientation::Horizontal
            && ReadingDirection::of(cx) == LayoutDirection::RightToLeft
    }

    fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.drag_anchor = None;
        self.scroll_remainder = 0.;
        if self.interaction.handle_mouse_up() {
            cx.emit(ScrollbarEvent::DragEnded);
        }
    }

    fn render_model<'a>(&'a self, window: &Window) -> ScrollbarRenderModel<'a> {
        let progress = self.model.range.percentage(self.model.value);
        ScrollbarRenderModel {
            id: &self.model.id,
            orientation: self.model.orientation,
            range: self.model.range,
            step: self.model.step,
            page_step: self.model.page_step,
            value: self.model.value,
            percentage: if self.reversed { 1. - progress } else { progress },
            thumb_fraction: self.model.thumb_fraction,
            length: self.model.length,
            style: self.model.style,
            enabled: self.model.enabled,
            state: self.interaction.render_state(self.model.enabled, window),
        }
    }

    fn template_handlers(&self, cx: &mut Context<Self>) -> ScrollbarTemplateHandlers {
        ScrollbarTemplateHandlers {
            track_bounds: Box::new(cx.listener(Self::handle_track_bounds)),
            thumb_bounds: Box::new(cx.listener(Self::handle_thumb_bounds)),
            hover: Box::new(cx.listener(Self::handle_hover)),
            mouse_down: Box::new(cx.listener(Self::handle_mouse_down)),
            mouse_up: Box::new(cx.listener(Self::handle_mouse_up)),
            mouse_up_out: Box::new(cx.listener(Self::handle_mouse_up)),
            drag_move: Box::new(cx.listener(Self::handle_drag_move)),
            scroll_wheel: Box::new(cx.listener(Self::handle_scroll_wheel)),
        }
    }

    fn set_value_internal(&mut self, value: f32, emit: bool, cx: &mut Context<Self>) -> bool {
        let value = self.model.constrained_value(value);

        if (self.model.value - value).abs() <= f32::EPSILON {
            return false;
        }

        self.model.value = value;

        if emit {
            cx.emit(ScrollbarEvent::ValueChanged { value });
        }

        cx.notify();
        true
    }

    fn set_value_from_position(&mut self, position: Point<Pixels>, emit: bool, cx: &mut Context<Self>) -> bool {
        if !self.model.enabled {
            return false;
        }

        let Some(bounds) = self.track_bounds else {
            return false;
        };

        let track_length = self.axis_length(bounds);
        let track_length = f32::from(track_length);
        let thumb_length = self.resolved_thumb_length(track_length);

        let Some(percentage) = percentage_from_thumb_position(
            track_length,
            thumb_length,
            f32::from(self.axis_offset(position, bounds)),
            self.drag_anchor.unwrap_or(thumb_length * 0.5),
        ) else {
            return false;
        };

        let value = self.model.range.value_at(percentage);
        self.set_value_internal(value, emit, cx)
    }

    fn page_towards_position(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(bounds) = self.track_bounds else {
            return false;
        };

        let track_length = f32::from(self.axis_length(bounds));
        let thumb_length = self.resolved_thumb_length(track_length);
        let thumb_start = thumb_start_for(track_length, thumb_length, self.model.range.percentage(self.model.value));
        let pointer = f32::from(self.axis_offset(position, bounds));

        if pointer < thumb_start {
            self.adjust_value(-self.model.page_step, cx)
        } else if pointer > thumb_start + thumb_length {
            self.adjust_value(self.model.page_step, cx)
        } else {
            false
        }
    }

    fn set_drag_anchor_from_position(&mut self, position: Point<Pixels>) {
        let Some(bounds) = self.track_bounds else {
            return;
        };

        let track_length = f32::from(self.axis_length(bounds));
        let thumb_length = self.resolved_thumb_length(track_length);
        let thumb_start = thumb_start_for(track_length, thumb_length, self.model.range.percentage(self.model.value));
        let pointer = f32::from(self.axis_offset(position, bounds));

        self.drag_anchor = Some((pointer - thumb_start).clamp(0.0, thumb_length));
    }

    fn axis_length(&self, bounds: Bounds<Pixels>) -> Pixels {
        match self.model.orientation {
            ScrollbarOrientation::Horizontal => bounds.size.width,
            ScrollbarOrientation::Vertical => bounds.size.height,
        }
    }

    fn axis_offset(&self, position: Point<Pixels>, bounds: Bounds<Pixels>) -> Pixels {
        match self.model.orientation {
            ScrollbarOrientation::Horizontal if self.reversed => bounds.right() - position.x,
            ScrollbarOrientation::Horizontal => position.x - bounds.left(),
            ScrollbarOrientation::Vertical => position.y - bounds.top(),
        }
    }

    fn resolved_thumb_length(&self, track_length: f32) -> f32 {
        self.thumb_length
            .filter(|length| *length > 0.0)
            .unwrap_or_else(|| {
                thumb_length_for(
                    track_length,
                    self.model.thumb_fraction,
                    self.model.template.min_thumb_length(self.model.orientation, self.model.style),
                )
            })
            .min(track_length)
    }

    fn handle_track_bounds(&mut self, bounds: &Bounds<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) {
        self.track_bounds = Some(*bounds);
    }

    fn handle_thumb_bounds(&mut self, bounds: &Bounds<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) {
        self.thumb_length = Some(f32::from(self.axis_length(*bounds)));
    }

    fn handle_hover(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.interaction.handle_hover(*hovered) {
            cx.emit(ScrollbarEvent::HoverChanged { hovered: self.interaction.hovered() });
            cx.notify();
        }
    }

    fn handle_focus_in(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.model.enabled && self.emit_focus_changed(true, cx) {
            cx.notify();
        }
    }

    fn handle_focus_out(&mut self, _: FocusOutEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.emit_focus_changed(false, cx) {
            cx.notify();
        }
    }

    fn handle_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let was_pressed = self.interaction.is_pressed();
        let interaction_changed = self.interaction.handle_mouse_down(self.model.enabled, window, cx);
        if !self.model.enabled {
            if interaction_changed {
                cx.notify();
            }
            return;
        }

        self.set_drag_anchor_from_position(event.position);
        let value_changed = self.page_towards_position(event.position, cx);
        if value_changed {
            self.set_drag_anchor_from_position(event.position);
        }

        self.emit_drag_start_if_needed(was_pressed, cx);
        if interaction_changed || value_changed {
            cx.notify();
        }
    }

    fn handle_mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.drag_anchor = None;
        if self.interaction.handle_mouse_up() {
            cx.emit(ScrollbarEvent::Commit { value: self.model.value });
            cx.emit(ScrollbarEvent::DragEnded);
            cx.notify();
        }
    }

    fn handle_drag_move(&mut self, event: &DragMoveEvent<ScrollbarDrag>, _window: &mut Window, cx: &mut Context<Self>) {
        if event.drag(cx).id != self.model.id || !self.interaction.is_pressed() {
            return;
        }
        if self.is_reversed(cx) != self.reversed {
            self.cancel_drag(cx);
            return;
        }

        self.scroll_remainder = 0.0;
        self.track_bounds = Some(event.bounds);
        self.set_value_from_position(event.event.position, true, cx);
    }

    fn handle_scroll_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.model.enabled || !self.interaction.focus_handle().is_focused(window) {
            return;
        }

        let delta = scroll_value_delta(event.delta, self.model.orientation, self.reversed);
        if !delta.is_finite() || delta.abs() <= f32::EPSILON {
            return;
        }

        let value = self.model.value;
        self.scroll_remainder += delta;
        let target = value + self.scroll_remainder;
        let clamped_target = self.model.range.clamp(target);
        self.scroll_remainder = clamped_target - value;

        if self.set_value_internal(clamped_target, true, cx) {
            cx.emit(ScrollbarEvent::Commit { value: self.model.value });
            self.scroll_remainder -= self.model.value - value;
        }

        cx.stop_propagation();
    }

    fn adjust_value(&mut self, delta: f32, cx: &mut Context<Self>) -> bool {
        if !self.model.enabled {
            return false;
        }

        self.scroll_remainder = 0.0;
        let changed = self.set_value_internal(self.model.value + delta, true, cx);
        if changed {
            cx.emit(ScrollbarEvent::Commit { value: self.model.value });
        }
        changed
    }

    fn move_to_value(&mut self, value: f32, cx: &mut Context<Self>) {
        if !self.model.enabled {
            return;
        }

        self.scroll_remainder = 0.0;
        if self.set_value_internal(value, true, cx) {
            cx.emit(ScrollbarEvent::Commit { value: self.model.value });
        }
    }

    fn handle_decrease_value(&mut self, _: &DecreaseValue, _window: &mut Window, cx: &mut Context<Self>) {
        self.adjust_value(-self.model.step, cx);
    }

    fn handle_increase_value(&mut self, _: &IncreaseValue, _window: &mut Window, cx: &mut Context<Self>) {
        self.adjust_value(self.model.step, cx);
    }

    fn handle_decrease_value_large(&mut self, _: &DecreaseValueLarge, _window: &mut Window, cx: &mut Context<Self>) {
        self.adjust_value(-self.model.page_step, cx);
    }

    fn handle_increase_value_large(&mut self, _: &IncreaseValueLarge, _window: &mut Window, cx: &mut Context<Self>) {
        self.adjust_value(self.model.page_step, cx);
    }

    fn handle_move_to_start(&mut self, _: &MoveToStart, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to_value(self.model.range.start, cx);
    }

    fn handle_move_to_end(&mut self, _: &MoveToEnd, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to_value(self.model.range.end, cx);
    }

    fn emit_drag_start_if_needed(&mut self, was_pressed: bool, cx: &mut Context<Self>) {
        if was_pressed || !self.interaction.is_pressed() {
            return;
        }

        cx.emit(ScrollbarEvent::DragStarted);
    }
}

impl Focusable for Scrollbar {
    fn focus_handle(&self, _cx: &App) -> gpui::FocusHandle {
        self.interaction.focus_handle().clone()
    }
}

impl Scrollbar {
    fn interactive_root(&self, mut root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let orientation = match self.model.orientation {
            ScrollbarOrientation::Horizontal => Orientation::Horizontal,
            ScrollbarOrientation::Vertical => Orientation::Vertical,
        };
        root = root
            .role(gpui::Role::ScrollBar)
            .aria_orientation(orientation)
            .aria_numeric_value(self.model.value.into())
            .aria_min_numeric_value(self.model.range.start.into())
            .aria_max_numeric_value(self.model.range.end.into())
            .aria_numeric_value_step(self.model.step.into())
            .when_some(self.model.aria_label.as_ref(), |root, label| root.aria_label(label.resolve(cx)));
        if !self.model.enabled {
            return root.a11y_synthetic_children(|tree| tree.parent_node().set_disabled());
        }
        let mut keys = gpui::KeyContext::default();
        keys.add(ControlKeyProfile::ScrollOffset.context());
        if self.model.orientation == ScrollbarOrientation::Horizontal {
            keys.add("LumaScrollHorizontal");
            if self.reversed {
                keys.add("LumaScrollRtl");
            }
        } else {
            keys.add("LumaScrollVertical");
        }
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            let listener = cx.listener(move |this, value: &Option<f32>, _, cx| match action {
                Action::Increment => {
                    this.adjust_value(this.model.step, cx);
                }
                Action::Decrement => {
                    this.adjust_value(-this.model.step, cx);
                }
                Action::SetValue => {
                    if let Some(value) = *value
                        && value.is_finite()
                    {
                        this.move_to_value(value, cx);
                    }
                }
                _ => {}
            });
            root = root.on_a11y_action(action, move |data, window, cx| {
                let value = match data {
                    Some(ActionData::NumericValue(value)) => Some(*value as f32),
                    _ => None,
                };
                listener(&value, window, cx);
            });
        }
        root.track_focus(self.interaction.focus_handle())
            .key_context(keys)
            .on_action(cx.listener(Self::handle_decrease_value))
            .on_action(cx.listener(Self::handle_increase_value))
            .on_action(cx.listener(Self::handle_decrease_value_large))
            .on_action(cx.listener(Self::handle_increase_value_large))
            .on_action(cx.listener(Self::handle_move_to_start))
            .on_action(cx.listener(Self::handle_move_to_end))
    }
}

impl Render for Scrollbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.interaction.focus_handle().clone();
        self.focus_subscriptions
            .ensure(&focus_handle, window, cx, Self::handle_focus_in, Self::handle_focus_out);

        let reversed = self.is_reversed(cx);
        if reversed != self.reversed {
            self.reversed = reversed;
            self.cancel_drag(cx);
        }
        let model = self.render_model(window);
        let handlers = self.template_handlers(cx);
        let root = self.model.template.render(&model, handlers, window, cx);
        div().child(self.interactive_root(root, cx))
    }
}

fn thumb_length_for(track_length: f32, thumb_fraction: f32, min_thumb_length: f32) -> f32 {
    if track_length <= 0.0 {
        return 0.0;
    }

    let min_thumb_length = min_thumb_length.min(track_length);
    (track_length * thumb_fraction.clamp(0.05, 1.0)).clamp(min_thumb_length, track_length)
}

fn thumb_start_for(track_length: f32, thumb_length: f32, percentage: f32) -> f32 {
    ((track_length - thumb_length).max(0.0) * percentage.clamp(0.0, 1.0)).clamp(0.0, track_length)
}

fn percentage_from_thumb_position(
    track_length: f32,
    thumb_length: f32,
    pointer_offset: f32,
    drag_anchor: f32,
) -> Option<f32> {
    let travel = track_length - thumb_length;
    if travel <= 0.0 {
        return None;
    }

    Some(((pointer_offset - drag_anchor) / travel).clamp(0.0, 1.0))
}

fn scroll_value_delta(delta: ScrollDelta, orientation: ScrollbarOrientation, reversed: bool) -> f32 {
    let pixel_delta = delta.pixel_delta(px(20.0));
    let axis_delta = match orientation {
        ScrollbarOrientation::Horizontal => pixel_delta.x,
        ScrollbarOrientation::Vertical => pixel_delta.y,
    };

    // GPUI moves content. A scrollbar reports positive distance from reading start.
    if reversed {
        axis_delta.as_f32()
    } else {
        -axis_delta.as_f32()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{ScrollDelta, point, px};

    use super::{percentage_from_thumb_position, scroll_value_delta, thumb_length_for, thumb_start_for};
    use crate::controls::scrollbar::ScrollbarOrientation;

    #[cfg(feature = "test-support")]
    #[test]
    fn accessible_scrollbar_follows_locale_without_changing_the_offset() {
        use super::Scrollbar;
        use crate::infra::{
            label::UiText,
            popup_placement::{LayoutDirection::*, layout_direction, set_layout_direction},
        };
        use gpui::{
            Context, Element, InteractiveElement, TestAppContext, div,
            accesskit::{Action, Node, Orientation},
        };

        fn info(bar: &Scrollbar, cx: &mut Context<Scrollbar>) -> Node {
            let root = bar.interactive_root(div().id("bar"), cx);
            let mut node = Node::new(root.a11y_role().unwrap());
            root.write_a11y_info(&mut node);
            node
        }
        let mut app = TestAppContext::single();
        let (entity, cx) = app.add_window_view(|_, cx| {
            Scrollbar::from_builder(
                Scrollbar::new("private").horizontal().step(24.).viewport(0., 301., 25.25, 225.25),
                cx,
            )
        });
        cx.update(|_, cx| {
            entity.update(cx, |bar, cx| {
                assert_eq!(info(bar, cx).label(), None);
                bar.set_aria_label(
                    UiText::localized(|cx| match layout_direction(cx) {
                        LeftToRight => "Files".into(),
                        RightToLeft => "الملفات".into(),
                    }),
                    cx,
                );
            })
        });
        for (direction, label, percentage) in [(LeftToRight, "Files", 0.25), (RightToLeft, "الملفات", 0.75)] {
            cx.update(|_, cx| {
                set_layout_direction(direction, cx);
                cx.refresh_windows();
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                entity.update(cx, |bar, cx| {
                    assert_eq!(bar.render_model(window).percentage, percentage);
                    let node = info(bar, cx);
                    assert_eq!(node.role(), gpui::Role::ScrollBar);
                    assert_eq!(node.orientation(), Some(Orientation::Horizontal));
                    assert_eq!(node.label(), Some(label));
                    assert_eq!(node.numeric_value(), Some(25.25));
                    assert_eq!(node.numeric_value_step(), Some(24.));
                    assert_eq!(node.min_numeric_value(), Some(0.));
                    assert_eq!(node.max_numeric_value(), Some(101.));
                    for action in [Action::Focus, Action::Increment, Action::Decrement, Action::SetValue] {
                        assert!(node.supports_action(action));
                    }
                })
            });
        }
        cx.update(|_, cx| {
            entity.update(cx, |bar, cx| {
                bar.set_orientation(ScrollbarOrientation::Vertical, cx);
                bar.set_enabled(false, cx);
                let node = info(bar, cx);
                assert_eq!(node.orientation(), Some(Orientation::Vertical));
                assert!(!node.supports_action(Action::Focus));
                assert!(!node.supports_action(Action::Increment));
                bar.set_enabled(true, cx);
                assert!(info(bar, cx).supports_action(Action::Focus));
            })
        });
    }

    #[test]
    fn thumb_length_respects_fraction_minimum_and_track() {
        assert_eq!(thumb_length_for(200.0, 0.25, 18.0), 50.0);
        assert_eq!(thumb_length_for(200.0, 0.01, 18.0), 18.0);
        assert_eq!(thumb_length_for(12.0, 0.25, 18.0), 12.0);
    }

    #[test]
    fn thumb_start_uses_remaining_travel() {
        assert_eq!(thumb_start_for(200.0, 50.0, 0.0), 0.0);
        assert_eq!(thumb_start_for(200.0, 50.0, 0.5), 75.0);
        assert_eq!(thumb_start_for(200.0, 50.0, 1.0), 150.0);
    }

    #[test]
    fn pointer_position_maps_through_drag_anchor() {
        assert_eq!(percentage_from_thumb_position(200.0, 50.0, 100.0, 25.0), Some(0.5));
        assert_eq!(percentage_from_thumb_position(200.0, 200.0, 100.0, 25.0), None);
    }

    #[test]
    fn scroll_delta_maps_to_scrollbar_value_axis() {
        assert_eq!(
            scroll_value_delta(ScrollDelta::Pixels(point(px(0.0), px(-12.0))), ScrollbarOrientation::Vertical, false),
            12.0
        );
        let delta = ScrollDelta::Lines(point(-3., 0.));
        assert_eq!(scroll_value_delta(delta, ScrollbarOrientation::Horizontal, false), 60.);
        assert_eq!(scroll_value_delta(delta, ScrollbarOrientation::Horizontal, true), -60.);
    }
}

impl crate::infra::focus_report::ReportsFocus for Scrollbar {
    type FocusEvent = ScrollbarEvent;

    fn focus_report(&mut self) -> &mut crate::infra::focus_report::FocusReport {
        &mut self.focus_report
    }

    fn focus_event(focused: bool) -> ScrollbarEvent {
        ScrollbarEvent::FocusChanged { focused }
    }

    fn focus_enabled(&self) -> bool {
        self.model.enabled
    }
}
