use gpui::{
    Context, Div, Element, Role, Stateful, Window,
    accesskit::{Action, ActionData, Orientation},
    div,
    prelude::*,
    px, relative,
};

use super::{SliderControl, SliderInputStrategy, ThumbId};
use super::super::{display_position, thumbs::thumb_value};

impl SliderControl {
    pub(super) fn accessible_root(&self, root: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        // A custom template may supply its own accessible tree.
        if root.a11y_role().is_some_and(|role| role != Role::Slider) {
            return root;
        }
        let name = self.accessibility.label.as_ref().map(|label| label.resolve(cx));
        let root = root.when_some(name, |root, name| root.aria_label(name));
        if self.model.thumbs.len() == 1 {
            return self.accessible_thumb(root, 0, cx);
        }

        // Use real, separately actionable nodes in logical order. The visual template is
        // free to reorder its painted thumbs to keep the active one on top.
        let size = self.thumb_size_px();
        root.role(Role::Group)
            .aria_size_of_set(self.model.thumbs.len())
            .when(!self.model.enabled, |root| root.a11y_synthetic_children(|tree| tree.parent_node().set_disabled()))
            .children(self.display_thumbs.iter().enumerate().map(|(index, thumb)| {
                let position = display_position(thumb.position, self.reversed());
                let node = div()
                    .id(("slider-value", thumb.id.as_u64()))
                    .absolute()
                    .aria_position_in_set(index)
                    .when(self.active_or_primary_thumb_id() == Some(thumb.id), |node| node.aria_active_descendant());
                let node = match self.model.strategy {
                    SliderInputStrategy::Horizontal => node
                        .size(px(size))
                        .left(relative(position))
                        .top(relative(0.5))
                        .ml(px(-size / 2.))
                        .mt(px(-size / 2.)),
                    SliderInputStrategy::Vertical => node
                        .size(px(size))
                        .left(relative(0.5))
                        .top(relative(1. - position))
                        .ml(px(-size / 2.))
                        .mt(px(-size * (1. - position))),
                    SliderInputStrategy::Angular { .. } => node.inset_0(),
                };
                self.accessible_thumb(node, index, cx)
            }))
    }

    fn accessible_thumb(&self, node: Stateful<Div>, index: usize, cx: &Context<Self>) -> Stateful<Div> {
        let thumb = &self.model.thumbs[index];
        let id = thumb.id;
        let value = thumb_value(thumb, self.model.range, &self.model);
        let label = self.accessibility.thumb_label.as_ref().map(|label| label(index).resolve(cx));
        let text = self.accessibility.value_text.as_ref().map(|text| text(value).resolve(cx));
        let intervals = &self.model.allowed_intervals;
        let min = intervals.first().map_or(self.model.range.start, |range| *range.start());
        let max = intervals.last().map_or(self.model.range.end, |range| *range.end());
        let mut node = node
            .role(Role::Slider)
            .when_some(label, |node, label| node.aria_label(label))
            .when_some(text, |node, text| node.aria_value(text))
            .aria_numeric_value(value.into())
            .aria_numeric_value_step(self.model.step.into())
            .aria_min_numeric_value(min.into())
            .aria_max_numeric_value(max.into());
        node = match self.model.strategy {
            SliderInputStrategy::Horizontal => node.aria_orientation(Orientation::Horizontal),
            SliderInputStrategy::Vertical => node.aria_orientation(Orientation::Vertical),
            SliderInputStrategy::Angular { .. } => node,
        };
        if !self.model.enabled {
            return node.a11y_synthetic_children(|tree| tree.parent_node().set_disabled());
        }
        for action in [Action::Focus, Action::Increment, Action::Decrement, Action::SetValue, Action::ShowContextMenu] {
            let slider = cx.weak_entity();
            node = node.on_a11y_action(action, move |data, window, cx| {
                let _ = slider.update(cx, |slider, cx| slider.accessible_action(id, action, data, window, cx));
            });
        }
        node
    }

    fn accessible_action(
        &mut self,
        id: ThumbId,
        action: Action,
        data: Option<&ActionData>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.enabled || !self.model.thumbs.iter().any(|thumb| thumb.id == id) {
            return;
        }
        if action == Action::ShowContextMenu {
            self.request_thumb_context(id, cx);
            return;
        }
        self.select_thumb_id(id, cx);
        match (action, data) {
            (Action::Focus, _) => self.interaction.focus_handle().focus(window, cx),
            (Action::Increment, _) => self.adjust_numeric_value(id, self.model.step, cx),
            (Action::Decrement, _) => self.adjust_numeric_value(id, -self.model.step, cx),
            (Action::SetValue, Some(ActionData::NumericValue(value))) if value.is_finite() => {
                self.move_to_value(*value as f32, cx);
            }
            _ => {}
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::controls::slider::SliderBuilder;
    use crate::infra::{
        label::UiText,
        popup_placement::{LayoutDirection, set_layout_direction, layout_direction},
    };
    use gpui::{TestAppContext, accesskit::Node};

    fn info(element: Stateful<Div>) -> Node {
        let mut node = Node::new(element.a11y_role().unwrap());
        element.write_a11y_info(&mut node);
        node
    }

    #[test]
    fn names_and_value_text_refresh_and_actions_target_the_requested_thumb() {
        let mut app = TestAppContext::single();
        let (slider, cx) = app.add_window_view(|_, cx| {
            SliderControl::from_builder(
                SliderBuilder::new("private-id")
                    .aria_label(UiText::localized(|cx| match layout_direction(cx) {
                        LayoutDirection::LeftToRight => "Levels".into(),
                        LayoutDirection::RightToLeft => "المستويات".into(),
                    }))
                    .thumb_label(|index| ["A", "B"][index])
                    .value_text(|value| {
                        UiText::localized(move |cx| match layout_direction(cx) {
                            LayoutDirection::LeftToRight => format!("{value}%").into(),
                            LayoutDirection::RightToLeft => format!("{value}٪").into(),
                        })
                    })
                    .vertical()
                    .range(10..90)
                    .step(5)
                    .multi_stop()
                    .thumb_values([(20, None), (65, None)])
                    .reversed(true),
                cx,
            )
        });
        for (direction, name, text) in
            [(LayoutDirection::LeftToRight, "Levels", "65%"), (LayoutDirection::RightToLeft, "المستويات", "65٪")]
        {
            cx.update(|_, app| {
                set_layout_direction(direction, app);
                slider.update(app, |slider, cx| {
                    let root = info(slider.accessible_root(div().id("root"), cx));
                    assert_eq!(root.role(), Role::Group);
                    assert_eq!(root.label(), Some(name));
                    assert_eq!(root.numeric_value(), None);
                    assert_eq!(root.size_of_set(), Some(2));
                    let thumb = info(slider.accessible_thumb(div().id("thumb"), 1, cx));
                    assert_eq!(thumb.role(), Role::Slider);
                    assert_eq!(thumb.label(), Some("B"));
                    assert_eq!(thumb.orientation(), Some(Orientation::Vertical));
                    assert_eq!(thumb.min_numeric_value(), Some(10.));
                    assert_eq!(thumb.max_numeric_value(), Some(90.));
                    assert_eq!(thumb.numeric_value_step(), Some(5.));
                    assert_eq!(thumb.numeric_value(), Some(65.));
                    assert_eq!(thumb.value(), Some(text));
                    assert!(thumb.supports_action(Action::Increment));
                    assert!(thumb.supports_action(Action::ShowContextMenu));
                });
            });
        }
        cx.update(|window, app| {
            slider.update(app, |slider, cx| {
                let second = slider.thumbs()[1].id;
                slider.accessible_action(second, Action::Increment, None, window, cx);
                assert_eq!(slider.active_thumb_id(), Some(second));
                assert_eq!(slider.value(), 20.);
                assert_eq!(slider.thumb_value(second), Some(70.));
                slider.accessible_action(second, Action::SetValue, Some(&ActionData::NumericValue(102.)), window, cx);
                assert_eq!(slider.thumb_value(second), Some(90.));
                slider.set_enabled(false, cx);
                slider.accessible_action(second, Action::Decrement, None, window, cx);
                assert_eq!(slider.thumb_value(second), Some(90.));
                assert!(!info(slider.accessible_thumb(div().id("thumb"), 1, cx)).supports_action(Action::Increment));
            })
        });
    }

    #[test]
    fn accessible_steps_use_the_numeric_step_even_with_angular_keyboard_steps() {
        let mut app = TestAppContext::single();
        let (slider, cx) = app.add_window_view(|_, cx| {
            SliderControl::from_builder(
                SliderBuilder::new("dial")
                    .angular(0., std::f32::consts::TAU)
                    .wrapping(true)
                    .keyboard_position_step(1. / 360.)
                    .range(0.0..1.0)
                    .step(0.001)
                    .value(0.5),
                cx,
            )
        });
        cx.update(|window, app| {
            slider.update(app, |slider, cx| {
                let id = slider.thumbs()[0].id;
                for reversed in [false, true] {
                    slider.set_reversed(reversed, cx);
                    slider.accessible_action(id, Action::Increment, None, window, cx);
                    assert!((slider.value() - 0.501).abs() < 1e-6);
                    slider.accessible_action(id, Action::Decrement, None, window, cx);
                    assert!((slider.value() - 0.5).abs() < 1e-6);
                }
            });
        });
    }

    #[test]
    fn single_thumb_uses_one_slider_node_and_never_exposes_the_id() {
        let mut app = TestAppContext::single();
        let (slider, cx) =
            app.add_window_view(|_, cx| SliderControl::from_builder(SliderBuilder::new("internal-id").value(25), cx));
        slider.update(cx, |slider, cx| {
            let node = info(slider.accessible_root(div().id("root"), cx));
            assert_eq!(node.role(), Role::Slider);
            assert_eq!(node.label(), None);
            assert_eq!(node.numeric_value(), Some(25.));
            assert_eq!(node.orientation(), Some(Orientation::Horizontal));
        });
    }
}
