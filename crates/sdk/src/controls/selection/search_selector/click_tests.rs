//! Dispatch real popup row clicks, including disabled rows and filtered source indices.
use super::*;
use std::{cell::RefCell, rc::Rc};
use gpui::{Focusable, TestAppContext, div, prelude::*};
use super::super::behavior::SelectionItem;

#[test]
fn accessible_trigger_and_search_keep_separate_names_values_and_focus() {
    use crate::infra::popup_placement::{LayoutDirection, set_layout_direction};
    use gpui::{Element, Role, accesskit::Node};

    let localized = |en: &'static str, ar: &'static str| {
        UiText::localized(move |cx| {
            if ReadingDirection::of(cx) == LayoutDirection::RightToLeft {
                ar.into()
            } else {
                en.into()
            }
        })
    };
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let builder =
            SearchSelectorBuilder::new("private", [SelectionItem::new("b", "Beta"), SelectionItem::new("a", "Alpha")])
                .aria_label(localized("Quality", "الجودة"))
                .placeholder("Choose")
                .search_aria_label(localized("Search", "بحث"))
                .search_placeholder(localized("Type to filter", "اكتب للتصفية"))
                .selected_id("b")
                .motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.update(|window, app| selector.update(app, |control, cx| control.accessible_action(Action::Expand, window, cx)));
    cx.run_until_parked();
    cx.simulate_input("Al");
    cx.run_until_parked();

    for (direction, name, search, hint) in [
        (LayoutDirection::LeftToRight, "Quality", "Search", "Type to filter"),
        (LayoutDirection::RightToLeft, "الجودة", "بحث", "اكتب للتصفية"),
    ] {
        cx.update(|_, cx| set_layout_direction(direction, cx));
        cx.run_until_parked();
        cx.update(|window, app| {
            selector.update(app, |control, cx| {
                let root = control.trigger_root(window, cx);
                assert_eq!(root.a11y_role(), Some(Role::ComboBox));
                let mut trigger = Node::new(Role::ComboBox);
                root.write_a11y_info(&mut trigger);
                assert_eq!(trigger.label(), Some(name));
                assert_eq!(trigger.value(), Some("Beta"));
                assert_eq!(trigger.is_expanded(), Some(true));
                assert!(trigger.supports_action(Action::Collapse));
                control.popup_search_textfield.update(cx, |field, cx| {
                    assert!(field.focus_handle(cx).is_focused(window));
                    let input = field.accessible_node(cx);
                    assert_eq!(input.label(), Some(search));
                    assert_eq!(input.placeholder(), Some(hint));
                    assert_eq!(input.value(), Some("Al"));
                });
            })
        });
    }
    cx.update(|window, app| {
        selector.update(app, |control, cx| {
            // A delayed action on Beta must not activate Alpha at the same filtered position.
            control.handle_item_click(&"b".into(), window, cx);
            assert!(control.behavior.state.open);
            control.accessible_action(Action::Collapse, window, cx);
            assert!(control.focus_handle(cx).is_focused(window));
            assert_eq!(control.selected_id().unwrap().as_ref(), "b");
        })
    });
}

#[test]
fn enter_and_space_open_the_search_field_and_escape_restores_focus() {
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let builder = SearchSelectorBuilder::new("keys", [SelectionItem::new("a", "Alpha")]).motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.update(|window, app| selector.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    for key in ["enter", "space"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        cx.update(|window, app| {
            let control = selector.read(app);
            assert!(control.behavior.state.open, "{key}");
            let field = control.popup_search_textfield.read(app);
            assert!(field.focus_handle(app).is_focused(window));
            assert_eq!(field.value(), "");
            assert!(control.selected_id().is_none());
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, app| assert!(selector.read(app).focus_handle(app).is_focused(window)));
    }
}

#[test]
fn filtered_navigation_skips_disabled_edges_and_page_targets() {
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let items = std::iter::once(SelectionItem::new("other", "Other"))
            .chain((0..7).map(|i| SelectionItem::new(i.to_string(), format!("Match {i}")).enabled(i == 1 || i == 5)));
        let builder = SearchSelectorBuilder::new("navigation", items)
            .max_visible_rows(2)
            .min_visible_rows(1)
            .selected_id("other")
            .motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    cx.simulate_click(gpui::point(px(25.), px(15.)), Default::default());
    cx.run_until_parked();
    cx.simulate_input("Match");
    cx.run_until_parked();
    for (key, target) in [("end", "5"), ("home", "1"), ("pagedown", "5"), ("pageup", "1"), ("end", "5")] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        cx.update(|_, app| {
            let control = selector.read(app);
            assert_eq!(control.behavior.highlighted_id(&control.model.items).as_deref(), Some(target), "{key}");
            assert_eq!(control.selected_id().unwrap().as_ref(), "other");
        });
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, app| assert_eq!(selector.read(app).selected_id().unwrap().as_ref(), "5"));
}

#[test]
fn empty_results_keep_the_popup_query_and_committed_selection() {
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let builder =
            SearchSelectorBuilder::new("filter", [SelectionItem::new("a", "Alpha"), SelectionItem::new("b", "Beta")])
                .selected_id("b")
                .no_matches_text("Nothing found")
                .motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    cx.simulate_click(gpui::point(px(25.), px(15.)), Default::default());
    cx.run_until_parked();
    cx.simulate_input("ax");
    cx.run_until_parked();
    for (key, expected) in [("", "ax"), ("enter", "ax"), ("backspace", "a"), ("backspace", "")] {
        if !key.is_empty() {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.update(|window, app| {
            let control = selector.read(app);
            assert!(control.behavior.state.open);
            assert_eq!(control.selected_id().unwrap().as_ref(), "b");
            let field = control.popup_search_textfield.read(app);
            assert!(field.focus_handle(app).is_focused(window));
            assert_eq!(field.value(), expected);
            assert_eq!(control.behavior.state.query.as_ref(), expected);
        });
    }
    cx.update(|_, app| assert_eq!(selector.read(app).behavior.state.filtered, [0, 1]));
}

#[test]
fn localized_items_keep_identity_and_recompute_filtered_source_indices() {
    use crate::controls::selector::SelectorItem;
    use crate::infra::label::Label;

    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let builder = SearchSelectorBuilder::from_selector_items(
            "filter",
            [
                SelectorItem::new("a").label("École").selected(true),
                SelectorItem::new("b").label(Label::new("Beta").description("École")),
            ],
        )
        .motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    cx.simulate_click(gpui::point(px(25.), px(15.)), Default::default());
    cx.run_until_parked();
    cx.simulate_input("e\u{301}cole");
    cx.run_until_parked();
    selector.update(cx, |control, cx| {
        assert_eq!(control.behavior.state.filtered, [0]);
        control.set_selector_items([SelectorItem::new("b").label("Beta"), SelectorItem::new("a").label("École")], cx);
        assert_eq!(control.behavior.state.filtered, [1]);
        assert_eq!(control.selected_id().unwrap().as_ref(), "a");
        assert_eq!(control.popup_search_textfield.read(cx).value(), "e\u{301}cole");
    });
}

#[test]
fn disabled_rows_preserve_click_targets_after_filtering() {
    for query in ["", "Match"] {
        for (target, selector_id) in [("a", "option-a"), ("c", "option-c")] {
            let mut app = TestAppContext::single();
            let (selector, cx) = app.add_window_view(|window, cx| {
                window.activate_window();
                let builder = SearchSelectorBuilder::new(
                    "row-clicks",
                    [
                        SelectionItem::new("other", "Other").enabled(false),
                        SelectionItem::new("a", "Match A"),
                        SelectionItem::new("b", "Match B").enabled(false),
                        SelectionItem::new("d", "Match D").enabled(false),
                        SelectionItem::new("c", "Match C"),
                    ],
                )
                .motion_enabled(false)
                .selected_id("c")
                .with_item_template(|model, _| {
                    assert_eq!(model.selected, model.item.id.as_ref() == "c");
                    let id = model.item.id.clone();
                    div()
                        .id(id.clone())
                        .debug_selector(move || format!("option-{id}"))
                        .w_full()
                        .h(px(24.0))
                        .child(model.item.label.clone())
                });
                SearchSelectorControl::from_builder(builder, cx)
            });
            cx.run_until_parked();
            cx.simulate_click(gpui::point(px(25.0), px(15.0)), Default::default());
            cx.run_until_parked();
            if !query.is_empty() {
                cx.simulate_input(query);
                cx.run_until_parked();
            }
            cx.update(|window, app| {
                let selector = selector.read(app);
                assert!(selector.behavior.state.open);
                assert_eq!(
                    selector.behavior.state.filtered,
                    if query.is_empty() {
                        vec![0, 1, 2, 3, 4]
                    } else {
                        vec![1, 2, 3, 4]
                    }
                );
                assert!(selector.popup_search_textfield.read(app).focus_handle(app).is_focused(window));
            });

            let events = Rc::new(RefCell::new(Vec::new()));
            let capture = events.clone();
            let _subscription = cx.update(|_, app| {
                app.subscribe(&selector, move |_, event: &SearchSelectorEvent, _| {
                    capture.borrow_mut().push(match event {
                        SearchSelectorEvent::Select { item_id, label } => format!("select:{item_id}:{label}"),
                        SearchSelectorEvent::Complete { .. } => "complete".into(),
                        SearchSelectorEvent::Clear => "clear".into(),
                        SearchSelectorEvent::OpenChanged { open } => format!("open:{open}"),
                        SearchSelectorEvent::Dismiss => "dismiss".into(),
                        _ => return,
                    });
                })
            });
            for disabled in ["option-b", "option-d"] {
                let bounds = cx.debug_bounds(disabled).unwrap();
                cx.simulate_click(bounds.center(), Default::default());
                cx.run_until_parked();
                cx.update(|_, app| {
                    assert!(selector.read(app).behavior.state.open);
                    assert_eq!(selector.read(app).selected_id().map(|id| id.as_ref()), Some("c"));
                });
                assert!(events.borrow().is_empty());
            }
            let bounds = cx.debug_bounds(selector_id).unwrap();
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
            cx.update(|window, app| {
                let selector = selector.read(app);
                assert!(!selector.behavior.state.open, "{query:?}, target={target}");
                let selected = selector.committed_selection.unwrap();
                assert_eq!(selector.model.items[selected].id.as_ref(), target);
                assert!(selector.interaction.focus_handle().is_focused(window));
            });
            let label = if target == "a" { "Match A" } else { "Match C" };
            assert_eq!(*events.borrow(), ["open:false".to_string(), format!("select:{target}:{label}")]);
        }
    }
}

/// A selector theme that counts the trigger styles it supplies, around the SDK's.
struct RecordingSelectorTheme(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl crate::controls::selector::SelectorTheme for RecordingSelectorTheme {
    fn style(&self) -> crate::style::StyleBinding {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        crate::controls::selector::default_selector_theme().style()
    }

    fn metrics(&self) -> crate::theme::MetricTokens {
        crate::controls::selector::default_selector_theme().metrics()
    }
}

/// A text-field template that counts the frames it draws, around the SDK's.
struct RecordingTextField(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl crate::controls::textfield::TextFieldTemplate for RecordingTextField {
    fn render(
        &self,
        model: &crate::controls::textfield::TextFieldRenderModel<'_>,
        handlers: crate::controls::textfield::TextFieldTemplateHandlers,
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) -> gpui::Stateful<gpui::Div> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        crate::controls::textfield::default_textfield_template().render(model, handlers, window, cx)
    }
}

/// `set_selector_theme` reaches the trigger the live search selector draws, and `set_textfield_template` the
/// popup's search field once it opens (#397).
#[test]
fn theme_setters_reach_the_drawn_trigger_and_search_field() {
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let builder = SearchSelectorBuilder::new("themed", [SelectionItem::new("a", "A")]).motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    let (trigger, field) = (
        std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    );
    let (theme, template) = (
        std::sync::Arc::new(RecordingSelectorTheme(trigger.clone())),
        std::sync::Arc::new(RecordingTextField(field.clone())),
    );
    selector.update(cx, |selector, cx| {
        selector.set_selector_theme(theme, cx);
        selector.set_textfield_template(template, cx);
    });
    cx.run_until_parked();
    assert!(trigger.load(std::sync::atomic::Ordering::SeqCst) > 0, "the trigger is drawn with the new theme");
    selector.update(cx, |selector, cx| selector.open_popup_with_all_items(cx));
    cx.run_until_parked();
    assert!(
        field.load(std::sync::atomic::Ordering::SeqCst) > 0,
        "the open popup's search field uses the new template"
    );
}

/// The trigger draws its focus ring when focused, like the selector's; it never did before (#397).
#[test]
fn the_trigger_draws_a_focus_ring_when_focused() {
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let builder = SearchSelectorBuilder::new("focus-ring", [SelectionItem::new("a", "A")]).motion_enabled(false);
        SearchSelectorControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    let ring = {
        use crate::style::PartRead as _;
        let visual = crate::controls::selector::SelectorVisualState {
            interaction: crate::theme::InteractionState { focused: true, ..Default::default() },
            ..Default::default()
        };
        crate::controls::selector::resolve_selector_trigger(
            &crate::controls::selector::default_selector_theme().style(),
            crate::controls::selector::SelectorTriggerStyle::default(),
            visual,
            1.0,
        )
        .root()
        .color("focus_border")
    };
    assert!(ring.a > 0.0, "the SDK selector theme has a focus ring color");
    let ring_painted = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, _| window.painted_quads().iter().any(|quad| quad.border_color == ring))
    };
    assert!(!ring_painted(cx), "no ring before focus");
    cx.update(|window, app| selector.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    // One focus-ring rule (#433): focus after pointer input draws none, keyboard input draws it.
    assert!(!ring_painted(cx), "no ring for pointer focus");
    cx.simulate_keystrokes("shift");
    cx.run_until_parked();
    assert!(ring_painted(cx), "a ring once focused from the keyboard");
}
