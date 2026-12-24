//! Headless tests on an application whose text system is Parley, as in the lab's
//! `--native-text-backend=parley` process. With `PARLEY_FIELD_TEXT_SYSTEM=native`
//! the fixture uses GPUI's headless native text system instead, whose
//! paragraphs are left-to-right only (xgpui#325 A4); tests of bidirectional
//! behavior then skip those checks.
use super::*;
use gpui::{Hsla, size, Entity, InputHandler, Modifiers, TestAppContext, TestDispatcher, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

/// Window and field width. The field is also the window's root view, so both
/// frames must lay it out at the same width.
const WIDTH: f32 = 240.0;

pub(super) struct Fixture {
    pub(super) field: Entity<ParleyTextField>,
    pub(super) visual: VisualTestContext,
    pub(super) events: Rc<RefCell<Vec<ParleyTextFieldEvent>>>,
    /// `cmd` on macOS hosts, `ctrl` elsewhere: the field's secondary modifier.
    pub(super) secondary: &'static str,
}

impl Fixture {
    pub(super) fn new(value: &str) -> Self {
        Self::build(value, None)
    }

    /// A text area showing `rows` lines.
    pub(super) fn area(value: &str, rows: usize) -> Self {
        Self::build(value, Some(rows))
    }

    pub(super) fn build(value: &str, rows: Option<usize>) -> Self {
        Self::with(value, move |builder| match rows {
            Some(rows) => builder.rows(rows),
            None => builder,
        })
    }

    /// A field with builder options applied on top of the standard ones.
    pub(super) fn with(
        value: &str,
        configure: impl FnOnce(ParleyTextFieldBuilder) -> ParleyTextFieldBuilder + 'static,
    ) -> Self {
        let mut cx = if native_text_system() {
            TestAppContext::single()
        } else {
            let backend = test_backend::backend();
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend)
        };
        cx.update(|cx| crate::init(cx).unwrap());
        let secondary = if cx.update(|cx| cx.platform_info().is_mac()) {
            "cmd"
        } else {
            "ctrl"
        };
        let value = value.to_owned();
        let window = cx.open_window(size(px(WIDTH), px(200.0)), move |_, cx| {
            let builder = ParleyTextField::new("test-field").font(test_backend::font()).value(value);
            let builder = configure(builder);
            ParleyTextField::from_builder(builder, cx)
        });
        let field = window.root(&mut cx).unwrap();
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        cx.update(|cx| {
            // Hover comes and goes with the pointer and is checked on its own; the rest are the field's edits.
            cx.subscribe(&field, move |_, event: &ParleyTextFieldEvent, _| {
                if !matches!(event, ParleyTextFieldEvent::HoverChanged { .. }) {
                    sink.borrow_mut().push(event.clone());
                }
            })
            .detach()
        });
        let visual = VisualTestContext::from_window(window.into(), &cx);
        let mut fixture = Self { field, visual, events, secondary };
        fixture.focus();
        fixture
    }

    pub(super) fn draw(&mut self) {
        let field = self.field.clone();
        self.visual
            .draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(200.0)), move |_, _| div().w(px(WIDTH)).child(field));
    }

    pub(super) fn focus(&mut self) {
        let field = self.field.clone();
        self.visual.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
        self.draw();
        self.draw(); // Focus syncs during render; the second frame paints with it.
    }

    pub(super) fn keys(&mut self, keystrokes: &str) {
        for keystroke in keystrokes.split_whitespace() {
            self.visual.simulate_keystrokes(keystroke);
            self.draw(); // Visual movement uses the painted layout.
        }
    }

    /// The platform's shortcut for the start of the text.
    pub(super) fn text_start(&mut self) {
        self.keys(if self.secondary == "cmd" { "cmd-up" } else { "ctrl-home" });
    }

    /// The platform's shortcut for the end of the text.
    pub(super) fn text_end(&mut self) {
        self.keys(if self.secondary == "cmd" {
            "cmd-down"
        } else {
            "ctrl-end"
        });
    }

    /// Delete from the caret to its row's start. Only macOS has one key for it.
    pub(super) fn delete_to_row_start(&mut self) {
        self.keys(if self.secondary == "cmd" {
            "cmd-backspace"
        } else {
            "shift-home backspace"
        });
    }

    pub(super) fn read<R>(&mut self, f: impl FnOnce(&ParleyTextField) -> R) -> R {
        let field = self.field.clone();
        self.visual.update(|_, cx| f(field.read(cx)))
    }

    pub(super) fn value(&mut self) -> String {
        self.read(|field| field.value().to_owned())
    }

    pub(super) fn selection(&mut self) -> (usize, usize) {
        self.read(|field| (field.anchor.byte_index, field.caret.byte_index))
    }

    /// Whether the text system lays out bidirectional paragraphs. False on the
    /// native fallback, where right-to-left text lays out left to right.
    pub(super) fn supports_bidi(&mut self) -> bool {
        self.visual.update(|window, _| window.text_system().paragraph_support().supports_bidi())
    }

    pub(super) fn geometry(&mut self) -> Geometry {
        self.read(|field| field.geometry.clone().expect("painted geometry"))
    }

    /// Window position of the caret before `byte_index`.
    pub(super) fn point_at(&mut self, byte_index: usize) -> Point<Pixels> {
        let geometry = self.geometry();
        let caret = geometry.layout.caret_bounds(at(byte_index)).unwrap();
        geometry.origin + caret.center()
    }

    pub(super) fn handler(&mut self) -> ElementInputHandler<ParleyTextField> {
        ElementInputHandler::new(self.geometry().viewport, self.field.clone())
    }

    /// The text viewport and the control height the resolved look gives.
    pub(super) fn viewport_and_height(mut self) -> (Bounds<Pixels>, f32) {
        let viewport = self.geometry().viewport;
        let field = self.field.clone();
        let height = self.visual.update(|window, cx| field.read(cx).look(window).min_height);
        (viewport, height)
    }

    pub(super) fn mouse_down(&mut self, position: Point<Pixels>, click_count: usize) {
        self.visual.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        self.draw();
    }
}

#[test]
fn typing_and_ime_composition_use_utf16_offsets() {
    let mut f = Fixture::new("");
    f.visual.simulate_input("ab");
    f.draw();
    assert_eq!(f.value(), "ab");
    assert_eq!(f.selection(), (2, 2));

    let mut handler = f.handler();
    f.visual.update(|window, cx| {
        // 𝄞 is two UTF-16 units and four bytes; select the combining pair after it.
        handler.replace_and_mark_text_in_range(None, "𝄞e\u{301}", Some(2..4), window, cx);
        assert_eq!(handler.marked_text_range(window, cx), Some(2..6));
        assert_eq!(handler.selected_text_range(false, window, cx).unwrap().range, 4..6);
    });
    assert_eq!(f.value(), "ab𝄞e\u{301}");
    assert_eq!(f.selection(), (6, 9));
    f.draw();
    let mut handler = f.handler();
    f.visual.update(|window, cx| {
        let rect = handler.bounds_for_range(2..2, window, cx).expect("composition geometry");
        assert!(rect.size.height > px(0.0));
        handler.replace_text_in_range(None, "€", window, cx);
        assert_eq!(handler.marked_text_range(window, cx), None);
    });
    assert_eq!(f.value(), "ab€");
    assert!(matches!(f.events.borrow().last(), Some(ParleyTextFieldEvent::ValueChanged { value }) if value == "ab€"));
}

#[test]
fn backspace_and_delete_remove_whole_graphemes() {
    let mut f = Fixture::new("a👍🏽e\u{301}z");
    f.keys("left backspace");
    assert_eq!(f.value(), "a👍🏽z", "combining mark goes with its base");
    f.keys("backspace");
    assert_eq!(f.value(), "az", "emoji and skin-tone modifier go together");
    f.keys("home delete");
    assert_eq!(f.value(), "z");
}

#[test]
fn word_deletion_and_movement_skip_separators() {
    let mut f = Fixture::new("alpha beta, gamma");
    f.keys("alt-backspace");
    assert_eq!(f.value(), "alpha beta, ");
    f.keys("alt-left");
    assert_eq!(f.selection(), (6, 6));
    f.keys("alt-right");
    assert_eq!(f.selection(), (10, 10));
}

#[test]
fn left_and_right_move_visually_in_right_to_left_text() {
    let mut f = Fixture::new("שלום עולם");
    if !f.supports_bidi() {
        return;
    }
    f.keys("home");
    assert!(f.read(|field| field.is_rtl()));
    let start = f.point_at(0);
    let end = f.point_at("שלום עולם".len());
    assert!(start.x > end.x, "logical start is at the right");
    // Visual left from the logical start moves logically forward.
    f.keys("left");
    assert!(f.selection().1 > 0);
    f.keys("right");
    assert_eq!(f.selection().1, 0);
    // Short right-to-left text starts at the field's right edge.
    let viewport = f.geometry().viewport;
    assert!(start.x > viewport.center().x, "{start:?} in {viewport:?}");
}

#[test]
fn shift_selects_and_plain_arrows_collapse_to_the_selection_edge() {
    let mut f = Fixture::new("hello");
    f.keys("home shift-right shift-right");
    assert_eq!(f.selection(), (0, 2));
    f.keys("left");
    assert_eq!(f.selection(), (0, 0));
    let select_all = format!("{}-a", f.secondary);
    f.keys(&select_all);
    assert_eq!(f.selection(), (0, 5));
    f.keys("right");
    assert_eq!(f.selection(), (5, 5));
}

#[test]
fn long_text_scrolls_to_keep_the_caret_visible() {
    let mut f = Fixture::new(&"wide words ".repeat(12));
    f.draw();
    assert!(f.read(|field| field.scroll()) > px(0.0), "caret starts at the end");
    let geometry = f.geometry();
    assert!(geometry.layout.size().width > geometry.viewport.size.width);
    f.keys("home");
    assert_eq!(f.read(|field| field.scroll()), px(0.0));
}

#[test]
fn clicks_place_the_caret_and_select_words_and_all() {
    let mut f = Fixture::new("hello world");
    let target = f.point_at(7);
    f.visual.simulate_click(target, Modifiers::default());
    f.draw();
    assert_eq!(f.selection(), (7, 7));
    f.mouse_down(target, 2);
    assert_eq!(f.selection(), (6, 11));
    f.mouse_down(target, 3);
    assert_eq!(f.selection(), (0, 11));
}

#[test]
fn paste_strips_line_breaks_and_enter_submits() {
    let mut f = Fixture::new("");
    f.visual
        .update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("one\ntwo\r\nthree".into())));
    let paste = format!("{}-v", f.secondary);
    f.keys(&paste);
    assert_eq!(f.value(), "onetwothree");
    f.keys("enter");
    assert_eq!(f.events.borrow().last(), Some(&ParleyTextFieldEvent::Submit { value: "onetwothree".into() }));
    assert_eq!(f.value(), "onetwothree", "enter inserts nothing");
}

#[test]
fn drag_selection_follows_the_pointer_outside_the_field() {
    let mut f = Fixture::new("hello world");
    let start = f.point_at(2);
    f.mouse_down(start, 1);
    // Far right of the field and above it: still part of the drag.
    let outside = point(px(WIDTH + 120.0), px(-20.0));
    f.visual.simulate_event(MouseMoveEvent {
        position: outside,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    f.draw();
    assert_eq!(f.selection(), (2, 11));
    f.visual.simulate_event(MouseMoveEvent {
        position: point(px(-50.0), start.y),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    f.draw();
    assert_eq!(f.selection(), (2, 0), "dragging back past the start");
    // Releasing outside ends the drag; later moves change nothing.
    f.visual.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: outside,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    f.draw();
    f.visual
        .simulate_event(MouseMoveEvent { position: start, pressed_button: None, modifiers: Modifiers::default() });
    f.draw();
    assert_eq!(f.selection(), (2, 0));
    assert!(!f.read(|field| field.dragging));
}

/// Top of the caret's row, in layout coordinates.
fn caret_row(f: &mut Fixture) -> Pixels {
    let geometry = f.geometry();
    let caret = f.read(|field| field.caret);
    geometry.layout.caret_bounds(caret).unwrap().top()
}

#[test]
fn text_area_enter_inserts_line_breaks_and_clipboard_uses_newlines() {
    let mut f = Fixture::area("ab", 3);
    f.keys("enter");
    f.visual.simulate_input("cd");
    f.draw();
    assert_eq!(f.value(), "ab\ncd");
    assert!(f.events.borrow().iter().all(|event| !matches!(event, ParleyTextFieldEvent::Submit { .. })));
    let select_all = format!("{}-a", f.secondary);
    let copy = format!("{}-c", f.secondary);
    f.keys(&select_all);
    f.keys(&copy);
    let copied = f.visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("ab\ncd"));
    // CRLF, CR and LF each paste as one line break.
    f.visual.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("1\r\n2\r3\n4".into())));
    let paste = format!("{}-v", f.secondary);
    f.keys(&paste);
    assert_eq!(f.value(), "1\n2\n3\n4");
}

#[test]
fn text_area_wraps_at_its_width() {
    let mut f = Fixture::area(&"wrapping words ".repeat(8), 4);
    let geometry = f.geometry();
    assert!(geometry.layout.size().width <= geometry.viewport.size.width + px(1.0));
    let start = geometry.layout.caret_bounds(at(0)).unwrap();
    let end = geometry.layout.caret_bounds(at(f.read(|field| field.value.len()))).unwrap();
    assert!(end.top() > start.top(), "soft-wrapped onto several rows");
}

#[test]
fn up_and_down_keep_the_caret_column_across_short_lines() {
    let mut f = Fixture::area("abcdefgh\nab\nabcdefgh", 4);
    f.text_start();
    f.keys("right right right right right right");
    assert_eq!(f.selection(), (6, 6));
    let line = |text: &str| text.len() + LINE_SEPARATOR.len_utf8();
    let second = line("abcdefgh");
    let third = second + line("ab");
    f.keys("down");
    assert_eq!(f.selection().1, second + 2, "clamped to the short line's end");
    f.keys("down");
    assert_eq!(f.selection().1, third + 6, "column restored");
    f.keys("up up");
    assert_eq!(f.selection().1, 6);
    f.keys("up");
    assert_eq!(f.selection().1, 0, "up from the first line goes to the start");
    f.keys("shift-down");
    assert_eq!(f.selection().0, 0, "shift extends");
}

#[test]
fn home_and_end_stay_on_the_visual_line() {
    let text = "first row words then more words that wrap onto another row of the area, and a third row after it";
    let mut f = Fixture::area(text, 4);
    // Click mid-way along the second visual row.
    let geometry = f.geometry();
    let first = geometry.layout.caret_bounds(at(0)).unwrap();
    let row = point(geometry.origin.x + px(60.0), geometry.origin.y + first.bottom() + first.size.height / 2.0);
    f.visual.simulate_click(row, Modifiers::default());
    f.draw();
    let clicked_row = caret_row(&mut f);
    assert!(clicked_row > first.top());
    f.keys("home");
    let start = f.selection().1;
    assert!(start > 0 && caret_row(&mut f) == clicked_row, "start of this row, not of the text");
    f.keys("end");
    let end = f.selection().1;
    assert!(end > start && end < text.len(), "end of this row: {end}");
    assert_eq!(caret_row(&mut f), clicked_row, "the end caret stays on its row");
    f.delete_to_row_start();
    assert_eq!(f.value(), format!("{}{}", &text[..start], &text[end..]));
}

#[test]
fn text_area_scrolls_vertically_to_the_caret_and_with_the_wheel() {
    let mut f = Fixture::area("one\ntwo\nthree\nfour\nfive\nsix", 2);
    f.draw();
    assert!(f.read(|field| field.scroll()) > px(0.0), "caret starts on the last line");
    f.text_start();
    assert_eq!(f.read(|field| field.scroll()), px(0.0));
    let center = f.geometry().viewport.center();
    f.visual.simulate_event(ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-30.0))),
        ..Default::default()
    });
    f.draw();
    assert_eq!(f.read(|field| field.scroll()), px(30.0), "wheel scrolls the content");
    // Clicking below the text lands on the last line.
    let viewport = f.geometry().viewport;
    f.visual
        .simulate_click(point(viewport.left() + px(4.0), viewport.bottom() - px(2.0)), Modifiers::default());
    f.draw();
    assert!(f.selection().1 > 0);
}

#[test]
fn builder_callbacks_receive_sdk_named_events() {
    struct Owner {
        log: Vec<String>,
    }
    let backend = test_backend::backend();
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
    cx.update(|cx| crate::init(cx).unwrap());
    let owner = cx.new(|_| Owner { log: Vec::new() });
    let field = owner.update(&mut cx, |_, cx| {
        ParleyTextField::new("callbacks")
            .value("hi")
            .on_value_changed(cx, |owner: &mut Owner, value, _| owner.log.push(format!("change {value}")))
            .on_submit(cx, |owner: &mut Owner, value, _| owner.log.push(format!("submit {value}")))
            .on_focus_changed(cx, |owner: &mut Owner, focused, _| owner.log.push(format!("focus {focused}")))
            .spawn(cx)
    });
    field.update(&mut cx, |field, cx| {
        assert_eq!(field.value(), "hi");
        field.select_all(cx);
        field.replace(field.selected_range(), "yo", None, false, cx);
        cx.emit(ParleyTextFieldEvent::Submit { value: field.value() });
    });
    cx.run_until_parked();
    let log = owner.read_with(&cx, |owner, _| owner.log.clone());
    assert_eq!(log, ["change yo", "submit yo"]);
}

#[test]
fn set_value_replaces_the_text_without_a_change_event() {
    let mut f = Fixture::area("old", 3);
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_value("one\r\ntwo", cx)));
    f.draw();
    assert_eq!(f.value(), "one\ntwo");
    assert_eq!(f.selection().1, f.read(|field| field.value.len()), "caret at the end");
    assert!(f.events.borrow().iter().all(|event| !matches!(event, ParleyTextFieldEvent::ValueChanged { .. })));
}

#[test]
fn disabled_control_ignores_input_and_gives_up_focus() {
    let mut f = Fixture::new("fixed");
    assert!(f.read(|field| field.is_focused()));
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_enabled(false, cx)));
    f.draw();
    f.draw();
    assert!(!f.read(|field| field.is_focused()), "disabling blurs");
    assert!(f.events.borrow().contains(&ParleyTextFieldEvent::FocusChanged { focused: false }));
    let target = f.point_at(2);
    f.visual.simulate_click(target, Modifiers::default());
    f.draw();
    f.visual.simulate_keystrokes("backspace");
    f.visual.simulate_input("x");
    f.draw();
    assert_eq!(f.value(), "fixed");
    assert!(!f.read(|field| field.is_focused()), "clicks do not focus a disabled control");
    // Re-enabled, it takes focus and input again.
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_enabled(true, cx)));
    f.draw();
    f.visual.simulate_click(target, Modifiers::default());
    f.draw();
    f.visual.simulate_input("x");
    f.draw();
    assert_eq!(f.value(), "fixxed");
}

/// Background a builder's resolved theme gives a resting, enabled field.
fn resolved_background(mut builder: ParleyTextFieldBuilder, cx: &App) -> Hsla {
    let theme = builder.resolve_theme(cx);
    use crate::style::PartRead;
    theme.resolve_style(TextFieldState::default(), true).root().color("background")
}

#[test]
fn overrides_adjust_the_resolved_look() {
    let backend = test_backend::backend();
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
    cx.update(|cx| crate::init(cx).unwrap());
    let red = gpui::red();
    let window = cx.open_window(size(px(WIDTH), px(80.0)), move |_, cx| {
        let builder = ParleyTextField::new("override").overrides(crate::style::lss::Overrides::new().set(
            crate::style::lss::PartId::ROOT,
            crate::style::lss::Prop::<crate::style::lss::Color>::new("background"),
            crate::style::lss_color(red),
        ));
        ParleyTextField::from_builder(builder, cx)
    });
    let background = window.update(&mut cx, |field, window, _| field.look(window).background).unwrap();
    assert_eq!(background, gpui::Hsla::from(crate::style::lss_color(red)));
}

#[test]
fn one_line_chrome_comes_from_the_template_with_modifiers() {
    let backend = test_backend::backend();
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
    cx.update(|cx| crate::init(cx).unwrap());
    let window = cx.open_window(size(px(WIDTH), px(80.0)), move |_, cx| {
        let builder = ParleyTextField::new("templated")
            .font(test_backend::font())
            .value("hello")
            .with_template_modifier(|root, _| root.debug_selector(|| "template-root".into()));
        ParleyTextField::from_builder(builder, cx)
    });
    let field = window.root(&mut cx).unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), &cx);
    let draw = |visual: &mut VisualTestContext| {
        let field = field.clone();
        visual.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(80.0)), move |_, _| div().w(px(WIDTH)).child(field));
    };
    draw(&mut visual);
    let chrome = visual.debug_bounds("template-root").expect("the modifier ran on the template's root");
    let (viewport, inset) = visual.update(|window, cx| {
        let field = field.read(cx);
        let look = field.look(window);
        let inset = field.theme.metrics().focus.gap + 2.0 * look.border_width.max(0.0) + look.padding_x;
        (field.geometry.as_ref().expect("painted").viewport, px(inset))
    });
    // The Parley text fills the template's content slot, inside its focus ring, border and padding.
    assert_eq!(viewport.left(), chrome.left() + inset);
    assert_eq!(viewport.right(), chrome.right() - inset);
    assert!(viewport.top() > chrome.top() && viewport.bottom() < chrome.bottom());
}

/// Layout-local caret rectangle at a byte offset, with the given side.
fn caret_at(f: &mut Fixture, byte_index: usize, affinity: TextAffinity) -> Bounds<Pixels> {
    f.geometry().layout.caret_bounds(ParagraphPosition { byte_index, affinity }).unwrap()
}

#[test]
fn each_text_area_line_has_its_own_direction() {
    let hebrew = "שלום עולם";
    let english = "office café 👍🏽";
    let mut f = Fixture::area(&format!("{hebrew}\n{english}"), 4);
    if !f.supports_bidi() {
        return;
    }
    let width = f.geometry().layout.size().width;
    let second = hebrew.len() + LINE_SEPARATOR.len_utf8();
    // Hebrew first line: right to left, starting at the right edge.
    let (start, end) = (
        caret_at(&mut f, 0, TextAffinity::Downstream),
        caret_at(&mut f, hebrew.len(), TextAffinity::Upstream),
    );
    assert!(start.left() > end.left() && start.left() > width / 2.0, "{start:?} {end:?}");
    // English second line: left to right, starting at the left edge, emoji last.
    let total = second + english.len();
    let (start, end) =
        (caret_at(&mut f, second, TextAffinity::Downstream), caret_at(&mut f, total, TextAffinity::Upstream));
    assert!(start.left() < end.left() && start.left() < px(2.0), "{start:?} {end:?}");
    assert!(start.top() > caret_at(&mut f, 0, TextAffinity::Downstream).top(), "stacked below the first line");
    let emoji = second + english.find('👍').unwrap();
    assert!(
        caret_at(&mut f, emoji, TextAffinity::Downstream).left()
            > caret_at(&mut f, second + 6, TextAffinity::Downstream).left()
    );
}

#[test]
fn the_text_end_shortcuts_cross_lines_and_extend_with_shift() {
    let text = "one\ntwo\nthree";
    let mut f = Fixture::area(text, 3);
    f.text_start();
    assert_eq!(f.selection(), (0, 0));
    f.text_end();
    assert_eq!(f.selection(), (text.len(), text.len()));
    f.keys("up");
    let middle = f.selection().1;
    let (extend_start, extend_end) = if f.secondary == "cmd" {
        ("cmd-shift-up", "cmd-shift-down")
    } else {
        ("ctrl-shift-home", "ctrl-shift-end")
    };
    f.keys(extend_start);
    assert_eq!(f.selection(), (middle, 0));
    f.keys(extend_end);
    assert_eq!(f.selection(), (middle, text.len()));
    f.keys("home");
    assert_eq!(f.selection().1, text.len() - "three".len(), "Home alone stays on the line");
}

#[test]
fn left_and_right_continue_onto_neighbouring_lines() {
    let mut f = Fixture::area("ab\ncd", 3);
    f.text_start();
    f.keys("right right");
    assert_eq!(f.selection().1, 2, "end of the first line");
    f.keys("right");
    assert_eq!(f.selection().1, 2 + LINE_SEPARATOR.len_utf8(), "on to the second line's start");
    f.keys("left");
    assert_eq!(f.selection().1, 2, "back to the first line's end");

    // In right-to-left lines Left reads forward, so it continues downwards.
    let mut f = Fixture::area("אב\nגד", 3);
    if !f.supports_bidi() {
        return;
    }
    f.text_start();
    f.keys("left left");
    assert_eq!(f.selection().1, "אב".len());
    f.keys("left");
    assert_eq!(f.selection().1, "אב".len() + LINE_SEPARATOR.len_utf8());
    f.keys("right");
    assert_eq!(f.selection().1, "אב".len());
}

#[test]
fn selecting_across_line_breaks_marks_each_break() {
    let mut f = Fixture::area("ab\n\ncd", 3);
    let layout = f.geometry().layout;
    let rows = |rects: &[Bounds<Pixels>]| {
        let mut tops: Vec<_> = rects.iter().map(|rect| f32::from(rect.top()).round() as i32).collect();
        tops.dedup();
        tops.len()
    };
    let all = layout.selection_bounds(at(0), at(layout.source().len())).unwrap();
    assert_eq!(rows(&all), 3, "text, the empty line's break and the last line: {all:?}");
    // Within one line there is no break mark.
    let within = layout.selection_bounds(at(0), at(1)).unwrap();
    assert_eq!(within.len(), 1);
    // A selection ending exactly at a line's end does not include its break.
    let to_end = layout.selection_bounds(at(0), at(2)).unwrap();
    assert_eq!(rows(&to_end), 1);
}

#[test]
fn validator_marks_the_field_invalid_and_drops_its_focus_ring() {
    let digits: Validator = Arc::new(|text: &str| text.chars().all(|ch| ch.is_ascii_digit()));
    let mut f = Fixture::with("123", move |builder| builder.validator(digits));
    assert!(!f.read(|field| field.is_invalid()));
    // A visible ring is any opaque ring color; an invalid field's ring is transparent.
    let ring = |f: &mut Fixture| f.visual.update(|window, cx| f.field.read(cx).look(window).focus_border.a > 0.0);
    assert!(ring(&mut f), "a valid, enabled field has a focus ring");
    f.visual.simulate_input("x");
    f.draw();
    assert!(f.read(|field| field.is_invalid()), "typing a letter fails the validator");
    assert!(!ring(&mut f), "an invalid field keeps its resting border and shows no ring");
    f.keys("backspace");
    assert!(!f.read(|field| field.is_invalid()));
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_invalid(true, cx)));
    assert!(f.read(|field| field.is_invalid()), "set_invalid holds until the text changes");
}

#[test]
fn escape_clears_only_with_clean_on_escape() {
    let mut f = Fixture::new("keep");
    f.keys("escape");
    assert_eq!(f.value(), "keep");
    let mut f = Fixture::with("clear me", |builder| builder.clean_on_escape(true));
    f.keys("escape");
    assert_eq!(f.value(), "");
    assert!(matches!(f.events.borrow().last(), Some(ParleyTextFieldEvent::ValueChanged { value }) if value.is_empty()));
}

#[test]
fn paste_is_capped_on_a_character_boundary() {
    let mut f = Fixture::with("", |builder| builder.max_clipboard_paste_bytes(Some(4)));
    f.visual.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("héllo".into())));
    let paste = format!("{}-v", f.secondary);
    f.keys(&paste);
    assert_eq!(f.value(), "hél", "4 bytes would split nothing; 'é' is 2 bytes");
    let mut f = Fixture::with("", |builder| builder.max_clipboard_paste_bytes(Some(2)));
    f.visual.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("héllo".into())));
    f.keys(&paste);
    assert_eq!(f.value(), "h", "2 bytes would split 'é', so it stops before it");
}

#[test]
fn losing_focus_ends_the_composition_and_keeps_its_text() {
    let mut f = Fixture::new("");
    f.focus();
    let mut handler = f.handler();
    f.visual
        .update(|window, cx| handler.replace_and_mark_text_in_range(None, "\u{b4}", None, window, cx));
    f.draw();
    assert!(f.read(|field| field.marked.is_some()));
    f.visual.update(|window, cx| window.blur(cx));
    f.draw();
    assert!(f.read(|field| field.marked.is_none()));
    assert_eq!(f.value(), "\u{b4}");
}

#[test]
fn keyboard_focus_selects_all_and_blur_collapses_to_the_end() {
    let mut f = Fixture::with("select me", |builder| builder.select_all_on_tab_focus(true));
    f.visual.update(|window, cx| window.blur(cx));
    f.draw();
    f.visual.simulate_keystrokes("shift"); // The last input is now the keyboard.
    f.focus();
    assert_eq!(f.selection(), (0, 9), "keyboard focus selects all");
    f.visual.update(|window, cx| window.blur(cx));
    f.draw();
    assert_eq!(f.selection(), (9, 9), "blur collapses to the end");
    // A click focuses without selecting all.
    let target = f.point_at(3);
    f.visual.simulate_click(target, Modifiers::default());
    f.draw();
    assert_eq!(f.selection(), (3, 3));
}

#[test]
fn prefix_icon_and_compact_follow_the_template() {
    let (plain, plain_height) = Fixture::new("text").viewport_and_height();
    let (with_icon, _) =
        Fixture::with("text", |builder| builder.prefix_icon(lucide_svg_static::Icon::Search)).viewport_and_height();
    let (_, compact_height) = Fixture::with("text", |builder| builder.compact()).viewport_and_height();
    let shift = with_icon.left() - plain.left();
    assert!(shift > px(8.0), "text starts after the icon: {shift:?}");
    assert_eq!(with_icon.right(), plain.right(), "the icon only takes room on the left");
    assert!(compact_height < plain_height, "compact uses the stylesheet's shorter height");
}

/// A parent view whose key listener counts Home presses that reach it.
struct Host {
    field: Entity<ParleyTextField>,
    homes: Rc<RefCell<usize>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let homes = self.homes.clone();
        div()
            .w(px(WIDTH))
            .on_key_down(move |event: &KeyDownEvent, _, _| {
                if event.keystroke.key == "home" {
                    *homes.borrow_mut() += 1;
                }
            })
            .child(self.field.clone())
    }
}

#[test]
fn home_and_end_reach_the_parent_only_when_asked() {
    for propagate in [false, true] {
        let backend = test_backend::backend();
        let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
        cx.update(|cx| crate::init(cx).unwrap());
        let homes = Rc::new(RefCell::new(0));
        let seen = homes.clone();
        let window = cx.open_window(size(px(WIDTH), px(80.0)), move |_, cx| {
            let field = ParleyTextField::new("host-field")
                .font(test_backend::font())
                .value("text")
                .propagate_home_end_to_parent(propagate)
                .spawn(cx);
            Host { field, homes: seen }
        });
        let field = window.update(&mut cx, |host, _, _| host.field.clone()).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        visual.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
        visual.run_until_parked();
        visual.simulate_keystrokes("home");
        let caret = visual.update(|_, cx| field.read(cx).caret.byte_index);
        assert_eq!(caret, 0, "the field still moves");
        assert_eq!(*homes.borrow() > 0, propagate, "propagate {propagate}");
    }
}

#[test]
fn tab_stop_follows_the_option_and_the_enabled_state() {
    let mut f = Fixture::with("text", |builder| builder.tab_stop(false));
    assert!(!f.read(|field| field.focus.tab_stop));
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_tab_stop(true, cx)));
    assert!(f.read(|field| field.focus.tab_stop));
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_enabled(false, cx)));
    assert!(!f.read(|field| field.focus.tab_stop), "disabled fields are never tab stops");
}

#[test]
fn disabling_or_invalidating_keeps_the_field_size() {
    let mut f = Fixture::new("steady");
    let field = f.field.clone();
    let layout = |f: &mut Fixture| {
        f.draw();
        let viewport = f.geometry().viewport;
        let height = f.visual.update(|window, cx| {
            let field = f.field.read(cx);
            let look = field.look(window);
            look.min_height + 2.0 * (field.theme.metrics().focus.gap + look.border_width.max(0.0))
        });
        (viewport, height)
    };
    let enabled = layout(&mut f);
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_enabled(false, cx)));
    assert_eq!(layout(&mut f), enabled, "disabled: same text position and outer height");
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_enabled(true, cx)));
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_invalid(true, cx)));
    assert_eq!(layout(&mut f), enabled, "invalid: same text position and outer height");
}

/// The old measurement, kept as an oracle: the extent over every character boundary.
fn width_by_every_caret(layout: &dyn PlatformParagraphLayout, text: &str) -> Pixels {
    let (mut left, mut right) = (px(f32::MAX), px(f32::MIN));
    for index in text.char_indices().map(|(index, _)| index).chain([text.len()]) {
        let caret = layout.caret_bounds(at(index)).unwrap();
        left = left.min(caret.left());
        right = right.max(caret.right());
    }
    right - left
}

/// `PARLEY_FIELD_TEXT_SYSTEM=native`: run on GPUI's headless native text system.
fn native_text_system() -> bool {
    std::env::var("PARLEY_FIELD_TEXT_SYSTEM").is_ok_and(|value| value == "native")
}

#[test]
fn explicit_right_to_left_starts_empty_and_neutral_fields_at_the_right() {
    // On Parley and on the native fallback alike (xgpui#325).
    for value in ["", "123"] {
        let mut f = Fixture::with(value, |builder| builder.direction(TextDirection::RightToLeft));
        let geometry = f.geometry();
        let caret = geometry.layout.caret_bounds(at(0)).unwrap();
        let start = geometry.origin.x + caret.left();
        assert!(
            start > geometry.viewport.center().x,
            "{value:?}: the start is on the right ({start:?} in {:?})",
            geometry.viewport
        );
        assert!(f.read(|field| field.is_rtl()), "{value:?}: right-to-left");
        // Automatic direction keeps these on the left, as before.
        let mut auto = Fixture::new(value);
        let geometry = auto.geometry();
        let caret = geometry.layout.caret_bounds(at(0)).unwrap();
        assert!(
            geometry.origin.x + caret.left() < geometry.viewport.center().x,
            "{value:?}: automatic is on the left"
        );
    }
}

/// Whether a no-break line wrapped: its start and end carets sit on different rows.
fn wrapped(layout: &dyn PlatformParagraphLayout, text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let start = layout.caret_bounds(at(0)).unwrap();
    let end = layout
        .caret_bounds(ParagraphPosition { byte_index: text.len(), affinity: TextAffinity::Upstream })
        .unwrap();
    (start.top() - end.top()).abs() > px(0.5)
}

#[test]
fn content_width_matches_every_caret() {
    let mut f = Fixture::new("");
    let window_system = f.visual.update(|window, _| window.text_system().clone());
    let font_id = window_system.resolve_font(&test_backend::font());
    for text in ["office café", "שלום עולם", "abc אבג 123 مرحبا", "👍🏽 emoji 🇮🇹 flags", "שלום office עולם"]
    {
        let runs = [gpui::FontRun { len: text.len(), font_id }];
        let (_, max) = window_system.paragraph_content_widths(text.into(), px(14.0), &runs).unwrap();
        // Laid out at its max-content width, the text stays on one row.
        let layout = window_system.layout_paragraph(text.into(), px(14.0), &runs, max).unwrap();
        assert!(!wrapped(layout.as_ref(), text), "{text:?}: wrapped at max-content {max:?}");
        // Carets are 1px wide, so the every-caret extent is the text's advance
        // plus at most one caret; the field adds that 1px of room itself.
        let every = width_by_every_caret(layout.as_ref(), text);
        let caret_room = every - max;
        assert!(
            caret_room >= px(-0.01) && caret_room <= px(1.01),
            "{text:?}: max-content {max:?}, every caret {every:?}"
        );
    }
}

#[test]
fn a_long_unbreakable_line_scrolls_to_its_end() {
    // No break opportunities: the line never wraps, it overflows the field. The
    // old code took "does not wrap" for "fits" and could not scroll to the end.
    let text = "x".repeat(150_000);
    let mut f = Fixture::new(&text);
    let layout = f.geometry().layout;
    assert!(!wrapped(layout.as_ref(), &text), "one row");
    assert!(f.read(|field| field.scroll()) > px(500_000.0), "scrolled to the caret at the end");
}

#[test]
fn width_is_measured_once_per_text_change() {
    let mut f = Fixture::new("measure me");
    let cached =
        |f: &mut Fixture| f.read(|field| field.measured.get().map(|(revision, ..)| (revision, field.revision)));
    let first = cached(&mut f).expect("measured while drawing");
    assert_eq!(first.0, first.1, "for the current text");
    f.draw();
    assert_eq!(cached(&mut f), Some(first), "a redraw reuses it");
    f.visual.simulate_input("!");
    f.draw();
    let after = cached(&mut f).unwrap();
    assert!(after.1 > first.1 && after.0 == after.1, "an edit measures again: {first:?} -> {after:?}");
}

/// Manual: `cargo test --release -p xgpui-lab --features test-support --bin
/// xgpui-lab measure_long_one_line_field -- --ignored --nocapture`.
#[test]
#[ignore = "manual headless performance measurement"]
fn measure_long_one_line_field() {
    use std::time::Instant;
    let ms = |started: Instant| started.elapsed().as_secs_f64() * 1e3;
    for len in [10_000usize, 100_000, 1_000_000] {
        let text = "x".repeat(len);
        let started = Instant::now();
        let mut f = Fixture::new(&text);
        let open = ms(started);
        let started = Instant::now();
        f.draw();
        let warm = ms(started);
        let started = Instant::now();
        f.visual.simulate_input("y");
        f.draw();
        let typed = ms(started);
        println!(
            "ParleyTextField/headless {len} chars: open {open:.0} ms | warm frame {warm:.1} ms | type 1 char {typed:.0} ms"
        );
    }
}

#[test]
fn an_unbreakable_word_wider_than_the_field_scrolls_both_ways() {
    // No spaces or hyphens: nothing to break at, in either direction.
    for text in ["abcdefghij".repeat(8), "אבגדהוזחטי".repeat(8)] {
        let text = text.as_str();
        let mut f = Fixture::new(text);
        let geometry = f.geometry();
        let extent = width_by_every_caret(geometry.layout.as_ref(), text);
        assert!(extent > geometry.viewport.size.width, "{text}: wider than the field");
        assert!(geometry.layout.size().width >= extent, "{text}: laid out wide enough for all of it");
        // Both ends are reachable by scrolling.
        f.keys("home");
        let start = f.read(|field| field.scroll());
        f.keys("end");
        let end = f.read(|field| field.scroll());
        assert_ne!(start, end, "{text}: scrolling moves between the ends");
    }
}

/// Let `ticks` autoscroll intervals pass, drawing after each as a window would.
fn advance_autoscroll(f: &mut Fixture, ticks: u32) {
    for _ in 0..ticks {
        f.visual.executor().advance_clock(AUTOSCROLL_TICK);
        f.visual.run_until_parked();
        f.draw();
    }
}

fn press_and_move(f: &mut Fixture, from: Point<Pixels>, to: Point<Pixels>) {
    f.mouse_down(from, 1);
    f.visual.simulate_event(MouseMoveEvent {
        position: to,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    });
    f.draw();
}

#[test]
fn holding_a_drag_below_a_text_area_keeps_scrolling_and_selecting() {
    let text = (0..30).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let mut f = Fixture::area(&text, 3);
    f.text_start();
    let viewport = f.geometry().viewport;
    let start = f.point_at(0);
    press_and_move(&mut f, start, point(viewport.left() + px(10.0), viewport.bottom() + px(40.0)));
    let (scroll_0, caret_0) = (f.read(|field| field.scroll()), f.selection().1);
    advance_autoscroll(&mut f, 3);
    let (scroll_3, caret_3) = (f.read(|field| field.scroll()), f.selection().1);
    assert!(scroll_3 > scroll_0, "scrolls while held: {scroll_0:?} -> {scroll_3:?}");
    assert!(caret_3 > caret_0, "the selection follows: {caret_0} -> {caret_3}");
    assert_eq!(f.selection().0, 0, "the anchor stays");
    // Releasing stops it.
    f.visual.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: viewport.bottom_left(),
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    f.draw();
    let released = f.read(|field| field.scroll());
    advance_autoscroll(&mut f, 3);
    assert_eq!(f.read(|field| field.scroll()), released, "stops on release");
}

#[test]
fn holding_a_drag_past_a_long_field_scrolls_sideways() {
    let mut f = Fixture::new(&"sideways ".repeat(20));
    f.keys("home");
    let viewport = f.geometry().viewport;
    let start = f.point_at(0);
    press_and_move(&mut f, start, point(viewport.right() + px(30.0), start.y));
    let before = f.read(|field| field.scroll());
    advance_autoscroll(&mut f, 4);
    assert!(f.read(|field| field.scroll()) > before, "scrolls towards the text's end");
    assert!(f.selection().1 > 0);
}

#[test]
fn autoscroll_speed_grows_with_distance_and_is_capped() {
    let text = (0..30).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let mut f = Fixture::area(&text, 3);
    let geometry = f.geometry();
    let (viewport, unit) = (geometry.viewport, geometry.line_height);
    let at = |dy: f32| point(viewport.left() + px(5.0), viewport.bottom() + px(dy));
    let delta = |f: &mut Fixture, position| f.read(|field| field.autoscroll_delta(position));
    assert_eq!(delta(&mut f, viewport.center()), px(0.0), "inside: no autoscroll");
    assert_eq!(delta(&mut f, at(1.0)), unit, "just past the edge: one line");
    assert_eq!(delta(&mut f, at(f32::from(unit) * 3.0)), unit * 3.0);
    assert_eq!(delta(&mut f, at(10_000.0)), unit * AUTOSCROLL_MAX_LINES, "capped");
    let above = point(viewport.left(), viewport.top() - px(1.0));
    assert_eq!(delta(&mut f, above), -unit, "above scrolls up");
    // Nothing to scroll: no autoscroll.
    let mut short = Fixture::area("one line", 3);
    let viewport = short.geometry().viewport;
    assert_eq!(delta(&mut short, point(viewport.left(), viewport.bottom() + px(50.0))), px(0.0));
}

/// Role, value, placeholder and label the control gives its focused element,
/// read as the SDK's accessibility tests do (GPUI's test windows build no
/// accessibility tree, since no assistive technology is connected).
fn accessibility(fixture: &mut Fixture) -> (Option<Role>, Option<String>, Option<String>, Option<String>) {
    use gpui::Element as _;
    fixture.field.update(&mut fixture.visual, |field, cx| {
        let root = field.accessible(div().id("probe"), &field.placeholder.resolve(cx), cx);
        let role = root.a11y_role();
        let mut node = gpui::accesskit::Node::new(role.unwrap_or(Role::Unknown));
        root.write_a11y_info(&mut node);
        (
            role,
            node.value().map(str::to_owned),
            node.placeholder().map(str::to_owned),
            node.label().map(str::to_owned),
        )
    })
}

#[test]
fn fields_and_areas_expose_text_input_accessibility() {
    let mut field = Fixture::with("hello", |builder| builder.placeholder("Name").aria_label("Full name"));
    let (role, value, placeholder, label) = accessibility(&mut field);
    assert_eq!(role, Some(Role::TextInput), "the SDK text field's role");
    assert_eq!(value.as_deref(), Some("hello"));
    assert_eq!(placeholder.as_deref(), Some("Name"));
    assert_eq!(label.as_deref(), Some("Full name"));
    // The value follows edits.
    field.visual.simulate_input("!");
    field.draw();
    assert_eq!(accessibility(&mut field).1.as_deref(), Some("hello!"));

    let mut area = Fixture::area("one\ntwo", 3);
    let (role, value, placeholder, label) = accessibility(&mut area);
    assert_eq!(role, Some(Role::MultilineTextInput));
    assert_eq!(value.as_deref(), Some("one\ntwo"), "line breaks as \\n");
    assert_eq!((placeholder, label), (None, None), "none set");
}

impl Fixture {
    fn type_chars(&mut self, text: &str) {
        for ch in text.chars() {
            self.visual.simulate_input(&ch.to_string());
            self.draw();
        }
    }

    fn undo(&mut self) {
        let keys = format!("{}-z", self.secondary);
        self.keys(&keys);
    }

    fn redo(&mut self) {
        let keys = format!("{}-shift-z", self.secondary);
        self.keys(&keys);
    }
}

#[test]
fn a_run_of_typing_is_one_undo_step_and_redo_reapplies_it() {
    let mut f = Fixture::new("x");
    f.type_chars("abc");
    assert_eq!(f.value(), "xabc");
    f.undo();
    assert_eq!((f.value(), f.selection()), ("x".to_owned(), (1, 1)), "the whole run, caret restored");
    f.redo();
    assert_eq!((f.value(), f.selection()), ("xabc".to_owned(), (4, 4)));
    f.undo();
    f.undo();
    assert_eq!(f.value(), "x", "nothing older to undo");
}

#[test]
fn moving_the_caret_or_switching_between_typing_and_deleting_starts_a_new_step() {
    let mut f = Fixture::new("");
    f.type_chars("ab");
    f.keys("left");
    f.type_chars("X");
    assert_eq!(f.value(), "aXb");
    f.keys("backspace backspace");
    assert_eq!(f.value(), "b", "a run of deleting");
    f.undo();
    assert_eq!(f.value(), "aXb", "deleting run undone in one step");
    f.undo();
    assert_eq!(f.value(), "ab", "typing after the caret moved");
    f.undo();
    assert_eq!(f.value(), "", "the first run of typing");
}

#[test]
fn paste_cut_and_typing_over_a_selection_are_their_own_steps() {
    let mut f = Fixture::new("hello world");
    let (select_all, cut, paste) =
        (format!("{}-a", f.secondary), format!("{}-x", f.secondary), format!("{}-v", f.secondary));
    f.keys("shift-left shift-left shift-left shift-left shift-left");
    f.keys(&cut);
    assert_eq!(f.value(), "hello ");
    f.keys(&paste);
    f.keys(&paste);
    assert_eq!(f.value(), "hello worldworld");
    f.keys(&select_all);
    f.type_chars("hi");
    assert_eq!(f.value(), "hi");
    f.undo();
    assert_eq!((f.value(), f.selection()), ("hello worldworld".to_owned(), (0, 16)), "selection restored");
    f.undo();
    assert_eq!(f.value(), "hello world", "second paste");
    f.undo();
    f.undo();
    assert_eq!(
        (f.value(), f.selection()),
        ("hello world".to_owned(), (11, 6)),
        "before the cut, with its selection"
    );
}

#[test]
fn a_new_edit_clears_redo_and_set_value_clears_history() {
    let mut f = Fixture::new("");
    f.type_chars("one");
    f.undo();
    f.type_chars("two");
    f.redo();
    assert_eq!(f.value(), "two", "redo was cleared by the new edit");
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_value("reset", cx)));
    f.draw();
    f.undo();
    assert_eq!(f.value(), "reset", "set_value starts a fresh history");
    assert!(!f.read(|field| field.can_undo() || field.can_redo()));
}

#[test]
fn an_ime_composition_is_one_step_and_undo_waits_for_it() {
    let mut f = Fixture::new("a");
    let mut handler = f.handler();
    f.visual.update(|window, cx| {
        handler.replace_and_mark_text_in_range(None, "k", None, window, cx);
        handler.replace_and_mark_text_in_range(None, "ka", None, window, cx);
    });
    f.undo();
    assert_eq!(f.value(), "aka", "no undo during a composition");
    f.visual.update(|window, cx| handler.replace_text_in_range(None, "か", window, cx));
    f.draw();
    assert_eq!(f.value(), "aか");
    f.undo();
    assert_eq!(f.value(), "a", "the whole composition in one step");
}

#[test]
fn undo_reports_the_change_and_revalidates() {
    let digits: Validator = Arc::new(|text: &str| text.chars().all(|ch| ch.is_ascii_digit()));
    let mut f = Fixture::with("12", move |builder| builder.validator(digits).rows(3));
    f.keys("enter");
    f.type_chars("x");
    assert!(f.read(|field| field.is_invalid()));
    f.events.borrow_mut().clear();
    f.undo();
    assert_eq!(f.value(), "12", "Enter and the typing after it are one run");
    assert!(!f.read(|field| field.is_invalid()), "valid again");
    assert!(matches!(f.events.borrow().last(), Some(ParleyTextFieldEvent::ValueChanged { value }) if value == "12"));
}

#[test]
fn home_and_end_reach_the_logical_ends_of_mixed_direction_rows() {
    // Left-to-right with a Hebrew run at the end, and right-to-left with a Latin
    // run at the end: in both, a visual edge falls inside the text.
    for line in ["abc אבג", "שלום abc"] {
        let mut f = Fixture::area(&format!("{line}\nnext"), 3);
        f.text_start();
        f.keys("end");
        assert_eq!(f.selection().1, line.len(), "{line}: End goes to the row's logical end");
        f.keys("home");
        assert_eq!(f.selection().1, 0, "{line}: Home goes to its logical start");
        f.keys("end");
        f.delete_to_row_start();
        assert_eq!(f.value(), "\nnext", "{line}: deleting to the row start removes the whole row");
    }
}

#[test]
fn only_empty_paragraphs_follow_a_change_in_ui_direction() {
    let mut f = Fixture::area("abc\n\nabc", 3);
    let before = f.geometry();
    f.visual.update(|_, cx| {
        cx.set_global(crate::infra::popup_placement::LayoutDirection::RightToLeft);
        cx.refresh_windows();
    });
    f.draw();
    let after = f.geometry();
    for byte in [0, 4, 5] {
        let start = before.layout.caret_bounds(at(byte)).unwrap();
        let moved = after.layout.caret_bounds(at(byte)).unwrap();
        assert_eq!(moved.left() > start.left(), byte == 4);
    }
}

#[test]
fn home_and_end_stay_on_a_wrapped_mixed_direction_row() {
    let text = "first row words then אבג דהו זחט עברית and more English words to wrap onto more rows";
    let mut f = Fixture::area(text, 4);
    let geometry = f.geometry();
    let first = geometry.layout.caret_bounds(at(0)).unwrap();
    let row = point(geometry.origin.x + px(40.0), geometry.origin.y + first.bottom() + first.size.height / 2.0);
    f.visual.simulate_click(row, Modifiers::default());
    f.draw();
    let clicked = caret_row(&mut f);
    f.keys("home");
    let start = f.selection().1;
    assert_eq!(caret_row(&mut f), clicked, "Home stays on the row");
    f.keys("end");
    let end = f.selection().1;
    assert_eq!(caret_row(&mut f), clicked, "End stays on the row");
    assert!(start > 0 && end > start && end < text.len(), "a middle row: {start}..{end}");
    // Every character of the row lies between its logical ends.
    let layout = f.geometry().layout;
    for (index, _) in text.char_indices().filter(|(index, _)| (start..end).contains(index)) {
        let caret = layout.caret_bounds(at(index)).unwrap();
        assert!((caret.center().y - layout.caret_bounds(at(start)).unwrap().center().y).abs() < px(1.0));
    }
}

#[test]
fn multiline_storage_normalizes_all_hard_breaks_to_lf() {
    let mut f = Fixture::area("a\r\nb\rc\nd\u{2028}e\u{2029}", 6);
    assert_eq!(f.read(|field| field.value.clone()), "a\nb\nc\nd\ne\n");
    assert_eq!(f.geometry().layout.source(), "a\nb\nc\nd\ne\n");
    let mut single = Fixture::new("a\r\nb\rc\nd\u{2028}e\u{2029}");
    assert_eq!(single.value(), "abcde");
}

#[test]
fn multiline_ime_reads_lf_and_preserves_utf16_selection() {
    let mut f = Fixture::area("a\n", 3);
    let mut handler = f.handler();
    f.visual.update(|window, cx| {
        handler.replace_and_mark_text_in_range(None, "𝄞\r\ne\u{301}", Some(4..6), window, cx);
        assert_eq!(handler.marked_text_range(window, cx), Some(2..7));
        assert_eq!(handler.selected_text_range(false, window, cx).unwrap().range, 5..7);
        let mut actual = None;
        assert_eq!(handler.text_for_range(0..7, &mut actual, window, cx).as_deref(), Some("a\n𝄞\ne\u{301}"));
        assert_eq!(actual, Some(0..7));
        assert_eq!(handler.text_length_utf16(window, cx), Some(7));
    });
    assert_eq!(f.selection(), (7, 10));
    f.draw();
    let mut handler = f.handler();
    f.visual.update(|window, cx| {
        handler.replace_text_in_range(None, "𝄞\n€", window, cx);
        assert_eq!(handler.marked_text_range(window, cx), None);
    });
    assert_eq!(f.value(), "a\n𝄞\n€");
    f.keys(&format!("{}-z", f.secondary));
    assert_eq!(f.value(), "a\n");
}

#[test]
fn state_reports_focus_and_invalid_as_the_sdk_field_does() {
    let mut f = Fixture::with("a", |builder| builder.validator(Arc::new(|text: &str| !text.contains('1'))));
    assert!(f.read(|field| field.state().focused), "the fixture focuses the field");
    assert!(!f.read(|field| field.state().invalid));
    f.keys("1");
    assert!(f.read(|field| field.state().invalid), "typing a one breaks the validator");
}

#[test]
fn dragging_the_resize_handle_sizes_the_area_by_whole_rows() {
    // The SDK text area's rule: a row per line height of drag, between 1 and 40 rows.
    let mut f = Fixture::area("a\nb\nc", 3);
    let field = f.field.clone();
    let resize = |f: &mut Fixture, y: f32| {
        f.visual.update(|_, cx| field.update(cx, |field, cx| field.resize_to(y, 100.0, 3, 20.0, cx)));
        f.draw();
        f.read(|field| field.visible_rows())
    };
    assert_eq!(f.read(|field| field.visible_rows()), Some(3));
    f.focus();
    f.keys("alt-shift-up");
    assert_eq!(f.read(|field| field.visible_rows()), Some(3), "the chord belongs to the text");
    f.visual.update(|window, cx| window.focus_next(cx));
    f.draw();
    f.keys("up");
    assert_eq!(f.read(|field| field.visible_rows()), Some(2));
    f.focus();
    assert_eq!(f.value(), "a\nb\nc");
    assert_eq!(resize(&mut f, 140.0), Some(5), "two line heights down: two more rows");
    assert_eq!(resize(&mut f, 110.0), Some(4), "half a line height rounds to the nearest row");
    assert_eq!(resize(&mut f, -900.0), Some(1), "never fewer than one row");
    assert_eq!(resize(&mut f, 9000.0), Some(40), "never more than forty rows");
}

#[test]
fn a_one_line_field_has_no_rows_to_resize() {
    let mut f = Fixture::new("one line");
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.resize_to(500.0, 100.0, 1, 20.0, cx)));
    assert_eq!(f.read(|field| field.visible_rows()), None);
}

#[test]
fn a_disabled_area_ignores_a_press_on_the_resize_handle() {
    let mut f = Fixture::area("text", 3);
    f.read(|field| assert!(field.resize.is_none()));
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_enabled(false, cx)));
    f.visual.update(|window, cx| {
        field.update(cx, |field, cx| {
            let event = gpui::MouseDownEvent {
                button: MouseButton::Left,
                position: point(px(10.0), px(10.0)),
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            };
            field.resize_down(&event, window, cx);
        })
    });
    assert!(f.read(|field| field.resize.is_none()), "a disabled area does not start a resize");
}

/// An area with `rows` rows over `lines` short lines, with the caret at the top, drawn.
fn scrolled_area(
    lines: usize,
    rows: usize,
    configure: fn(ParleyTextFieldBuilder) -> ParleyTextFieldBuilder,
) -> Fixture {
    let text = (0..lines).map(|line| format!("line {line}")).collect::<Vec<_>>().join("\n");
    let mut f = Fixture::with(&text, move |builder| configure(builder.rows(rows)));
    f.text_start();
    f.draw();
    f
}

fn wheel_down(f: &mut Fixture, pixels: f32) {
    let center = f.geometry().viewport.center();
    f.visual.simulate_event(ScrollEvent {
        position: center,
        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-pixels))),
        ..Default::default()
    });
    f.draw();
}

#[test]
fn the_scrollbar_shows_only_while_the_text_overflows() {
    let mut f = scrolled_area(12, 3, |builder| builder);
    assert!(f.read(|field| field.scrollable), "twelve lines overflow three rows");
    assert!(f.read(|field| field.scrollbar.is_some()));
    let mut f = scrolled_area(2, 3, |builder| builder);
    assert!(!f.read(|field| field.scrollable), "two lines fit three rows");
    let mut line = Fixture::new("one line");
    assert!(line.read(|field| field.scrollbar.is_none()), "a one-line field has no scrollbar");
}

#[test]
fn dragging_the_scrollbar_scrolls_the_text_and_the_bar_follows_the_wheel() {
    let mut f = scrolled_area(12, 3, |builder| builder);
    let (bar, line_height) =
        f.read(|field| (field.scrollbar.clone().unwrap(), field.geometry.clone().unwrap().line_height));
    // The bar reports a new position: the text scrolls to it.
    f.visual.update(|_, cx| {
        bar.update(cx, |_, cx| {
            cx.emit(crate::controls::scrollbar::ScrollbarEvent::ValueChanged { value: 2.0 * line_height.as_f32() })
        })
    });
    f.draw();
    assert_eq!(f.read(|field| field.scroll()), line_height * 2.0);
    // The wheel moves the text, and the next layout tells the bar.
    wheel_down(&mut f, 10.0);
    assert_eq!(f.read(|field| field.scroll()), line_height * 2.0 + px(10.0));
    let synced = f.read(|field| field.scrollbar_sync.expect("the bar was told").2);
    assert_eq!(synced, line_height * 2.0 + px(10.0), "the bar's position follows the text");
}

#[test]
fn the_wheel_policy_decides_whether_the_text_scrolls() {
    use crate::interaction::WheelScrollPolicy;
    let mut pointer = scrolled_area(12, 3, |builder| builder);
    wheel_down(&mut pointer, 20.0);
    assert_eq!(pointer.read(|field| field.scroll()), px(20.0), "the default scrolls under the pointer");

    let mut pass = scrolled_area(12, 3, |builder| builder.wheel_scroll_policy(WheelScrollPolicy::PassThrough));
    wheel_down(&mut pass, 20.0);
    assert_eq!(pass.read(|field| field.scroll()), px(0.0), "pass-through leaves the wheel to ancestors");

    // Focus-required: the fixture focuses the field, so unfocus it and the wheel does nothing.
    let mut focused = scrolled_area(12, 3, |builder| builder.wheel_scroll_policy(WheelScrollPolicy::RequireFocus));
    wheel_down(&mut focused, 20.0);
    assert_eq!(focused.read(|field| field.scroll()), px(20.0), "a focused area accepts a focus-required wheel");
    focused.visual.update(|window, cx| window.blur(cx));
    focused.draw();
    wheel_down(&mut focused, 20.0);
    assert_eq!(focused.read(|field| field.scroll()), px(20.0), "an unfocused area ignores it");
}

#[test]
fn wheel_settings_change_without_resetting_the_area() {
    use crate::interaction::{ScrollBoundaryPolicy, WheelFocusScope, WheelScrollPolicy};
    let mut f = scrolled_area(12, 3, |builder| builder);
    assert_eq!(f.read(|field| field.scroll_interaction()), crate::interaction::ScrollInteraction::DOCUMENT);
    let field = f.field.clone();
    f.visual.update(|_, cx| {
        field.update(cx, |field, cx| {
            field.set_wheel_scroll_policy(WheelScrollPolicy::RequireFocus, cx);
            field.set_scroll_boundary_policy(ScrollBoundaryPolicy::Contain, cx);
            field.set_wheel_focus_scope(WheelFocusScope::Owner, cx);
        })
    });
    let interaction = f.read(|field| field.scroll_interaction());
    assert_eq!(
        (interaction.wheel, interaction.boundary, interaction.focus_scope),
        (WheelScrollPolicy::RequireFocus, ScrollBoundaryPolicy::Contain, WheelFocusScope::Owner)
    );
}

#[test]
fn a_key_the_scrollbar_owns_is_not_typed_into_the_area() {
    use gpui::Focusable as _;
    let mut f = scrolled_area(12, 3, |builder| builder);
    let before = f.value();
    let bar = f.read(|field| field.scrollbar.clone().unwrap());
    f.visual.update(|window, cx| {
        let focus = bar.read(cx).focus_handle(cx);
        focus.focus(window, cx);
    });
    f.draw();
    // Enter is a key press the control handles itself (a text area inserts a line break).
    f.keys("enter");
    assert_eq!(f.value(), before, "keys while the scrollbar has focus do not edit the text");
}

/// Press the text in `f` with the window's focus cleared, and say whether the field took keyboard focus and where
/// the caret went.
fn press_while_unfocused(f: &mut Fixture) -> (bool, usize) {
    f.visual.update(|window, cx| window.blur(cx));
    f.draw();
    let point = f.point_at(3);
    f.visual.simulate_click(point, Modifiers::default());
    f.draw();
    let field = f.field.clone();
    let focused = f.visual.update(|window, cx| field.read(cx).focus.is_focused(window));
    (focused, f.selection().1)
}

#[test]
fn a_text_area_press_takes_focus_unless_the_policy_preserves_it() {
    use crate::interaction::PointerFocusPolicy;
    let mut focus = Fixture::with("abcdef", |builder| builder.rows(2));
    assert_eq!(focus.read(|field| field.pointer_focus_policy()), PointerFocusPolicy::Focus);
    assert_eq!(press_while_unfocused(&mut focus), (true, 3), "by default a press focuses and places the caret");

    let mut keep =
        Fixture::with("abcdef", |builder| builder.rows(2).pointer_focus_policy(PointerFocusPolicy::Preserve));
    assert_eq!(
        press_while_unfocused(&mut keep),
        (false, 3),
        "a preserving area still places the caret but leaves keyboard focus where it was"
    );
}

#[test]
fn a_one_line_field_always_takes_focus_on_a_press() {
    use crate::interaction::PointerFocusPolicy;
    let mut f = Fixture::with("abcdef", |builder| builder.pointer_focus_policy(PointerFocusPolicy::Preserve));
    assert_eq!(press_while_unfocused(&mut f).0, true, "the SDK text field has no pointer-focus policy");
}

#[test]
fn the_pointer_focus_policy_changes_without_resetting_the_area() {
    use crate::interaction::PointerFocusPolicy;
    let mut f = Fixture::with("abcdef", |builder| builder.rows(2));
    let field = f.field.clone();
    f.visual
        .update(|_, cx| field.update(cx, |field, cx| field.set_pointer_focus_policy(PointerFocusPolicy::Preserve, cx)));
    assert_eq!(f.read(|field| field.pointer_focus_policy()), PointerFocusPolicy::Preserve);
    assert_eq!(f.value(), "abcdef");
}

/// SDK `TextField` commit and counters: `Commit` reports once when focus leaves after an edit, `Submit` resets the
/// baseline, and the counters count what was emitted.
#[test]
fn commit_reports_an_edit_when_focus_leaves_and_the_counters_count() {
    let commits =
        |f: &Fixture| f.events.borrow().iter().filter(|e| matches!(e, ParleyTextFieldEvent::Commit { .. })).count();
    let leave = |f: &mut Fixture| {
        f.visual.update(|window, cx| window.blur(cx));
        f.draw();
    };
    // Focus gained at construction; leaving without an edit commits nothing.
    let mut f = Fixture::new("abc");
    leave(&mut f);
    assert_eq!(commits(&f), 0, "no edit, no commit");
    assert_eq!(f.read(|field| (field.focus_count(), field.blur_count())), (1, 1));

    // An edit commits once, with the value, before the focus change.
    f.focus();
    f.keys("x");
    leave(&mut f);
    assert_eq!(commits(&f), 1);
    let events = f.events.borrow().clone();
    let at = events.iter().position(|e| matches!(e, ParleyTextFieldEvent::Commit { .. })).unwrap();
    assert_eq!(events[at], ParleyTextFieldEvent::Commit { value: f.value() });
    assert_eq!(events[at + 1], ParleyTextFieldEvent::FocusChanged { focused: false });
    assert_eq!(f.read(|field| (field.change_count(), field.focus_count(), field.blur_count())), (1, 2, 2));

    // Leaving again without a further edit reports nothing.
    f.focus();
    leave(&mut f);
    assert_eq!(commits(&f), 1);

    // Enter submits and resets the baseline, so leaving afterwards is not a commit.
    f.focus();
    f.keys("y enter");
    assert_eq!(f.read(|field| field.submit_count()), 1);
    leave(&mut f);
    assert_eq!(commits(&f), 1, "submitted, then left without further edits");

    // `set_value` while focused moves the baseline: programmatic text is not an edit.
    f.focus();
    f.visual.update(|_, cx| f.field.update(cx, |field, cx| field.set_value("fresh", cx)));
    leave(&mut f);
    assert_eq!(commits(&f), 1, "set_value is not a user edit");
}

/// The builder's `on_commit` and `on_hover_changed` callbacks, through both look-owned builders' forwarding.
#[test]
fn commit_and_hover_callbacks_reach_the_owner() {
    struct Owner {
        log: Vec<String>,
    }
    let backend = test_backend::backend();
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
    cx.update(|cx| crate::init(cx).unwrap());
    let owner = cx.new(|_| Owner { log: Vec::new() });
    let field = owner.update(&mut cx, |_, cx| {
        ParleyTextField::new("commit")
            .value("a")
            .on_commit(cx, |owner: &mut Owner, value, _| owner.log.push(format!("commit {value}")))
            .on_hover_changed(cx, |owner: &mut Owner, hovered, _| owner.log.push(format!("hover {hovered}")))
            .spawn(cx)
    });
    field.update(&mut cx, |field, cx| {
        cx.emit(ParleyTextFieldEvent::Commit { value: field.value() });
        cx.emit(ParleyTextFieldEvent::HoverChanged { hovered: true });
    });
    assert_eq!(owner.read_with(&cx, |owner, _| owner.log.clone()), ["commit a", "hover true"]);
}

#[test]
fn a_neutral_builder_draws_with_a_given_theme_or_the_sdk_default() {
    use crate::{controls::textfield::default_textfield_theme, style::PartRead};
    let cx = TestAppContext::single();
    cx.update(|cx| {
        crate::init(cx).unwrap();
        let expected = |theme: &Arc<dyn TextFieldTheme>| {
            theme.resolve_style(TextFieldState::default(), true).root().color("background")
        };
        let sdk_default = expected(&default_textfield_theme());
        assert_eq!(
            resolved_background(ParleyTextField::new("neutral"), cx),
            sdk_default,
            "no theme: the SDK's default"
        );
        // A theme from a look is an SDK theme handed in as it is.
        struct Wrapped(Arc<dyn TextFieldTheme>);
        impl TextFieldTheme for Wrapped {
            fn resolve(&self, state: TextFieldState, enabled: bool) -> crate::controls::textfield::TextFieldPalette {
                self.0.resolve(state, enabled)
            }
            fn metrics(&self) -> crate::theme::MetricTokens {
                self.0.metrics()
            }
        }
        let given: Arc<dyn TextFieldTheme> = Arc::new(Wrapped(default_textfield_theme()));
        assert!(
            Arc::ptr_eq(&ParleyTextField::new("neutral").theme(given.clone()).resolve_theme(cx), &given),
            "a given theme"
        );
        // `theme_from` resolves when the control is built, with the application as context.
        let from = resolved_background(ParleyTextField::new("neutral").theme_from(|_| default_textfield_theme()), cx);
        assert_eq!(from, sdk_default, "a theme resolved at build time");
    });
}

/// The template draws the chrome and the Parley text fills its content slot, for a one-line field and an area.
#[test]
fn a_field_and_an_area_draw_their_text_in_the_template_slot() {
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, test_backend::backend());
    cx.update(|cx| crate::init(cx).unwrap());
    for (rows, selector) in [(None, "line"), (Some(3), "area")] {
        let window = cx.open_window(size(px(WIDTH), px(160.0)), move |_, cx| {
            let field = ParleyTextField::new(selector)
                .font(test_backend::font())
                .value("hello\nworld")
                .with_template_modifier(move |root, _| root.debug_selector(move || selector.into()));
            let field = match rows {
                Some(rows) => field.rows(rows),
                None => field,
            };
            ParleyTextField::from_builder(field, cx)
        });
        let field = window.root(&mut cx).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        let drawn = field.clone();
        visual.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(160.0)), move |_, _| div().w(px(WIDTH)).child(drawn));
        let viewport = visual.update(|_, cx| field.read(cx).geometry.as_ref().expect("painted").viewport);
        assert!(viewport.size.width > px(0.0) && viewport.size.height > px(0.0), "{selector}: {viewport:?}");
        if rows.is_none() {
            let chrome = visual.debug_bounds(selector).expect("the modifier ran on the template's root");
            assert!(viewport.left() > chrome.left() && viewport.right() < chrome.right(), "{selector}");
        }
    }
}

/// `full_width` defaults to `false`, as the SDK text field and text area, so the same builder call lays out alike:
/// without it the control sizes to its content, with it the control fills its container.
#[test]
fn full_width_defaults_to_false_as_the_sdk_controls() {
    assert!(!Options::default().full_width);
    struct Host(Entity<ParleyTextField>);
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // A flex row, where a child sizes to its content unless it asks to fill.
            div().flex().w(px(CONTAINER)).child(self.0.clone())
        }
    }
    const CONTAINER: f32 = 600.0;
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, test_backend::backend());
    cx.update(|cx| crate::init(cx).unwrap());
    for rows in [None, Some(3)] {
        let mut chrome_width = |full_width: Option<bool>| {
            let window = cx.open_window(size(px(CONTAINER), px(200.0)), move |_, cx| {
                let mut builder = ParleyTextField::new("width")
                    .font(test_backend::font())
                    .value("hi")
                    .with_template_modifier(|root, _| root.debug_selector(|| "template-root".into()));
                if let Some(rows) = rows {
                    builder = builder.rows(rows);
                }
                if let Some(full_width) = full_width {
                    builder = builder.full_width(full_width);
                }
                Host(builder.spawn(cx))
            });
            let mut visual = VisualTestContext::from_window(window.into(), &cx);
            visual.run_until_parked();
            visual.update(|window, _| window.refresh());
            visual.run_until_parked();
            visual.debug_bounds("template-root").expect("painted").size.width
        };
        let (default, content, filled) = (chrome_width(None), chrome_width(Some(false)), chrome_width(Some(true)));
        assert_eq!(default, content, "rows {rows:?}: the default is the content-sized layout");
        assert_eq!(filled, px(CONTAINER), "rows {rows:?}: full_width(true) fills the container");
        assert!(content < filled, "rows {rows:?}: {content:?} should be narrower than {filled:?}");
    }
}

/// A theme change (`bump_luma_theme_revision`) invalidates the control's caches and repaints it, as the SDK text field.
#[test]
fn a_theme_revision_change_repaints_the_control() {
    use crate::theme::LumaThemeSyncExt as _;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Host(Entity<ParleyTextField>);
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().w(px(300.0)).child(self.0.clone())
        }
    }
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, test_backend::backend());
    cx.update(|cx| crate::init(cx).unwrap());
    let renders = Arc::new(AtomicUsize::new(0));
    let counted = renders.clone();
    let window = cx.open_window(size(px(300.0), px(100.0)), move |_, cx| {
        Host(
            ParleyTextField::new("theme")
                .font(test_backend::font())
                .value("hi")
                .with_template_modifier(move |root, _| {
                    counted.fetch_add(1, Ordering::SeqCst);
                    root
                })
                .spawn(cx),
        )
    });
    let mut visual = VisualTestContext::from_window(window.into(), &cx);
    let settle = |visual: &mut VisualTestContext| {
        for _ in 0..4 {
            visual.run_until_parked();
            visual.update(|window, app| window.simulate_next_frame(app));
        }
    };
    settle(&mut visual);
    let before = renders.load(Ordering::SeqCst);
    assert!(before > 0, "the field rendered");
    settle(&mut visual);
    assert_eq!(renders.load(Ordering::SeqCst), before, "an idle window does not re-render the field");
    visual.update(|_, app| app.bump_luma_theme_revision());
    settle(&mut visual);
    assert!(renders.load(Ordering::SeqCst) > before, "a theme revision change re-renders the field");
}

/// As the SDK text field, help attached to the entity gives the control a tooltip and exposes its text as the
/// accessible description; clearing it removes both.
#[test]
fn attached_help_is_the_accessible_description() {
    use crate::infra::attachments::TooltipEntityExt as _;
    use gpui::Element as _;
    let cx = TestAppContext::single();
    cx.update(|cx| {
        crate::init(cx).unwrap();
        let field = ParleyTextField::new("help").value("hi").spawn(cx).help("Your full name", cx);
        let description = |field: &Entity<ParleyTextField>, cx: &mut gpui::App| {
            field.update(cx, |field, cx| {
                let root = field.attached(div().id("probe"), cx);
                let mut node = gpui::accesskit::Node::new(Role::TextInput);
                root.write_a11y_info(&mut node);
                node.description().map(str::to_owned)
            })
        };
        assert_eq!(description(&field, cx).as_deref(), Some("Your full name"));
        let field = field.clear_tooltip(cx);
        assert_eq!(description(&field, cx), None, "clearing the help removes the description");
    });
}

/// The SDK text field's `set_overrides`, `set_font_family` and `set_template`: each changes what the control draws
/// with, and is applied on the next frame.
#[test]
fn set_overrides_font_family_and_template_change_the_control() {
    use crate::style::PartRead;
    let mut f = Fixture::new("hello");
    let background =
        |f: &mut Fixture| f.read(|field| field.style_in(TextFieldState::default()).root().color("background"));
    let before = background(&mut f);
    let red = gpui::red();
    let overrides = crate::style::lss::Overrides::new().set(
        crate::style::lss::PartId::ROOT,
        crate::style::lss::Prop::<crate::style::lss::Color>::new("background"),
        crate::style::lss_color(red),
    );
    let field = f.field.clone();
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_overrides(overrides, cx)));
    assert_eq!(background(&mut f), gpui::Hsla::from(crate::style::lss_color(red)));
    assert_ne!(background(&mut f), before);

    f.visual
        .update(|_, cx| field.update(cx, |field, cx| field.set_font_family("Noto Sans Hebrew".into(), cx)));
    assert_eq!(f.read(|field| field.font.family.to_string()), "Noto Sans Hebrew");
    assert_eq!(
        f.read(|field| field.style_in(TextFieldState::default()).root().font_family_name().to_string()),
        "Noto Sans Hebrew",
        "the chrome's font family follows too"
    );
    f.draw();

    // A new template draws the chrome from the next frame on.
    let theme = f.read(|field| field.theme.clone());
    let template: Arc<dyn ParleyFieldTemplate> = Arc::new(
        ThemedParleyFieldTemplate::new(theme)
            .with_modifiers(vec![Box::new(|root, _| root.debug_selector(|| "swapped-template".into()))]),
    );
    assert!(f.visual.debug_bounds("swapped-template").is_none());
    f.visual.update(|_, cx| field.update(cx, |field, cx| field.set_template(template, cx)));
    f.draw();
    assert!(f.visual.debug_bounds("swapped-template").is_some(), "the new template drew the chrome");
}

/// `ParleyTextFieldEventExt`: the same callbacks as the builder's, on a spawned entity.
#[test]
fn event_callbacks_register_on_the_spawned_entity() {
    struct Owner {
        log: Vec<String>,
    }
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, test_backend::backend());
    cx.update(|cx| crate::init(cx).unwrap());
    let owner = cx.new(|_| Owner { log: Vec::new() });
    let field = owner.update(&mut cx, |_, cx| {
        ParleyTextField::new("ext")
            .value("a")
            .spawn(cx)
            .on_value_changed(cx, |owner: &mut Owner, value, _| owner.log.push(format!("change {value}")))
            .on_submit(cx, |owner: &mut Owner, value, _| owner.log.push(format!("submit {value}")))
            .on_commit(cx, |owner: &mut Owner, value, _| owner.log.push(format!("commit {value}")))
            .on_focus_changed(cx, |owner: &mut Owner, focused, _| owner.log.push(format!("focus {focused}")))
            .on_hover_changed(cx, |owner: &mut Owner, hovered, _| owner.log.push(format!("hover {hovered}")))
    });
    field.update(&mut cx, |_, cx| {
        for event in [
            ParleyTextFieldEvent::ValueChanged { value: "b".into() },
            ParleyTextFieldEvent::Submit { value: "b".into() },
            ParleyTextFieldEvent::Commit { value: "b".into() },
            ParleyTextFieldEvent::FocusChanged { focused: true },
            ParleyTextFieldEvent::HoverChanged { hovered: true },
        ] {
            cx.emit(event);
        }
    });
    assert_eq!(
        owner.read_with(&cx, |owner, _| owner.log.clone()),
        ["change b", "submit b", "commit b", "focus true", "hover true"]
    );
}
