//! Dispatch real popup row clicks, including disabled rows and filtered source indices.
use super::*;
use std::{cell::RefCell, rc::Rc};
use gpui::{Focusable, TestAppContext, div, prelude::*};
use super::super::behavior::SelectionItem;

#[test]
fn disabled_rows_preserve_click_targets_after_filtering() {
    for query in ["", "Match"] {
        for (target, selector_id) in [("a", "option-a"), ("c", "option-c")] {
            let mut app = TestAppContext::single();
            let (selector, cx) = app.add_window_view(|window, cx| {
                window.activate_window();
                let builder = ComboBoxBuilder::new(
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
                .with_item_template(|model, _| {
                    let id = model.item.id.clone();
                    div()
                        .id(id.clone())
                        .debug_selector(move || format!("option-{id}"))
                        .w_full()
                        .h(px(24.0))
                        .child(model.item.label.clone())
                });
                ComboBoxControl::from_builder(builder, cx)
            });
            cx.run_until_parked();
            cx.update(|window, app| {
                selector.read(app).textfield.read(app).focus_handle(app).focus(window, app);
            });
            selector.update(cx, |selector, cx| selector.open_popup_with_all_items(cx));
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
                assert!(selector.textfield.read(app).focus_handle(app).is_focused(window));
            });

            let events = Rc::new(RefCell::new(Vec::new()));
            let capture = events.clone();
            let _subscription = cx.update(|_, app| {
                app.subscribe(&selector, move |_, event: &ComboBoxEvent, _| {
                    capture.borrow_mut().push(match event {
                        ComboBoxEvent::Select { item_id, label } => format!("select:{item_id}:{label}"),
                        ComboBoxEvent::Complete { .. } => "complete".into(),
                        ComboBoxEvent::Clear => "clear".into(),
                        ComboBoxEvent::OpenChanged { open } => format!("open:{open}"),
                        ComboBoxEvent::Dismiss => "dismiss".into(),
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
                    assert_eq!(selector.read(app).committed_selection, None);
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
                assert!(selector.textfield.read(app).focus_handle(app).is_focused(window));
            });
            let label = if target == "a" { "Match A" } else { "Match C" };
            assert_eq!(*events.borrow(), ["open:false".to_string(), format!("select:{target}:{label}")]);
        }
    }
}

#[test]
fn no_matches_keeps_the_query_open_and_blur_restores_the_commit() {
    let mut app = TestAppContext::single();
    let (combo, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        ComboBoxControl::from_builder(
            ComboBoxBuilder::new("filter", [SelectionItem::new("a", "Alpha"), SelectionItem::new("b", "Beta")])
                .motion_enabled(false),
            cx,
        )
    });
    cx.run_until_parked();
    cx.update(|window, app| combo.read(app).textfield.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    combo.update(cx, |control, cx| control.select_item(1, false, cx));
    cx.run_until_parked();
    cx.simulate_input("x");
    cx.run_until_parked();
    cx.update(|window, app| {
        let control = combo.read(app);
        assert!(control.behavior.state.open);
        assert!(control.behavior.state.filtered.is_empty());
        assert_eq!(control.committed_selection, Some(1));
        assert_eq!(control.textfield.read(app).value(), "Betax");
        window.blur(app);
    });
    cx.run_until_parked();
    cx.update(|_, app| assert_eq!(combo.read(app).textfield.read(app).value(), "Beta"));
}

#[test]
fn locale_changes_replace_only_committed_titles_and_never_commit_an_edit() {
    use crate::infra::label::{Label, UiText};

    struct Language(bool);
    impl gpui::Global for Language {}
    let mut app = TestAppContext::single();
    let (combo, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        cx.set_global(Language(false));
        let text = |en: &'static str, ar: &'static str| {
            UiText::localized(move |cx| {
                if cx.global::<Language>().0 {
                    ar.into()
                } else {
                    en.into()
                }
            })
        };
        let builder = ComboBoxBuilder::from_selector_items(
            "localized",
            [
                SelectorItem::new("a").label(text("Alpha", "ألفا")).selected(true),
                SelectorItem::new("b").label(Label::new(text("Beta", "بيتا")).description("Details")),
            ],
        )
        .placeholder(text("Choose", "اختر"))
        .motion_enabled(false);
        ComboBoxControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    let language = |arabic, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, app| {
            app.set_global(Language(arabic));
            app.refresh_windows();
        });
        cx.run_until_parked();
    };
    language(true, cx);
    cx.update(|window, app| {
        let control = combo.read(app);
        assert_eq!(control.placeholder.as_ref(), "اختر");
        let field = control.textfield.read(app);
        assert_eq!(field.value(), "ألفا");
        field.focus_handle(app).focus(window, app);
    });
    cx.run_until_parked();
    language(false, cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Beta");
    cx.run_until_parked();
    language(true, cx);
    cx.update(|window, app| {
        let control = combo.read(app);
        assert!(control.behavior.state.open);
        assert!(control.behavior.state.filtered.is_empty());
        assert_eq!(control.textfield.read(app).value(), "Beta");
        assert_eq!(control.selected_id().unwrap().as_ref(), "a");
        window.blur(app);
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let control = combo.read(app);
        assert_eq!(control.textfield.read(app).value(), "ألفا");
        assert_eq!(control.selected_id().unwrap().as_ref(), "a");
    });
}

#[test]
fn blur_preserves_an_explicit_empty_label_until_the_input_changes() {
    let mut app = TestAppContext::single();
    let (selector, cx) = app.add_window_view(|_, cx| {
        let builder =
            ComboBoxBuilder::new("empty", [SelectionItem::new("other", "Other"), SelectionItem::new("blank", "")])
                .placeholder("Choose");
        ComboBoxControl::from_builder(builder, cx)
    });
    selector.update(cx, |selector, cx| {
        selector.handle_text_selection_event(TextSelectionEvent::FocusEnter, cx);
        selector.select_item(1, false, cx);
        selector.handle_text_selection_event(TextSelectionEvent::FocusLeave, cx);
        assert_eq!(selector.committed_selection, Some(1));
        assert!(selector.behavior.state.query.is_empty());

        selector.handle_text_selection_event(TextSelectionEvent::FocusEnter, cx);
        selector.open_popup_with_all_items(cx);
        assert!(selector.behavior.state.open);
        selector.handle_text_selection_event(TextSelectionEvent::FocusLeave, cx);
        assert_eq!(selector.committed_selection, Some(1));

        selector.handle_text_selection_event(TextSelectionEvent::FocusEnter, cx);
        for value in ["O", ""] {
            selector.handle_text_selection_event(TextSelectionEvent::Change { value: value.into() }, cx);
        }
        selector.handle_text_selection_event(TextSelectionEvent::FocusLeave, cx);
        assert_eq!(selector.committed_selection, None);
    });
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

/// `set_textfield_template` reaches the field the live combobox draws, not only its model (#397).
#[test]
fn set_textfield_template_draws_the_hosted_field_with_it() {
    let mut app = TestAppContext::single();
    let (combobox, cx) = app.add_window_view(|_, cx| {
        let builder = ComboBoxBuilder::new("themed", [SelectionItem::new("a", "A")]).motion_enabled(false);
        ComboBoxControl::from_builder(builder, cx)
    });
    cx.run_until_parked();
    let drawn = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let template = std::sync::Arc::new(RecordingTextField(drawn.clone()));
    combobox.update(cx, |combobox, cx| combobox.set_textfield_template(template, cx));
    cx.run_until_parked();
    assert!(drawn.load(std::sync::atomic::Ordering::SeqCst) > 0, "the field is drawn with the new template");
}
