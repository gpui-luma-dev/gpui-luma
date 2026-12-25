use super::*;
use crate::controls::text::field::AreaPlacement;
use crate::infra::popup_placement::LayoutDirection;
use gpui::{Element, EntityInputHandler, InteractiveElement, Role, TestAppContext, accesskit::Node, div, point};

#[test]
fn live_template_and_accessible_input_resolve_the_same_prompt() {
    let mut app = TestAppContext::single();
    let (editor, cx) = app.add_window_view(|_, cx| {
        TextArea::from_builder(
            TextAreaBuilder::new("internal")
                .placeholder(UiText::localized(|cx| {
                    if crate::infra::label::ReadingDirection::of(cx) == LayoutDirection::RightToLeft {
                        "اكتب".into()
                    } else {
                        "Write".into()
                    }
                }))
                .aria_label(UiText::localized(|_| "ملاحظات".into()))
                .value("One\r\nاثنان")
                .with_template_modifier(|root, model| {
                    let hint = model.placeholder.clone();
                    root.debug_selector(move || hint.to_string())
                }),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("Write").is_some());
    cx.update(|_, cx| {
        cx.set_global(LayoutDirection::RightToLeft);
        cx.refresh_windows();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("اكتب").is_some());
    editor.update(cx, |area, cx| {
        let root = area.accessible(div().id("test"), &area.model.placeholder.resolve(cx), cx);
        assert_eq!(root.a11y_role(), Some(Role::MultilineTextInput));
        let mut node = Node::new(Role::MultilineTextInput);
        root.write_a11y_info(&mut node);
        assert_eq!(
            (node.label(), node.placeholder(), node.value()),
            (Some("ملاحظات"), Some("اكتب"), Some("One\nاثنان"))
        );
        assert_eq!(area.change_count(), 0);
    });
}

#[test]
fn scrollbar_and_resize_corner_can_be_pinned_independently() {
    use crate::style::lss::{InlinePosition, Overrides, PartId, Prop};
    let theme = crate::controls::textarea::default_textarea_theme();
    for (direction, left) in [(LayoutDirection::LeftToRight, false), (LayoutDirection::RightToLeft, true)] {
        let state = TextAreaState { reading_direction: direction, ..Default::default() };
        let fixed = if left {
            InlinePosition::Right
        } else {
            InlinePosition::Left
        };
        for (pin, bar_left, grip_left) in [
            (None, left, left),
            (Some("scrollbar_position"), !left, left),
            (Some("resize_handle_position"), left, !left),
        ] {
            let overrides =
                pin.map_or_else(Overrides::new, |name| Overrides::new().set(PartId::ROOT, Prop::new(name), fixed));
            let style = super::super::values::resolve_area(&theme, state, true, &overrides);
            let placement = AreaPlacement::read(&style);
            assert_eq!((placement.bar_left, placement.grip_left), (bar_left, grip_left));
        }
    }
}

#[test]
fn mixed_paragraphs_share_geometry_for_arrows_ime_hits_and_scroll() {
    let mut app = TestAppContext::single();
    app.update(|cx| {
        crate::init(cx).unwrap();
        cx.set_global(LayoutDirection::RightToLeft);
    });
    let (editor, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(
            TextAreaBuilder::new("mixed-area")
                .full_width(true)
                .rows(3)
                .value("abc\nאבג Luma\n\nlast\none\ntwo\nthree"),
            cx,
        )
    });
    cx.update(|window, cx| editor.read(cx).focus_handle(cx).focus(window, cx));
    cx.run_until_parked();
    cx.update(|window, cx| {
        editor.update(cx, |area, cx| {
            let viewport = area.geometry().unwrap().viewport;
            let mut caret = |i| area.bounds_for_range(i..i, viewport, window, cx).unwrap();
            let latin = caret(0);
            let hebrew = caret(4);
            let next = caret(5);
            let empty = caret(13);
            assert!(latin.left() < viewport.center().x && hebrew.left() > viewport.center().x);
            assert!(empty.left() > viewport.center().x && empty.top() > hebrew.top());
            // The test text system keeps glyphs in logical order: the right-to-left paragraph starts at
            // the right edge and advances rightward. Native shapers reorder within the line.
            assert!(next.left() > hebrew.left());
            assert_eq!(area.character_index_for_point(point(next.left(), next.center().y), window, cx), Some(5));
            area.set_selected_text_range(4..4, window, cx);
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| editor.read(cx).state.cursor), 5);
    cx.simulate_keystrokes("shift-left");
    cx.run_until_parked();
    cx.update(|window, cx| {
        editor.update(cx, |area, cx| {
            let selection = area.selected_text_range(false, window, cx).unwrap();
            assert!(selection.reversed);
            assert_eq!(selection.range, 4..5);
            area.replace_and_mark_text_in_range(None, "🙂\nج", Some(0..0), window, cx);
            assert_eq!(area.marked_text_range(window, cx), Some(4..8));
            assert_eq!(area.selected_text_range(false, window, cx).unwrap().range, 4..4);
            area.replace_text_in_range(None, "e\u{301}", window, cx);
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    assert!(cx.update(|_, cx| editor.read(cx).value().starts_with("abc\nבג")));
    for (index, bottom) in [(1000, true), (0, false)] {
        cx.update(|window, cx| editor.update(cx, |area, cx| area.set_selected_text_range(index..index, window, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let area = editor.read(cx);
            assert_eq!(area.vertical_scroll > px(0.), bottom);
            let geometry = area.geometry().unwrap();
            let caret = geometry.layout.caret_bounds(area.positions().1).unwrap();
            assert!(
                caret.top() >= area.vertical_scroll
                    && caret.bottom() <= area.vertical_scroll + geometry.viewport.size.height + px(0.5)
            );
        });
    }
}

#[test]
fn home_and_end_preserve_the_clicked_wrapped_rtl_row() {
    use gpui::Styled;
    let mut app = TestAppContext::single();
    app.update(|cx| crate::init(cx).unwrap());
    let text = "مرحبا بكم في Luma ".repeat(15);
    let (editor, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(
            TextAreaBuilder::new("wrap")
                .rows(3)
                .value(text.clone())
                .with_template_modifier(|root, _| root.w(px(165.))),
            cx,
        )
    });
    cx.run_until_parked();
    let row = cx.update(|_, cx| {
        let geometry = editor.read(cx).geometry().unwrap();
        let first = geometry.layout.caret_bounds(crate::controls::text::paragraph::at(0)).unwrap();
        point(geometry.viewport.center().x, geometry.origin.y + first.bottom() + first.size.height / 2.)
    });
    cx.simulate_click(row, gpui::Modifiers::default());
    cx.run_until_parked();
    let read = |area: &TextArea| {
        let caret = area.positions().1;
        let layout = &area.geometry().unwrap().layout;
        (caret.byte_index, layout.caret_bounds(caret).unwrap().center().y)
    };
    let (_, clicked) = cx.update(|_, cx| read(editor.read(cx)));
    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    let (start, home) = cx.update(|_, cx| read(editor.read(cx)));
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    let (end, last) = cx.update(|_, cx| read(editor.read(cx)));
    assert_eq!((home, last), (clicked, clicked));
    assert!(start > 0 && start < end && end < text.len());
}
