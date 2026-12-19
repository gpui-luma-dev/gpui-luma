use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};

use gpui::{AnyElement, App, Div, FontWeight, SharedString, Stateful, Window, div, px, relative, prelude::*};

use super::model::{StepperLabelPlacement, StepperRenderModel};
use super::theme::{StepperTheme, default_stepper_theme};
use crate::style::PartRead;
use crate::style::lss::{InlinePosition, PartView, Prop};
use crate::infra::{
    label::{IntegerFormatter, ReadingDirection, edge_alignment},
    popup_placement::LayoutDirection,
};
use super::StepperText;
use gpui::{
    Role,
    accesskit::{AriaCurrent, ListStyle, Node},
};
use super::StepState;
use crate::controls::progress::{ProgressDirection, ProgressOrientation};

pub type StepperTemplateModifier =
    Box<dyn Fn(Stateful<Div>, &StepperRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static>;

pub trait StepperTemplate: Send + Sync {
    /// Physical start for automatic horizontal progression. Wrappers should delegate this.
    fn first_step_position(&self, _enabled: bool, _cx: &App) -> InlinePosition {
        InlinePosition::Left
    }

    /// Resolved descriptions and accessibility text. Existing templates receive titles via the model.
    fn render_labeled(
        &self,
        model: &StepperRenderModel<'_>,
        _text: &StepperText,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.render(model, window, cx)
    }

    fn render(&self, model: &StepperRenderModel<'_>, window: &mut Window, cx: &mut App) -> Stateful<Div>;
}

impl RenderModel for dyn StepperTemplate {
    type Model<'a> = StepperRenderModel<'a>;
}

pub struct ThemedStepperTemplate {
    theme: Arc<dyn StepperTheme>,
    modifiers: Vec<StepperTemplateModifier>,
}

impl ThemedStepperTemplate {
    pub fn new(theme: Arc<dyn StepperTheme>) -> Self {
        Self { theme, modifiers: Vec::new() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &StepperRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

pub fn default_stepper_template() -> Arc<dyn StepperTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn StepperTemplate>> = OnceLock::new();

    TEMPLATE.get_or_init(|| Arc::new(ThemedStepperTemplate::new(default_stepper_theme()))).clone()
}

pub(super) fn template_with_modifier<F>(template: Arc<dyn StepperTemplate>, modifier: F) -> Arc<dyn StepperTemplate>
where
    F: Fn(Stateful<Div>, &StepperRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl StepperTemplate for ModifiedTemplate<dyn StepperTemplate> {
    fn first_step_position(&self, enabled: bool, cx: &App) -> InlinePosition {
        self.base.first_step_position(enabled, cx)
    }

    fn render_labeled(
        &self,
        model: &StepperRenderModel<'_>,
        text: &StepperText,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.apply(self.base.render_labeled(model, text, window, cx), model)
    }

    fn render(&self, model: &StepperRenderModel<'_>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let root = self.base.render(model, window, cx);
        self.apply(root, model)
    }
}

impl StepperTemplate for ThemedStepperTemplate {
    fn first_step_position(&self, enabled: bool, cx: &App) -> InlinePosition {
        let binding = self.theme.style().reading_direction(ReadingDirection::of(cx));
        super::resolve_stepper(&binding, enabled)
            .root()
            .get(Prop::new("first_step_position"))
            .unwrap_or(InlinePosition::Left)
    }

    fn render(&self, model: &StepperRenderModel<'_>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let complete = model.step_states.iter().all(|state| *state == StepState::Complete);
        self.render_labeled(model, &StepperText { complete, ..Default::default() }, window, cx)
    }

    fn render_labeled(
        &self,
        model: &StepperRenderModel<'_>,
        text: &StepperText,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let direction = ReadingDirection::of(cx);
        let rtl = direction == LayoutDirection::RightToLeft;
        let binding = self.theme.style().reading_direction(direction);
        let resolved = super::resolve_stepper(&binding, model.enabled);
        let look = resolved.root();
        let horizontal = model.direction.orientation() == ProgressOrientation::Horizontal;
        let indicator = render_steps(model, text, look, rtl, cx);

        let root = if model.has_content_panel() {
            let panel = render_content_panel(model, horizontal, look, window, cx);
            if horizontal {
                div()
                    .id((model.id.clone(), 0usize))
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(look.number("content_gap")))
                    .child(indicator)
                    .child(panel)
            } else {
                div()
                    .id((model.id.clone(), 0usize))
                    .h_full()
                    .w_full()
                    .flex()
                    .flex_row()
                    .when(rtl, |root| root.flex_row_reverse())
                    .gap(px(look.number("content_gap")))
                    .child(indicator.flex_1())
                    .child(panel.flex_1().min_w(px(0.)))
            }
        } else {
            indicator
        };

        apply_template_modifiers(&self.modifiers, root, model)
    }
}

// GPUI rows start on the left and columns at the top. Keep children in workflow
// order for accessibility and step identity, reversing only the layout axis.
fn reversed(direction: ProgressDirection) -> bool {
    matches!(direction, ProgressDirection::RightToLeft | ProgressDirection::BottomToTop)
}

fn step_state(node: &mut Node, current: bool, state: Option<SharedString>) {
    if current {
        node.set_aria_current(AriaCurrent::Step);
    }
    if let Some(state) = state {
        node.set_state_description(state.to_string());
    }
}

fn step_item(model: &StepperRenderModel<'_>, text: &StepperText, index: usize, number: &SharedString) -> Stateful<Div> {
    let current = !text.complete && index == model.current_step;
    let state = text.state_text.get(index).cloned();
    let name = model.labels.get(index).filter(|name| !name.is_empty()).cloned().unwrap_or_else(|| number.clone());
    div()
        .id(("step", index))
        .debug_selector(move || format!("stepper-step-{index}"))
        .role(Role::ListItem)
        .aria_position_in_set(index)
        .aria_label(name)
        .when_some(text.descriptions.get(index).cloned().flatten(), |item, description| {
            item.aria_description(description)
        })
        .a11y_synthetic_children(move |tree| step_state(tree.parent_node(), current, state))
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .flex()
        .items_center()
}

fn render_steps(
    model: &StepperRenderModel<'_>,
    text: &StepperText,
    look: PartView<'_>,
    rtl: bool,
    cx: &App,
) -> Stateful<Div> {
    let horizontal = model.direction.orientation() == ProgressOrientation::Horizontal;
    let reverse = reversed(model.direction);
    let side = if horizontal {
        None
    } else {
        match model.label_placement {
            StepperLabelPlacement::Below => None,
            StepperLabelPlacement::Side => Some(look.get(Prop::new("label_position")) == Some(InlinePosition::Left)),
            StepperLabelPlacement::Start => Some(!rtl),
            StepperLabelPlacement::End => Some(rtl),
        }
    };
    let disabled = !model.enabled;
    let mut root = div()
        .id(model.id.clone())
        .role(Role::List)
        .when_some(text.aria_label.clone(), |root, name| root.aria_label(name))
        .aria_size_of_set(model.step_count)
        .aria_orientation(if horizontal {
            gpui::Orientation::Horizontal
        } else {
            gpui::Orientation::Vertical
        })
        .a11y_synthetic_children(move |tree| {
            let node = tree.parent_node();
            node.set_list_style(ListStyle::Numeric);
            if disabled {
                node.set_disabled();
            }
        })
        .w_full()
        .flex();
    let size = look.number("step_badge_size");
    root = if horizontal {
        root.items_start().flex_row().when(reverse, |row| row.flex_row_reverse())
    } else {
        let min_width = if side.is_some() {
            size + look.number("side_label_width")
        } else {
            size + look.number("label_width")
        };
        root.h_full().min_w(px(min_width)).flex_col().when(reverse, |column| column.flex_col_reverse())
    };

    for index in 0..model.step_count {
        let number = IntegerFormatter::format(index + 1, cx);
        let item = step_item(model, text, index, &number);
        let state = model.step_states.get(index).copied().unwrap_or(StepState::Incomplete);
        let badge = render_badge(index, number, state, size, look, model.icons);
        let label = model.labels.get(index).map(|title| {
            let description = text.descriptions.get(index).and_then(Option::as_ref);
            render_step_label(index, title, description, look, side, cx)
        });
        let gap = px(look.number("label_gap"));
        let row = if horizontal {
            item.flex_col().gap(gap).child(badge_track(model, index, badge, look)).children(label)
        } else if let Some(left) = side {
            let slot = div().flex_1().min_w(px(0.)).flex().when(left, |slot| slot.justify_end()).children(label);
            item.flex_row()
                .when(!left, |row| row.flex_row_reverse())
                .gap(px(look.number("side_label_gap")))
                .child(slot)
                .child(badge_track(model, index, badge, look))
                .child(div().flex_1())
        } else {
            let center = div().flex().flex_col().items_center().gap(gap).child(badge).children(label);
            item.flex_col().child(badge_track(model, index, center.into_any_element(), look))
        };
        root = root.child(row);
    }
    root
}

fn render_step_label(
    index: usize,
    title: &SharedString,
    description: Option<&SharedString>,
    look: PartView<'_>,
    left: Option<bool>,
    cx: &App,
) -> Div {
    // Side labels face the badge. Centered labels stay centered in either language.
    let alignment = |text: &str| left.map_or(gpui::TextAlign::Center, |left| edge_alignment(text, left, cx));
    let typography = look.typography(12., 16.);
    let block = div()
        .min_w(px(0.))
        .max_w_full()
        .flex()
        .flex_col()
        .debug_selector(move || format!("stepper-label-{index}"))
        .text_size(px(typography.size))
        .font_weight(look.font_weight())
        .line_height(px(typography.line_height))
        .text_color(look.color("incomplete_foreground"))
        .text_align(alignment(title))
        .child(title.clone())
        .when_some(description, |block, description| {
            block.child(
                div()
                    .debug_selector(move || format!("stepper-description-{index}"))
                    .font_weight(FontWeight::NORMAL)
                    .text_align(alignment(description))
                    .child(description.clone()),
            )
        });
    match left {
        None => block.items_center(),
        Some(true) => block.items_end(),
        Some(false) => block.items_start(),
    }
}

// Each edge between consecutive badges is split between two cells. Fill the
// outgoing half completely before entering the next cell's incoming half.
fn connector_fill(display_step: f32, index: usize, incoming: bool) -> f32 {
    let offset = if incoming { 1. } else { 0. };
    ((display_step - index as f32) * 2. + offset).clamp(0., 1.)
}

fn badge_track(model: &StepperRenderModel<'_>, index: usize, badge: AnyElement, look: PartView<'_>) -> Div {
    let horizontal = model.direction.orientation() == ProgressOrientation::Horizontal;
    let reverse = reversed(model.direction);
    let thickness = px(look.number("track_thickness"));
    let connector = |incoming: bool| {
        let empty = if incoming {
            index == 0
        } else {
            index + 1 == model.step_count
        };
        let track = div().flex_1().relative();
        let track = if horizontal {
            track.h(thickness)
        } else {
            track.w(thickness)
        };
        if empty {
            return track;
        }
        let fill = relative(connector_fill(model.display_step, index, incoming));
        let active = div()
            .absolute()
            .bg(look.color("track_active"))
            .debug_selector(move || format!("stepper-fill-{index}-{incoming}"));
        let active = match model.direction {
            ProgressDirection::LeftToRight => active.left_0().top_0().h_full().w(fill),
            ProgressDirection::RightToLeft => active.right_0().top_0().h_full().w(fill),
            ProgressDirection::TopToBottom => active.top_0().left_0().w_full().h(fill),
            ProgressDirection::BottomToTop => active.bottom_0().left_0().w_full().h(fill),
        };
        track.bg(look.color("track_muted")).child(active)
    };
    let line = div().flex().items_center();
    let line = if horizontal {
        line.w_full().flex_row().when(reverse, |line| line.flex_row_reverse())
    } else {
        line.h_full().flex_col().when(reverse, |line| line.flex_col_reverse())
    };
    line.child(connector(true)).child(badge).child(connector(false))
}

fn render_content_panel(
    model: &StepperRenderModel<'_>,
    horizontal: bool,
    look: PartView<'_>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let progress = model.transition_progress.clamp(0.0, 1.0);
    let max_index = model.step_count.saturating_sub(1);
    let from_index = model.from_step.round().clamp(0.0, max_index as f32) as usize;
    let to_index = model.to_step.min(max_index);
    let settled = progress >= 1.0 - f32::EPSILON || from_index == to_index;
    let forward = (to_index as f32 >= model.from_step) != reversed(model.direction);

    let mut host = div().id((model.id.clone(), 1usize)).relative().overflow_hidden().w_full();

    if let Some(height) = model.content_height {
        host = host.h(px(height));
    } else {
        host = host.h(px(look.number("content_height")));
    }

    if settled {
        if let Some(renderer) = model.step_contents.get(to_index).and_then(|slot| slot.as_ref()) {
            host = host.child(positioned_panel(renderer(window, cx), horizontal, 0.0, to_index));
        }
    } else {
        // Slide outgoing out and incoming in along the stepper axis.
        let (from_offset, to_offset) = if forward {
            (-progress, 1.0 - progress)
        } else {
            (progress, -(1.0 - progress))
        };
        if let Some(renderer) = model.step_contents.get(from_index).and_then(|slot| slot.as_ref()) {
            host = host.child(
                positioned_panel(renderer(window, cx), horizontal, from_offset, from_index)
                    .role(Role::Group)
                    .a11y_synthetic_children(|tree| tree.parent_node().set_hidden()),
            );
        }
        if let Some(renderer) = model.step_contents.get(to_index).and_then(|slot| slot.as_ref()) {
            host = host.child(positioned_panel(renderer(window, cx), horizontal, to_offset, to_index));
        }
    }

    host
}

fn positioned_panel(content: AnyElement, horizontal: bool, offset: f32, index: usize) -> Stateful<Div> {
    let mut panel = div()
        .id(("step-panel", index))
        .debug_selector(move || format!("stepper-panel-{index}"))
        .absolute()
        .top_0()
        .left_0()
        .size_full();

    if horizontal {
        panel = panel.left(relative(offset));
    } else {
        panel = panel.top(relative(offset));
    }

    panel.child(content)
}

fn render_badge(
    step_index: usize,
    number: SharedString,
    state: StepState,
    badge_size: f32,
    look: PartView<'_>,
    icons: &crate::infra::icon::SelectionStatusIcons,
) -> AnyElement {
    let badge_radius = badge_size / 2.0;
    let (background, foreground, border) = match state {
        StepState::Complete => (
            look.color("complete_background"),
            look.color("complete_foreground"),
            look.color("complete_background"),
        ),
        StepState::InProgress => {
            (look.color("current_background"), look.color("current_foreground"), look.color("current_background"))
        }
        StepState::Incomplete => (
            look.color("incomplete_background"),
            look.color("incomplete_foreground"),
            look.color("incomplete_border"),
        ),
    };

    div()
        .debug_selector(move || format!("stepper-badge-{step_index}"))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(badge_size))
        .rounded(px(badge_radius))
        .bg(background)
        .border(px(look.number("border_width")))
        .border_color(border)
        .child(match state {
            StepState::Complete => {
                render_checkmark(foreground, badge_size * look.number("glyph_scale"), &icons.completed)
            }
            StepState::InProgress | StepState::Incomplete => {
                render_step_number(number, foreground, badge_size * look.number("number_scale"), look.font_weight())
            }
        })
        .into_any_element()
}

fn render_checkmark(color: gpui::Hsla, size: f32, icon: &crate::infra::icon::IconSource) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color)
        .text_size(px(size))
        .child(crate::infra::icon::render_icon_source(icon, color, size))
        .into_any_element()
}

fn render_step_number(step_number: SharedString, color: gpui::Hsla, size: f32, weight: FontWeight) -> AnyElement {
    div()
        .font_weight(weight)
        .text_color(color)
        .text_size(px(size))
        .child(step_number)
        .into_any_element()
}

fn apply_template_modifiers(
    modifiers: &[StepperTemplateModifier],
    mut root: Stateful<Div>,
    model: &StepperRenderModel<'_>,
) -> Stateful<Div> {
    for modifier in modifiers {
        root = modifier(root, model);
    }
    root
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{Context, Element, Render, TestAppContext};
    use crate::controls::stepper::StepperBuilder;

    struct Frame {
        direction: ProgressDirection,
        back: bool,
    }

    impl Render for Frame {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let source = StepperBuilder::new("steps", 2)
                .step_content(0, |_, _| div().into_any_element())
                .step_content(1, |_, _| div().into_any_element())
                .model;
            let target = usize::from(!self.back);
            let model = StepperRenderModel {
                id: &source.id,
                step_count: 2,
                current_step: target,
                display_step: if self.back { 0.75 } else { 0.25 },
                transition_progress: 0.25,
                from_step: (1 - target) as f32,
                to_step: target,
                step_states: &[StepState::InProgress, StepState::Incomplete],
                labels: &[],
                label_placement: StepperLabelPlacement::Side,
                direction: self.direction,
                enabled: true,
                step_contents: &source.step_contents,
                content_height: Some(80.),
                icons: &source.icons,
            };
            div().w(px(480.)).h(px(240.)).child(source.template.render(&model, window, cx))
        }
    }

    #[test]
    fn connectors_and_panels_follow_the_axis_in_both_directions() {
        use ProgressDirection::*;
        for direction in [LeftToRight, RightToLeft, TopToBottom, BottomToTop] {
            let mut app = TestAppContext::single();
            let (frame, cx) = app.add_window_view(|_, _| Frame { direction, back: false });
            let horizontal = matches!(direction, LeftToRight | RightToLeft);
            let positive = matches!(direction, LeftToRight | TopToBottom);
            let center = |b: gpui::Bounds<gpui::Pixels>| if horizontal { b.center().x } else { b.center().y };
            let length = |b: gpui::Bounds<gpui::Pixels>| if horizontal { b.size.width } else { b.size.height };
            for back in [false, true] {
                frame.update(cx, |frame, cx| {
                    frame.back = back;
                    cx.notify();
                });
                cx.run_until_parked();
                let first = cx.debug_bounds("stepper-badge-0").unwrap();
                let second = cx.debug_bounds("stepper-badge-1").unwrap();
                assert_eq!(center(first) < center(second), positive, "{direction:?}");
                let distance = (center(second) - center(first)).abs() - length(first);
                let half = if back {
                    "stepper-fill-1-true"
                } else {
                    "stepper-fill-0-false"
                };
                let fill = cx.debug_bounds(half).unwrap();
                assert!(distance > px(0.));
                assert!((length(fill) - distance * 0.25).abs() <= px(1.), "{direction:?} {fill:?} {distance:?}");
                let origin = if back {
                    (center(first) + center(second)) * 0.5
                } else if positive {
                    center(first) + length(first) * 0.5
                } else {
                    center(first) - length(first) * 0.5
                };
                let start = center(fill) + length(fill) * if positive { -0.5 } else { 0.5 };
                assert!((start - origin).abs() <= px(1.), "{direction:?} {start:?} {origin:?}");
                let a = cx.debug_bounds("stepper-panel-0").unwrap();
                let b = cx.debug_bounds("stepper-panel-1").unwrap();
                assert_eq!(center(a) < center(b), positive, "{direction:?}, back={back}");
                assert_eq!((center(a) - center(b)).abs(), length(a));
            }
        }
    }

    #[test]
    fn list_items_report_logical_position_and_current_step_without_making_buttons() {
        let mut app = TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| Frame { direction: ProgressDirection::RightToLeft, back: false });
        cx.update(|window, cx| {
            let source = StepperBuilder::new("internal", 2).model;
            let model = StepperRenderModel {
                id: &source.id,
                step_count: 2,
                current_step: 1,
                display_step: 0.,
                transition_progress: 0.,
                from_step: 0.,
                to_step: 1,
                step_states: &[StepState::InProgress, StepState::Incomplete],
                labels: &["Account".into(), "الشحن".into()],
                label_placement: StepperLabelPlacement::Below,
                direction: ProgressDirection::RightToLeft,
                enabled: true,
                step_contents: &[],
                content_height: None,
                icons: &source.icons,
            };
            let text = StepperText {
                aria_label: Some("Checkout".into()),
                descriptions: vec![None, Some("عنوان التوصيل".into())],
                state_text: vec!["Done".into(), "Current".into()],
                complete: false,
            };
            let root = source.template.render_labeled(&model, &text, window, cx);
            assert_eq!(root.a11y_role(), Some(Role::List));
            let mut list = Node::new(Role::List);
            root.write_a11y_info(&mut list);
            assert_eq!(list.label(), Some("Checkout"));
            assert_eq!(list.size_of_set(), Some(2));
            let item = step_item(&model, &text, 1, &"٢".into());
            assert_eq!(item.a11y_role(), Some(Role::ListItem));
            let mut node = Node::new(Role::ListItem);
            item.write_a11y_info(&mut node);
            step_state(&mut node, true, text.state_text.get(1).cloned());
            assert_eq!(node.label(), Some("الشحن"));
            let unnamed = StepperRenderModel { labels: &[], ..model };
            let mut fallback = Node::new(Role::ListItem);
            step_item(&unnamed, &text, 1, &"٢".into()).write_a11y_info(&mut fallback);
            assert_eq!(fallback.label(), Some("٢"));
            assert_eq!(node.description(), Some("عنوان التوصيل"));
            assert_eq!(node.position_in_set(), Some(1));
            assert_eq!(node.state_description(), Some("Current"));
            assert_eq!(node.aria_current(), Some(AriaCurrent::Step));
        });
    }
}
