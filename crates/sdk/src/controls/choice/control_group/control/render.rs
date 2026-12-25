use gpui::{App, Context, IntoElement, Render, SharedString, Window, div, prelude::*};

use super::super::model::{
    ControlGroupFocusStrategy, ControlGroupItemLike, ControlGroupItemRenderModel, ControlGroupRenderModel,
};
use super::selection::selected_ids_contain;
use super::ControlGroupControl;
use crate::infra::state::{CompositeItemState, ControlFocusState};
use crate::key_handling::ControlKeyProfile;
use crate::motion::{VisualTransition};

impl<T> ControlGroupControl<T>
where
    T: ControlGroupItemLike + 'static,
{
    pub(super) fn render_model<'a>(&'a self, window: &mut Window, cx: &mut App) -> ControlGroupRenderModel<'a, T> {
        let focus = ControlFocusState::from_focus_handle(self.model.enabled, &self.focus_handle, window);
        let effective_selected_ids = self.model.effective_selected_ids();
        let item_count = self.model.items.len();

        let items = self
            .model
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let enabled = self.model.enabled && item.is_enabled();
                let selected = selected_ids_contain(effective_selected_ids, item.id());
                let active = self.model.active_id.as_ref().is_some_and(|active_id| active_id == item.id());
                let mut item_active = enabled && focus.focused && active;
                let mut item_focus_visible = enabled && focus.focus_visible && active;

                if enabled
                    && active
                    && self.model.focus_strategy == ControlGroupFocusStrategy::RovingItemFocus
                    && let Some(target) = self.focus_target_for_index(index, window, cx)
                    && target.focus_handle.is_focused(window)
                {
                    item_active = true;
                    item_focus_visible = crate::infra::state::focus_visible(true, window);
                }

                let state = CompositeItemState {
                    hovered: enabled && self.items_pointer.is_hovered(item.id()),
                    pressed: enabled && self.items_pointer.is_pressed(item.id()),
                    disabled: !enabled,
                    selected,
                    active: item_active,
                    focus_visible: item_focus_visible,
                };
                let state = self.item_state_override.as_ref().map_or(state, |map| map(item.id(), state));
                // The drawn selection follows the mapped state.
                let selected = state.selected;

                ControlGroupItemRenderModel {
                    group_id: &self.model.id,
                    stylesheet: &self.model.stylesheet,
                    layout: self.model.layout,
                    item,
                    label: item.resolve_label(cx),
                    index,
                    sibling_count: item_count,
                    selected,
                    selection_progress: if self.model.animated_selection {
                        self.selection_transitions
                            .get(item.id())
                            .map_or(if selected { 1.0 } else { 0.0 }, VisualTransition::progress)
                    } else if selected {
                        1.0
                    } else {
                        0.0
                    },
                    active,
                    enabled,
                    state,
                    selection_mode: self.model.selection_mode,
                    foreground: None,
                }
            })
            .collect();

        ControlGroupRenderModel {
            id: &self.model.id,
            stylesheet: &self.model.stylesheet,
            items,
            selected_ids: effective_selected_ids,
            active_id: self.model.active_id.as_ref(),
            selection_mode: self.model.selection_mode,
            state_mode: self.model.state_mode,
            enabled: self.model.enabled,
            layout: self.model.layout,
            scroll_handle: self.scroll_handle.as_ref(),
            focus,
            focus_strategy: self.model.focus_strategy,
            item_template: self.model.item_template.as_ref(),
            item_element_template: self.model.item_element_template.as_ref(),
        }
    }

    fn group_accessibility(&self, root: gpui::Stateful<gpui::Div>, cx: &App) -> gpui::Stateful<gpui::Div> {
        use gpui::Element;
        use super::super::ControlGroupLayout;
        let role = root.a11y_role();
        let root = if role.is_none() || role == Some(gpui::Role::RadioGroup) {
            let required = role == Some(gpui::Role::RadioGroup)
                && self.model.selection_mode == super::super::ControlSelectionMode::SingleRequired;
            let disabled = !self.model.enabled;
            root.role(role.unwrap_or(gpui::Role::Group))
                .aria_size_of_set(self.model.items.len())
                .aria_orientation(match self.model.layout {
                    ControlGroupLayout::Horizontal => gpui::Orientation::Horizontal,
                    ControlGroupLayout::Vertical => gpui::Orientation::Vertical,
                })
                .when(disabled || required, |group| {
                    group.a11y_synthetic_children(move |tree| {
                        let node = tree.parent_node();
                        if disabled {
                            node.set_disabled();
                        }
                        if required {
                            node.set_required();
                        }
                    })
                })
        } else {
            root
        };
        root.when_some(self.model.aria_label.as_ref(), |group, name| group.aria_label(name.resolve(cx)))
    }

    pub(super) fn sync_selection_transitions(&mut self) {
        let selected_ids = self.model.effective_selected_ids().to_vec();
        self.selection_transitions.retain(|id, _| self.model.items.iter().any(|item| item.id() == id));

        for item in &self.model.items {
            self.selection_transitions.entry(item.id().clone()).or_insert_with(|| {
                VisualTransition::with_transition(
                    if selected_ids_contain(&selected_ids, item.id()) {
                        1.0
                    } else {
                        0.0
                    },
                    self.model.motion.profile().selection.clone(),
                )
            });
        }

        self.sync_selection_transitions_to(&selected_ids);
    }

    pub(super) fn sync_selection_transitions_to(&mut self, selected_ids: &[SharedString]) {
        for item in &self.model.items {
            if let Some(transition) = self.selection_transitions.get_mut(item.id()) {
                let target = if selected_ids_contain(selected_ids, item.id()) {
                    1.0
                } else {
                    0.0
                };
                if self.model.animated_selection {
                    transition.set_target(target);
                } else {
                    transition.snap_to(target);
                }
            }
        }
    }
}

impl<T> Render for ControlGroupControl<T>
where
    T: ControlGroupItemLike + 'static,
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.model.animated_selection {
            let mut animating = false;
            for transition in self.selection_transitions.values_mut() {
                animating |= transition.sync();
            }
            if animating {
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }

        let focus_handle = self.focus_handle.clone();

        self.focus_subscriptions.ensure(
            &focus_handle,
            window,
            cx,
            Self::handle_group_focus_entry,
            Self::handle_group_focus_out,
        );
        self.ensure_item_focus_subscriptions(window, cx);

        if self.model.focus_strategy == ControlGroupFocusStrategy::RovingItemFocus
            && self.focus_handle.is_focused(window)
            && let Some(target) = self.active_focus_target(window, cx)
        {
            target.focus_handle.focus(window, cx);
        }

        let model = self.render_model(window, cx);
        let handlers = self.template_handlers(cx);

        let group = (self.model.template)(&model, handlers, window, cx);
        let root = div().child(
            self.group_accessibility(group, cx)
                .when(self.model.enabled, |root| root.track_focus(&self.focus_handle))
                .key_context(ControlKeyProfile::TabList.physical_context())
                .on_key_down(cx.listener(|this, event, window, cx| {
                    if this.model.enabled
                        && crate::key_handling::context_key(event)
                        && let Some(index) = this.active_index()
                        && (this.focus_handle.is_focused(window)
                            || this
                                .focus_target_for_index(index, window, cx)
                                .is_some_and(|target| target.focus_handle.is_focused(window)))
                        && let Some(Some(bounds)) = this.item_bounds.get(index)
                    {
                        let item_id = this.model.items[index].id().clone();
                        cx.emit(super::ControlGroupEvent::ItemContextRequested { item_id, position: bounds.center() });
                        cx.stop_propagation();
                    }
                }))
                .on_action(cx.listener(|this, arrow: &crate::key_handling::GroupArrow, window, cx| {
                    this.move_horizontal(arrow.right, window, cx);
                }))
                .on_action(cx.listener(Self::handle_select_previous_item))
                .on_action(cx.listener(Self::handle_select_next_item))
                .on_action(cx.listener(Self::handle_select_previous_row))
                .on_action(cx.listener(Self::handle_select_next_row))
                .on_action(cx.listener(Self::handle_select_first_item))
                .on_action(cx.listener(Self::handle_select_last_item))
                .on_action(cx.listener(Self::handle_activate_control))
                .on_key_up(cx.listener(Self::handle_key_up))
                .on_action(cx.listener(Self::handle_group_next_focus))
                .on_action(cx.listener(Self::handle_group_prev_focus)),
        );

        root.into_any_element()
    }
}

#[cfg(test)]
mod render_tests {
    use crate::controls::control_group::{ControlGroupControl, ControlGroupItem};
    use crate::infra::state::CompositeItemState;
    use gpui::SharedString;

    #[test]
    fn a_horizontal_row_reserves_more_space_for_the_longer_label() {
        use crate::controls::control_group::make_control_group_item_template;
        use gpui::{div, prelude::*, px};

        let mut app = gpui::TestAppContext::single();
        let (group, cx) = app.add_window_view(|_, cx| {
            ControlGroupControl::from_builder(
                ControlGroupControl::new("row")
                    .horizontal()
                    .items([ControlGroupItem::new("short").label("A"), ControlGroupItem::new("long").label("Long")])
                    // Use deterministic content widths across headless text backends.
                    .item_template(make_control_group_item_template(|item, _, _| {
                        div().w(px(24. * item.label.title.len() as f32)).h(px(20.))
                    })),
                cx,
            )
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let bounds = &group.read(cx).item_bounds;
            assert!(bounds[1].unwrap().size.width > bounds[0].unwrap().size.width, "{bounds:?}");
        });
    }

    #[test]
    fn radio_group_exposes_the_builder_orientation_and_checked_choices() {
        use crate::controls::radio_button::default_radio_button_template;
        use crate::controls::radio_group::{self, RadioGroupGeometry, RadioGroupLayout, render_radio_button_option};
        use crate::infra::label::Label;
        use gpui::{Element, Orientation, Role, Toggled, accesskit::Node};
        let mut app = gpui::TestAppContext::single();
        let cx = app.add_empty_window();
        let group = cx.update(|_, cx| {
            radio_group::new("frequency")
                .aria_label("Email frequency")
                .horizontal()
                .items([
                    ControlGroupItem::new("daily").label(Label::new("Daily").description("Every morning")),
                    ControlGroupItem::new("weekly").aria_label("Weekly"),
                ])
                .selected("weekly")
                .spawn(cx)
                .read(cx)
                .inner_group()
        });
        for (layout, orientation) in [
            (RadioGroupLayout::Horizontal, Orientation::Horizontal),
            (RadioGroupLayout::Vertical, Orientation::Vertical),
        ] {
            cx.update(|window, app| {
                group.update(app, |group, cx| {
                    if layout == RadioGroupLayout::Vertical {
                        group.set_layout(layout, cx);
                    }
                    assert_eq!(group.layout(), layout);
                    let model = group.render_model(window, cx);
                    let root = (group.model.template)(&model, group.template_handlers(cx), window, cx);
                    let root = group.group_accessibility(root, cx);
                    assert_eq!(root.a11y_role(), Some(Role::RadioGroup));
                    let mut parent = Node::new(Role::RadioGroup);
                    root.write_a11y_info(&mut parent);
                    assert_eq!(parent.orientation(), Some(orientation));
                    assert_eq!(parent.label(), Some("Email frequency"));
                    assert_eq!(parent.size_of_set(), Some(2));
                    for (index, name, description, checked) in
                        [(0, "Daily", Some("Every morning"), Toggled::False), (1, "Weekly", None, Toggled::True)]
                    {
                        let row = render_radio_button_option(
                            &model.items[index],
                            None,
                            &default_radio_button_template(),
                            &RadioGroupGeometry::sdk(),
                            window,
                            cx,
                        );
                        assert_eq!(row.a11y_role(), Some(Role::RadioButton));
                        let mut node = Node::new(Role::RadioButton);
                        row.write_a11y_info(&mut node);
                        assert_eq!(node.label(), Some(name));
                        assert_eq!(node.description(), description);
                        assert_eq!(node.toggled(), Some(checked));
                        assert_eq!(node.position_in_set(), Some(index));
                    }
                })
            });
        }
    }

    #[test]
    fn resolved_names_and_descriptions_follow_the_locale_without_exposing_ids() {
        use crate::infra::label::{Label, UiText};
        use crate::controls::control_group::template::item_accessibility;
        use gpui::{Element, Role, Toggled, accesskit::Node, div, prelude::*};
        let mut app = gpui::TestAppContext::single();
        let arabic = std::rc::Rc::new(std::cell::Cell::new(false));
        let text = |en: &'static str, ar: &'static str| {
            let arabic = arabic.clone();
            UiText::localized(move |_| if arabic.get() { ar } else { en }.into())
        };
        let (group, cx) = app.add_window_view(|_, cx| {
            ControlGroupControl::from_builder(
                ControlGroupControl::new("private-group")
                    .horizontal()
                    .aria_label(text("Alignment", "محاذاة"))
                    .items([
                        ControlGroupItem::new("a")
                            .label(Label::new(text("Left", "يسار")).description(text("Align left", "إلى اليسار"))),
                        ControlGroupItem::new("b").aria_label(text("Right", "يمين")),
                        ControlGroupItem::new("private-id"),
                    ])
                    .selected("a"),
                cx,
            )
        });
        for (rtl, name, title, description, icon) in
            [(false, "Alignment", "Left", "Align left", "Right"), (true, "محاذاة", "يسار", "إلى اليسار", "يمين")]
        {
            arabic.set(rtl);
            cx.update(|window, app| {
                group.update(app, |group, cx| {
                    let model = group.render_model(window, cx);
                    let root = group.group_accessibility(div().id("group"), cx);
                    assert_eq!(root.a11y_role(), Some(Role::Group));
                    let mut parent = Node::new(Role::Group);
                    root.write_a11y_info(&mut parent);
                    assert_eq!(parent.label(), Some(name));
                    assert_eq!(parent.orientation(), Some(gpui::Orientation::Horizontal));
                    assert_eq!(parent.size_of_set(), Some(3));
                    let node = |index: usize| {
                        let row = item_accessibility(div().id("item"), &model.items[index], Role::Button, cx);
                        assert_eq!(row.a11y_role(), Some(Role::Button));
                        let mut node = Node::new(Role::Button);
                        row.write_a11y_info(&mut node);
                        assert_eq!(node.position_in_set(), Some(index));
                        node
                    };
                    assert_eq!(node(0).label(), Some(title));
                    assert_eq!(node(0).description(), Some(description));
                    assert_eq!(node(0).toggled(), Some(Toggled::True));
                    assert_eq!(node(1).label(), Some(icon));
                    assert_eq!(node(1).toggled(), Some(Toggled::False));
                    assert_eq!(node(2).label(), None);
                    let custom = div().id("custom").role(Role::RadioButton).aria_label("Custom");
                    let custom = item_accessibility(custom, &model.items[0], Role::Button, cx);
                    assert_eq!(custom.a11y_role(), Some(Role::RadioButton));
                    let mut node = Node::new(Role::RadioButton);
                    custom.write_a11y_info(&mut node);
                    assert_eq!(node.label(), Some("Custom"));
                })
            });
        }
    }

    /// A state override changes the mapped item's drawn state and selection only (#397).
    #[test]
    fn a_state_override_maps_one_items_drawn_state() {
        let mut app = gpui::TestAppContext::single();
        let (group, cx) = app.add_window_view(|_, cx| {
            ControlGroupControl::from_builder(
                ControlGroupControl::new("override-group")
                    .items([ControlGroupItem::new("a"), ControlGroupItem::new("b")])
                    .selected_ids(["b"]),
                cx,
            )
        });
        cx.run_until_parked();
        cx.update(|window, app| {
            group.update(app, |group, cx| {
                group.set_item_state_override(
                    Some(std::sync::Arc::new(|id: &SharedString, state: CompositeItemState| CompositeItemState {
                        pressed: id.as_ref() == "a",
                        selected: id.as_ref() == "a",
                        ..state
                    })),
                    cx,
                );
                let model = group.render_model(window, cx);
                let (a, b) = (&model.items[0], &model.items[1]);
                assert!(a.state.pressed && a.selected && a.state.selected, "a drawn pressed and selected");
                assert!(!b.selected, "b drawn unselected");
                assert_eq!(model.selected_ids, [SharedString::from("b")], "the real selection is b");
            });
        });
    }
}

#[cfg(test)]
mod disabled_group_tests {
    use std::sync::{Arc, Mutex};

    use crate::controls::control_group::{
        ControlGroupControl, ControlGroupItem, ControlGroupItemRenderModel, make_control_group_item_template,
    };
    use gpui::{div, prelude::*};

    /// A disabled group draws every item disabled; enabling it again leaves an item disabled on its own (#409).
    #[test]
    fn a_disabled_group_disables_every_item_and_keeps_each_items_own() {
        let drawn: Arc<Mutex<[bool; 2]>> = Arc::default();
        let seen = drawn.clone();
        let mut app = gpui::TestAppContext::single();
        let (group, cx) = app.add_window_view(|_, cx| {
            let template = make_control_group_item_template(
                move |item: &ControlGroupItemRenderModel<'_, ControlGroupItem>, _, _| {
                    seen.lock().unwrap()[item.index] = item.state.disabled;
                    div().into_any_element()
                },
            );
            ControlGroupControl::from_builder(
                ControlGroupControl::new("disabled-group")
                    .items([ControlGroupItem::new("a"), ControlGroupItem::new("b").enabled(false)])
                    .item_template(template),
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(*drawn.lock().unwrap(), [false, true]);
        for (enabled, expected) in [(false, [true, true]), (true, [false, true])] {
            group.update(cx, |group, cx| group.set_enabled(enabled, cx));
            cx.run_until_parked();
            group.update(cx, |group, cx| {
                use crate::controls::control_group::ControlGroupItemHandlerExt;
                use gpui::Element;
                for (handlers, disabled) in group.template_handlers(cx).into_item_handlers().zip(expected) {
                    let row = div().id("item").control_group_item_bindings(handlers, !disabled);
                    let mut node = gpui::accesskit::Node::new(gpui::Role::Button);
                    row.write_a11y_info(&mut node);
                    assert_eq!(node.supports_action(gpui::AccessibleAction::Click), !disabled);
                    assert_eq!(node.supports_action(gpui::AccessibleAction::ShowContextMenu), !disabled);
                }
            });
            assert_eq!(*drawn.lock().unwrap(), expected, "group enabled: {enabled}");
        }
    }
}
