mod chrome;
mod element;
mod input;
mod layout;

use crate::controls::text::paragraph_layout::LayoutCache;
use crate::controls::text::paragraph_layout::{TextAffinity};
use std::{ops::Range, time::Duration};

use gpui::{
    App, Context, Empty, EventEmitter, Entity, FocusHandle, Focusable, IntoElement, Pixels, Point, Render,
    SharedString, Subscription, Task, Window, px,
};

use super::{TextAreaBuilder, TextAreaState, model::TextAreaModel};
use crate::controls::scrollbar::{Scrollbar, ScrollbarEvent, ScrollbarOrientation};
use crate::controls::text::select_all;
use crate::theme::observe_theme_revision;

use self::layout::TextAreaLayoutCache;
use crate::infra::label::UiText;

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum TextAreaEvent {
    ValueChanged {
        value: String,
    },
    /// Focus left and the user had changed the value. A text set by your code while focused is not an edit.
    Commit {
        value: String,
    },
    FocusChanged {
        focused: bool,
    },
    /// The pointer moved onto (`hovered`) or off the text area.
    HoverChanged {
        hovered: bool,
    },
}

#[derive(Clone, Debug)]
pub struct TextAreaDrag {
    id: SharedString,
}

impl TextAreaDrag {
    pub(crate) fn new(id: SharedString) -> Self {
        Self { id }
    }
}

impl Render for TextAreaDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Clone, Debug)]
pub struct TextAreaResizeDrag {
    id: SharedString,
}

impl TextAreaResizeDrag {
    pub(crate) fn new(id: SharedString) -> Self {
        Self { id }
    }
}

impl Render for TextAreaResizeDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub struct TextArea {
    model: TextAreaModel,
    state: TextAreaState,
    focus_handle: FocusHandle,
    change_count: usize,
    focus_count: usize,
    blur_count: usize,
    /// The value as of focus arriving or the last submit, while focused.
    value_to_commit: Option<String>,
    caret_visible: bool,
    caret_paused: bool,
    caret_epoch: usize,
    caret_task: Task<()>,
    mouse_selecting: bool,
    selection_drag_position: Option<Point<Pixels>>,
    selection_scroll_epoch: usize,
    selection_scroll_task: Task<()>,
    suppress_select_all_on_next_focus: bool,
    marked_range: Option<Range<usize>>,
    vertical_scroll: Pixels,
    layout_cache: Option<TextAreaLayoutCache>,
    /// Shaped lines, kept so an edit reshapes only what changed.
    paragraphs: LayoutCache,
    caret_affinity: TextAffinity,
    anchor_affinity: TextAffinity,
    preferred_x: Option<Pixels>,
    reveal_caret: bool,
    scrollbar: Entity<Scrollbar>,
    resize_drag_id: SharedString,
    resize_dragging: bool,
    resize_start_y: f32,
    resize_start_rows: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TextAreaEvent> for TextArea {}

impl TextArea {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> TextAreaBuilder {
        TextAreaBuilder::new(id)
    }

    /// Current wheel settings. Keyboard ownership is independent.
    pub fn scroll_interaction(&self) -> crate::interaction::ScrollInteraction {
        self.model.scroll_interaction
    }

    /// Change wheel without resetting focus, selection or position.
    pub fn set_wheel_scroll_policy(&mut self, policy: crate::interaction::WheelScrollPolicy, cx: &mut Context<Self>) {
        self.model.scroll_interaction.wheel = policy;
        cx.notify();
    }

    /// Change boundary without resetting focus, selection or position.
    pub fn set_scroll_boundary_policy(
        &mut self,
        policy: crate::interaction::ScrollBoundaryPolicy,
        cx: &mut Context<Self>,
    ) {
        self.model.scroll_interaction.boundary = policy;
        cx.notify();
    }

    /// Change focus_scope without resetting focus, selection or position.
    pub fn set_wheel_focus_scope(&mut self, policy: crate::interaction::WheelFocusScope, cx: &mut Context<Self>) {
        self.model.scroll_interaction.focus_scope = policy;
        cx.notify();
    }

    pub(crate) fn from_builder(builder: TextAreaBuilder, cx: &mut Context<Self>) -> Self {
        let mut state = TextAreaState { cursor: builder.model.value.chars().count(), ..Default::default() };
        let initial_rows = builder.model.rows.max(1);
        let resize_drag_id = format!("{}-resize", builder.model.id).into();

        let scrollbar = Scrollbar::new(format!("{}-scrollbar", builder.model.id))
            .orientation(ScrollbarOrientation::Vertical)
            .spawn(cx);
        let subscriptions = vec![cx.subscribe(&scrollbar, |this, _, event: &ScrollbarEvent, cx| {
            if let ScrollbarEvent::ValueChanged { value } = event {
                this.vertical_scroll = px(*value);
                this.clamp_vertical_scroll_to_cache();
                cx.notify();
            }
        })];

        let mut this = Self {
            model: builder.model,
            state,
            focus_handle: cx.focus_handle().tab_stop(true),
            change_count: 0,
            focus_count: 0,
            blur_count: 0,
            value_to_commit: None,
            caret_visible: false,
            caret_paused: false,
            caret_epoch: 0,
            caret_task: Task::ready(()),
            mouse_selecting: false,
            selection_drag_position: None,
            selection_scroll_epoch: 0,
            selection_scroll_task: Task::ready(()),
            suppress_select_all_on_next_focus: false,
            marked_range: None,
            vertical_scroll: px(0.0),
            layout_cache: None,
            paragraphs: LayoutCache::default(),
            caret_affinity: TextAffinity::Downstream,
            anchor_affinity: TextAffinity::Downstream,
            preferred_x: None,
            reveal_caret: false,
            scrollbar,
            resize_drag_id,
            resize_dragging: false,
            resize_start_y: 0.0,
            resize_start_rows: initial_rows,
            _subscriptions: subscriptions,
        };
        state.clamp_cursor(this.model.value.chars().count());
        this.state = state;
        this.focus_handle = this.focus_handle.clone().tab_stop(this.model.enabled);
        this.recompute_invalid();
        this._subscriptions.push(observe_theme_revision(cx, |this, cx| {
            this.layout_cache = None;
            cx.notify();
        }));
        this
    }

    pub fn value(&self) -> String {
        self.model.value.to_string()
    }

    pub fn state(&self) -> TextAreaState {
        self.state
    }

    pub fn change_count(&self) -> usize {
        self.change_count
    }

    pub fn focus_count(&self) -> usize {
        self.focus_count
    }

    pub fn blur_count(&self) -> usize {
        self.blur_count
    }

    pub fn is_focused(&self) -> bool {
        self.state.focused
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.model.enabled == enabled {
            return;
        }

        self.model.enabled = enabled;
        self.focus_handle = self.focus_handle.clone().tab_stop(enabled);
        if !enabled {
            if self.state.hovered {
                self.state.set_hovered(false);
                cx.emit(TextAreaEvent::HoverChanged { hovered: false });
            }
            self.mouse_selecting = false;
            self.stop_selection_autoscroll();
        }
        cx.notify();
    }

    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.reset_affinity();
        self.model.value = super::super::stacked::normalize(&value.into()).into();
        if self.value_to_commit.is_some() {
            self.value_to_commit = Some(self.model.value.to_string());
        }
        self.state.cursor = self.model.value.chars().count();
        self.state.clear_selection();
        self.state.preferred_column = None;
        self.marked_range = None;
        self.recompute_invalid();
        self.ensure_cursor_visible();
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<UiText>, cx: &mut Context<Self>) {
        self.model.placeholder = placeholder.into();
        cx.notify();
    }

    /// Replace or clear the accessible name in place.
    pub fn set_aria_label(&mut self, label: Option<UiText>, cx: &mut Context<Self>) {
        self.model.aria_label = label;
        cx.notify();
    }

    pub fn set_clean_on_escape(&mut self, clean_on_escape: bool, cx: &mut Context<Self>) {
        self.model.clean_on_escape = clean_on_escape;
        cx.notify();
    }

    pub fn set_max_clipboard_paste_bytes(&mut self, max_bytes: Option<usize>, cx: &mut Context<Self>) {
        self.model.max_clipboard_paste_bytes = max_bytes;
        cx.notify();
    }

    pub fn set_validator(&mut self, validator: Option<super::model::Validator>, cx: &mut Context<Self>) {
        self.model.validator = validator;
        self.recompute_invalid();
        cx.notify();
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn super::TextAreaTemplate>, cx: &mut Context<Self>) {
        if let Some(theme) = template.theme() {
            self.model.theme = theme;
        }
        self.model.template = template;
        self.layout_cache = None;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: std::sync::Arc<dyn super::TextAreaTheme>, cx: &mut Context<Self>) {
        self.model.theme = theme;
        self.layout_cache = None;
        cx.notify();
    }

    /// Replace this area's style overrides (#433).
    pub fn set_overrides(&mut self, overrides: crate::style::lss::Overrides, cx: &mut Context<Self>) {
        self.model.overrides = overrides;
        self.layout_cache = None;
        cx.notify();
    }

    fn sync_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        let focused = self.focus_handle.is_focused(window);
        if self.state.focused == focused {
            return;
        }

        self.state.set_focused(focused);

        if focused {
            let keyboard_focus = window.last_input_was_keyboard();
            if self.model.select_all_on_tab_focus && keyboard_focus && !self.suppress_select_all_on_next_focus {
                select_all(&mut self.state, self.model.value.chars().count());
            }
            self.state.preferred_column = None;
            self.state.set_focus_visible(true);
            self.focus_count += 1;
            self.value_to_commit = Some(self.model.value.to_string());
            cx.emit(TextAreaEvent::FocusChanged { focused: true });
            self.start_caret_blink(cx);
        } else {
            if !self.mouse_selecting {
                self.stop_selection_autoscroll();
            }
            // A composition ends with the focus; its text stays.
            self.marked_range = None;
            if self.model.select_all_on_tab_focus {
                self.state.clear_selection();
                self.state.cursor = self.model.value.chars().count();
            }
            self.blur_count += 1;
            if self.value_to_commit.take().is_some_and(|before| before != self.model.value.as_ref()) {
                cx.emit(TextAreaEvent::Commit { value: self.model.value.to_string() });
            }
            cx.emit(TextAreaEvent::FocusChanged { focused: false });
            self.stop_caret_blink(cx);
        }

        self.suppress_select_all_on_next_focus = false;
        cx.notify();
    }

    fn next_caret_epoch(&mut self) -> usize {
        self.caret_epoch += 1;
        self.caret_epoch
    }

    fn start_caret_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_paused = false;
        self.caret_visible = true;
        cx.notify();

        let epoch = self.next_caret_epoch();
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.tick_caret_blink(epoch, cx));
            }
        });
    }

    fn stop_caret_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_epoch = 0;
        self.caret_paused = false;
        self.caret_visible = false;
        cx.notify();
    }

    fn pause_caret_blink(&mut self, cx: &mut Context<Self>) {
        if !self.state.focused {
            return;
        }

        self.caret_paused = true;
        self.caret_visible = true;
        cx.notify();

        let epoch = self.next_caret_epoch();
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    this.caret_paused = false;
                    this.tick_caret_blink(epoch, cx);
                });
            }
        });
    }

    fn tick_caret_blink(&mut self, epoch: usize, cx: &mut Context<Self>) {
        if !self.state.focused {
            self.caret_visible = false;
            return;
        }

        if self.caret_paused || epoch != self.caret_epoch {
            self.caret_visible = true;
            return;
        }

        self.caret_visible = !self.caret_visible;
        cx.notify();

        let epoch = self.next_caret_epoch();
        self.caret_task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.tick_caret_blink(epoch, cx));
            }
        });
    }

    fn recompute_invalid(&mut self) {
        let invalid = self.model.validator.as_ref().is_some_and(|validate| !validate(self.model.value.as_ref()));
        self.state.set_invalid(invalid);
    }

    fn emit_change(&mut self, cx: &mut Context<Self>) {
        self.reset_affinity();
        self.change_count += 1;
        cx.emit(TextAreaEvent::ValueChanged { value: self.model.value.to_string() });
    }
}

impl Focusable for TextArea {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn wheel_policy_dispatch_matrix() {
    crate::interaction_tests::matrix(
        |policy, cx| {
            TextAreaBuilder::new("matrix-textarea")
                .value((0..100).map(|i| format!("line {i}\n")).collect::<String>())
                .rows(4)
                .wheel_scroll_policy(policy.wheel)
                .scroll_boundary_policy(policy.boundary)
                .spawn(cx)
        },
        |view, _cx| view.vertical_scroll.as_f32(),
        |view, cx| {
            view.vertical_scroll = px(100_000.0);
            view.clamp_vertical_scroll_to_cache();
            cx.notify();
        },
    );
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn scrollbar_focus_does_not_allow_ancestor_text_editing() {
    let mut app = gpui::TestAppContext::single();
    let (editor, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(TextAreaBuilder::new("scrollbar-key-owner").value("line\n".repeat(40)).rows(3), cx)
    });
    cx.run_until_parked();
    let original = cx.update(|window, app| {
        let view = editor.read(app);
        let focus = view.scrollbar.read(app).focus_handle(app);
        let original = view.model.value.clone();
        focus.focus(window, app);
        original
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    cx.update(|window, app| {
        let view = editor.read(app);
        assert!(view.scrollbar.read(app).focus_handle(app).is_focused(window));
        assert_eq!(view.model.value, original);
        let focus = view.focus_handle.clone();
        focus.focus(window, app);
    });
    cx.run_until_parked();
    // The chord selects text; only the focused resize grip changes the rows.
    cx.simulate_keystrokes("alt-shift-up");
    cx.update(|window, app| {
        let view = editor.read(app);
        assert_eq!(view.model.rows, 3);
        assert!(view.state.has_selection());
        // The grip is the tab stop before the area's first, found by going back around.
        window.focus_prev(app);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    cx.update(|window, app| {
        assert_eq!(editor.read(app).model.rows, 4);
        let focus = editor.read(app).focus_handle.clone();
        focus.focus(window, app);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    cx.update(|_, app| assert_ne!(editor.read(app).model.value, original));
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn the_text_end_shortcuts_cross_lines_and_extend_with_shift() {
    let text = "one\ntwo\nthree";
    let mut app = gpui::TestAppContext::single();
    let (editor, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(TextAreaBuilder::new("text-ends").value(text).rows(3), cx)
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        let focus = editor.read(app).focus_handle.clone();
        focus.focus(window, app);
    });
    cx.run_until_parked();
    let mac = cx.update(|_, app| app.platform_info().is_mac());
    let [start, end, extend_start] = if mac {
        ["cmd-up", "cmd-down", "cmd-shift-up"]
    } else {
        ["ctrl-home", "ctrl-end", "ctrl-shift-home"]
    };
    for (keys, expected) in [
        (start, (0, 0)),
        (end, (text.len(), text.len())),
        ("home", (text.len() - "three".len(), text.len() - "three".len())),
        (extend_start, (text.len() - "three".len(), 0)),
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let (anchor, caret) = cx.update(|_, app| editor.read(app).positions());
        assert_eq!((anchor.byte_index, caret.byte_index), expected, "{keys}");
    }
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn shaped_lines_reuse_and_invalidate_on_editing_and_style_changes() {
    use std::sync::Arc;

    let mut app = gpui::TestAppContext::single();
    let (editor, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(TextAreaBuilder::new("layout-reuse").value("Unicode é中🙂\n".repeat(40)).rows(3), cx)
    });
    cx.run_until_parked();
    let mut previous = cx.update(|_, app| editor.read(app).layout_cache.as_ref().unwrap().geometry.layout.clone());
    editor.update(cx, |view, cx| {
        view.state.cursor = 2;
        view.vertical_scroll = px(20.0);
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let cache = editor.read(app).layout_cache.as_ref().unwrap();
        assert!(Arc::ptr_eq(&previous, &cache.geometry.layout));
    });

    // Each change reaches prepaint through the real control, rather than testing the key in isolation.
    for change in 0..10 {
        editor.update(cx, |view, cx| {
            match change {
                0 => view.model.value = "changed é中🙂\n".repeat(40).into(),
                1 => view.marked_range = Some(0..3),
                2 => view.state.selection_anchor = Some(0),
                3..=9 => {
                    use crate::style::PartRead;
                    use crate::style::lss::{Color, Overrides, PartId, Prop};
                    let base = view.model.theme.resolve_style(view.state, view.model.enabled);
                    let (root, text) = (base.root(), base.root().typography(14.0, 20.0));
                    let color = |name: &'static str, value| (Prop::<Color>::new(name), crate::style::lss_color(value));
                    let mut overrides =
                        Overrides::new().set(PartId::ROOT, Prop::<f32>::new("font_size"), text.size + 2.0);
                    if change >= 4 {
                        overrides = overrides.set(PartId::ROOT, Prop::<f32>::new("font_weight"), 700.0);
                    }
                    if change >= 5 {
                        let (prop, value) = color("foreground", gpui::red());
                        overrides = overrides.set(PartId::ROOT, prop, value);
                    }
                    if change >= 6 {
                        let (prop, value) = color("selection_foreground", gpui::blue());
                        overrides = overrides.set(PartId::ROOT, prop, value);
                    }
                    if change >= 7 {
                        overrides =
                            overrides.set(PartId::ROOT, Prop::<f32>::new("padding_x"), root.number("padding_x") + 20.0);
                    }
                    if change >= 8 {
                        overrides = overrides.set(
                            PartId::ROOT,
                            Prop::<std::sync::Arc<str>>::new("font_family"),
                            std::sync::Arc::<str>::from("monospace"),
                        );
                    }
                    if change >= 9 {
                        overrides =
                            overrides.set(PartId::ROOT, Prop::<f32>::new("line_height"), text.line_height + 5.0);
                    }
                    view.model.overrides = overrides;
                }
                _ => unreachable!(),
            }
            cx.notify();
        });
        cx.run_until_parked();
        let current = cx.update(|_, app| editor.read(app).layout_cache.as_ref().unwrap().geometry.layout.clone());
        if matches!(change, 1 | 2 | 5 | 6) {
            assert!(Arc::ptr_eq(&previous, &current), "decoration change {change} must preserve geometry");
        } else {
            assert!(!Arc::ptr_eq(&previous, &current), "geometry change {change} must reshape");
        }
        previous = current;
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.update(|_, app| {
            assert!(Arc::ptr_eq(&previous, &editor.read(app).layout_cache.as_ref().unwrap().geometry.layout))
        });
    }
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn wrapping_shapes_logical_lines_once_and_selection_decorates_only_visible_lines() {
    use gpui::prelude::*;
    use std::sync::Arc;

    let mut app = gpui::TestAppContext::single();
    let value = "office e\u{301} é中🙂 العربية ".repeat(100);
    let (editor, cx) = app.add_window_view(|_, cx| {
        TextArea::from_builder(
            TextAreaBuilder::new("shape-counts")
                .value(value.clone())
                .rows(3)
                .with_template_modifier(|control, _| control.w(px(180.0)))
                .overrides(
                    crate::style::lss::Overrides::new()
                        .set(
                            crate::style::lss::PartId::ROOT,
                            crate::style::lss::Prop::<crate::style::lss::Color>::new("foreground"),
                            crate::style::lss_color(gpui::red()),
                        )
                        .set(
                            crate::style::lss::PartId::ROOT,
                            crate::style::lss::Prop::<crate::style::lss::Color>::new("selection_foreground"),
                            crate::style::lss_color(gpui::blue()),
                        ),
                ),
            cx,
        )
    });
    cx.run_until_parked();
    let initial = cx.update(|_, app| {
        let cache = editor.read(app).layout_cache.as_ref().unwrap();
        assert!(cache.geometry.layout.size().height > cache.metrics.line_height * 10., "fixture must wrap");
        assert!(cache.metrics.text_viewport.size.width < px(180.), "template modifier controls live width");
        assert_eq!(cache.geometry.layout.source(), value);
        cache.geometry.layout.clone()
    });
    editor.update(cx, |view, cx| {
        view.model.value = format!("{}z", view.model.value).into();
        cx.notify();
    });
    cx.run_until_parked();
    let geometry = cx.update(|_, app| editor.read(app).layout_cache.as_ref().unwrap().geometry.layout.clone());
    assert!(!Arc::ptr_eq(&initial, &geometry));

    for end in [2, 5, 9] {
        editor.update(cx, |view, cx| {
            view.state.selection_anchor = Some(0);
            view.state.cursor = end;
            view.marked_range = Some(0..end);
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, app| {
            let cache = editor.read(app).layout_cache.as_ref().unwrap();
            assert!(Arc::ptr_eq(&geometry, &cache.geometry.layout), "selection and IME must preserve wrapping");
            let underlines = window.painted_underlines();
            assert!(!underlines.is_empty(), "IME underline must reach paint");
            assert!(
                underlines.iter().all(|underline| {
                    // The closure's color goes through the style language, which may drift a float.
                    let (a, b) = (underline.color.to_rgb(), gpui::blue().to_rgb());
                    [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)].iter().all(|(x, y)| (x - y).abs() < 1e-3)
                }),
                "selected composition must use the selection foreground"
            );
        });
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.update(|_, app| assert!(Arc::ptr_eq(&geometry, &editor.read(app).geometry().unwrap().layout)));
    }
    editor.update(cx, |view, cx| {
        view.model.overrides = crate::style::lss::Overrides::new()
            .set(
                crate::style::lss::PartId::ROOT,
                crate::style::lss::Prop::<crate::style::lss::Color>::new("foreground"),
                crate::style::lss_color(gpui::red()),
            )
            .set(
                crate::style::lss::PartId::ROOT,
                crate::style::lss::Prop::<crate::style::lss::Color>::new("selection_foreground"),
                crate::style::lss_color(gpui::green()),
            );
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        assert!(Arc::ptr_eq(&geometry, &editor.read(app).layout_cache.as_ref().unwrap().geometry.layout));
        let underlines = window.painted_underlines();
        assert!(!underlines.is_empty());
        assert!(
            underlines.iter().all(|underline| {
                let (a, b) = (underline.color.to_rgb(), gpui::green().to_rgb());
                [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)].iter().all(|(x, y)| (x - y).abs() < 1e-3)
            }),
            "selection foreground changes must refresh painted decorations"
        );
    });
    editor.update(cx, |view, cx| {
        view.state.selection_anchor = None;
        view.marked_range = None;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        let cache = editor.read(app).layout_cache.as_ref().unwrap();
        assert!(Arc::ptr_eq(&geometry, &cache.geometry.layout));
        assert!(window.painted_underlines().is_empty(), "unmarking must remove the underline");
    });
}

#[cfg(all(test, feature = "test-support"))]
mod perf_tests;

#[cfg(all(test, feature = "test-support"))]
mod paragraph_tests;

/// A press in the area with the focus left where it was, or taken, under `policy`: whether the area then has keyboard
/// focus, and where the caret went.
#[cfg(all(test, feature = "test-support"))]
fn press_while_unfocused(policy: crate::interaction::PointerFocusPolicy) -> (bool, usize) {
    use gpui::{Modifiers, point, px};
    let mut app = gpui::TestAppContext::single();
    let (editor, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(
            TextAreaBuilder::new("pointer-focus").value("hello world").rows(3).pointer_focus_policy(policy),
            cx,
        )
    });
    cx.run_until_parked();
    cx.update(|window, app| window.blur(app));
    cx.run_until_parked();
    cx.simulate_click(point(px(60.0), px(20.0)), Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, app| {
        let area = editor.read(app);
        (area.focus_handle.is_focused(window), area.state.cursor)
    })
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn a_press_takes_keyboard_focus_unless_the_policy_preserves_it() {
    use crate::interaction::PointerFocusPolicy;
    let (focused, _) = press_while_unfocused(PointerFocusPolicy::Focus);
    assert!(focused, "by default a press focuses the area");

    // `Preserve` runs the press (the caret still moves) but leaves keyboard focus where it was. GPUI focuses a
    // pressed focusable element unless the press is marked handled first, so the policy has to claim the press.
    let (focused, cursor) = press_while_unfocused(PointerFocusPolicy::Preserve);
    assert!(!focused, "a preserving area does not take keyboard focus");
    assert!(
        cursor > 0 && cursor < "hello world".chars().count(),
        "but the press still placed the caret: {cursor}"
    );
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn losing_focus_ends_the_composition_and_keeps_its_text() {
    use gpui::EntityInputHandler as _;

    let mut app = gpui::TestAppContext::single();
    app.update(|cx| crate::init(cx).unwrap());
    let (area, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        TextArea::from_builder(TextAreaBuilder::new("composition-blur"), cx)
    });
    cx.update(|window, app| {
        let focus = area.read(app).focus_handle.clone();
        focus.focus(window, app);
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        area.update(app, |area, cx| area.replace_and_mark_text_in_range(None, "\u{b4}", None, window, cx))
    });
    cx.run_until_parked();
    cx.update(|_, app| assert!(area.read(app).marked_range.is_some()));

    cx.update(|window, app| window.blur(app));
    cx.run_until_parked();
    cx.update(|_, app| {
        let area = area.read(app);
        assert_eq!(area.marked_range, None);
        assert_eq!(area.model.value.as_ref(), "\u{b4}");
    });
}
