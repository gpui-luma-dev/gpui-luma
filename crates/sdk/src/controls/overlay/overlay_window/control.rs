use gpui::{
    anchored, deferred, point, Anchor, App, Context, DragMoveEvent, EventEmitter, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, Render, SharedString, Size, Subscription,
    Window, div, prelude::*, px,
};

use super::{
    OverlayWindowBuilder, OverlayWindowEvent, OverlayWindowMode, OverlayWindowPosition, OverlayWindowRenderModel,
    OverlayWindowTemplateHandlers, OverlayWindowTemplateParts,
};
use super::model::ThemeInvalidator;
use crate::focus::{EscapeFocus, NextFocus, PreviousFocus};
use crate::infra::{label::ReadingDirection, popup_placement::LayoutDirection};
use crate::style::PartRead;
use crate::style::lss::PartView;
use crate::infra::popup_dismiss::PopupDismiss;
use crate::theme::observe_theme_revision;

#[derive(Clone)]
struct OverlayWindowHeaderDrag {
    id: SharedString,
}

impl Render for OverlayWindowHeaderDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

pub struct OverlayWindowControl {
    model: super::OverlayWindowModel,
    focus_handle: FocusHandle,
    tab_end: FocusHandle,
    shell_bounds: Option<gpui::Bounds<Pixels>>,
    restore_focus: Option<FocusHandle>,
    pending_focus: bool,
    pending_focus_restore: bool,
    dragging: Option<OverlayWindowDragState>,
    theme_children: Vec<ThemeInvalidator>,
    focus_out: Option<Subscription>,
}

#[derive(Clone, Copy)]
struct OverlayWindowDragState {
    pointer_origin: Point<Pixels>,
    overlay_origin: Point<Pixels>,
}

impl EventEmitter<OverlayWindowEvent> for OverlayWindowControl {}

impl OverlayWindowControl {
    pub(crate) fn from_builder(builder: OverlayWindowBuilder, cx: &mut Context<Self>) -> Self {
        observe_theme_revision(cx, |this, cx| {
            this.invalidate_theme_children(cx);
            cx.notify();
        })
        .detach();

        Self {
            focus_handle: cx.focus_handle().tab_index(isize::MIN).tab_stop(true),
            tab_end: cx.focus_handle().tab_index(isize::MAX).tab_stop(true),
            shell_bounds: None,
            pending_focus: builder.model.open,
            model: builder.model,
            restore_focus: None,
            pending_focus_restore: false,
            dragging: None,
            theme_children: builder.theme_children,
            focus_out: None,
        }
    }

    fn invalidate_theme_children(&self, cx: &mut Context<Self>) {
        for child in &self.theme_children {
            child.invalidate(cx);
        }
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.open_from(None, cx);
    }

    pub fn open_from(&mut self, opener: Option<FocusHandle>, cx: &mut Context<Self>) {
        if !self.model.open || opener.is_some() {
            self.restore_focus = opener;
        }
        if self.model.open {
            return;
        }
        self.model.open = true;
        self.pending_focus = true;
        self.pending_focus_restore = false;
        cx.emit(OverlayWindowEvent::OpenChanged { open: true });
        cx.notify();
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.model.open {
            return;
        }
        self.model.open = false;
        self.pending_focus = false;
        self.pending_focus_restore = self.restore_focus.is_some();
        self.dragging = None;
        cx.emit(OverlayWindowEvent::OpenChanged { open: false });
        cx.emit(OverlayWindowEvent::Dismiss);
        cx.notify();
    }

    /// Rebind the shell without replacing the open dialog or its hosted controls.
    pub fn set_template(&mut self, template: std::sync::Arc<dyn super::OverlayWindowTemplate>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: OverlayWindowMode, cx: &mut Context<Self>) {
        self.model.mode = mode;
        cx.notify();
    }

    pub fn set_position(&mut self, position: OverlayWindowPosition, cx: &mut Context<Self>) {
        self.model.position = position;
        cx.notify();
    }

    pub fn set_dismiss(&mut self, dismiss: PopupDismiss, cx: &mut Context<Self>) {
        self.model.dismiss = Some(dismiss);
        cx.notify();
    }

    pub fn set_draggable(&mut self, draggable: bool, cx: &mut Context<Self>) {
        self.model.draggable = draggable;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.model.open
    }

    fn render_model<'a>(&'a self, window: &Window, cx: &App) -> OverlayWindowRenderModel<'a> {
        OverlayWindowRenderModel {
            id: &self.model.id,
            mode: self.model.mode,
            position: self.model.position,
            dismiss: self.model.dismiss(),
            draggable: self.model.draggable,
            width: self.model.width,
            focused: self.focus_handle.contains_focused(window, cx),
            content: &self.model.content,
        }
    }

    fn handle_focus_out(&mut self, _: gpui::FocusOutEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.mode == OverlayWindowMode::Modeless
            && self.model.dismiss().focus_loss
            && window.is_window_active()
        {
            self.dismiss(cx);
        }
    }

    fn handle_shell_mouse_down(&mut self, _event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.contains_focused(window, cx) {
            self.focus_handle.focus(window, cx);
        }
        cx.stop_propagation();
    }

    fn handle_shell_mouse_down_out(&mut self, _event: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.model.mode == OverlayWindowMode::Modeless && self.model.dismiss().click_outside {
            self.dismiss(cx);
        }
    }

    fn handle_backdrop_mouse_down(&mut self, _event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        cx.stop_propagation();
        if self.model.dismiss().click_outside {
            self.dismiss(cx);
        }
    }

    fn handle_header_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        if !self.model.draggable {
            return;
        }

        if let Some(bounds) = self.shell_bounds {
            self.dragging =
                Some(OverlayWindowDragState { pointer_origin: event.position, overlay_origin: bounds.origin });
        }
    }

    fn handle_drag_move(
        &mut self,
        event: &DragMoveEvent<OverlayWindowHeaderDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.drag(cx).id != self.model.id {
            return;
        }
        let Some(dragging) = self.dragging else {
            return;
        };
        let delta = event.event.position - dragging.pointer_origin;
        self.move_to(dragging.overlay_origin + delta, window, cx);
    }

    fn move_to(&mut self, origin: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if !self.model.open || !self.model.draggable {
            return;
        }
        let Some(bounds) = self.shell_bounds else { return };
        let resolved = self.model.template.resolve_style(self.model.mode);
        self.model.position = OverlayWindowPosition::Absolute(clamp_overlay_window_origin(
            origin,
            window.viewport_size(),
            bounds.size,
            px(resolved.root().number("window_margin")),
        ));
        cx.notify();
    }

    fn handle_mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging.take().is_some() {
            cx.notify();
        }
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.model.draggable
            && self.dragging.is_none()
            && key.modifiers == (gpui::Modifiers { alt: true, shift: true, ..Default::default() })
            && let Some(bounds) = self.shell_bounds
        {
            let (x, y) = match key.key.as_str() {
                "left" => (-10., 0.),
                "right" => (10., 0.),
                "up" => (0., -10.),
                "down" => (0., 10.),
                _ => return,
            };
            self.move_to(bounds.origin + point(px(x), px(y)), window, cx);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key.as_str() == "escape" && self.model.dismiss().escape {
            window.prevent_default();
            cx.stop_propagation();
            self.dismiss(cx);
        }
    }

    fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_out.is_none() {
            self.focus_out = Some(cx.on_focus_out(&self.focus_handle, window, Self::handle_focus_out));
        }
        if self.pending_focus && self.model.open {
            self.pending_focus = false;
            if self.restore_focus.is_none() {
                self.restore_focus = window.focused(cx);
            }
            if !self.focus_handle.contains_focused(window, cx) {
                self.focus_handle.focus(window, cx);
            }
        }
        if self.pending_focus_restore && !self.model.open {
            self.pending_focus_restore = false;
            if let Some(opener) = self.restore_focus.take()
                && (window.focused(cx).is_none() || self.focus_handle.contains_focused(window, cx))
            {
                opener.focus(window, cx);
            }
        }
    }

    // The shell and end marker bracket the modal's tab group. Wrap before focus
    // reaches the background, even when there are no focusable children.
    fn cycle_focus(&self, reverse: bool, window: &mut Window, cx: &mut App) {
        if reverse {
            if !self.focus_handle.is_focused(window) {
                window.focus_prev(cx);
            }
            if self.focus_handle.is_focused(window) {
                self.tab_end.focus(window, cx);
                window.focus_prev(cx);
            }
        } else {
            window.focus_next(cx);
            if self.tab_end.is_focused(window) {
                self.focus_handle.focus(window, cx);
                window.focus_next(cx);
            }
        }
        if self.tab_end.is_focused(window) || !self.focus_handle.contains_focused(window, cx) {
            self.focus_handle.focus(window, cx);
        }
    }

    fn dialog_shell(&self, shell: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        shell
            .track_focus(&self.focus_handle)
            .role(gpui::Role::Dialog)
            .when(self.model.draggable, |shell| {
                let owner = cx.weak_entity();
                shell
                    .aria_keyshortcuts("Alt+Shift+ArrowLeft Alt+Shift+ArrowRight Alt+Shift+ArrowUp Alt+Shift+ArrowDown")
                    .on_a11y_action(gpui::AccessibleAction::ScrollToPoint, move |data, window, cx| {
                        let Some(gpui::accesskit::ActionData::ScrollToPoint(target)) = data else {
                            return;
                        };
                        // AccessKit reports physical window coordinates. Layout uses logical pixels.
                        let scale = window.scale_factor();
                        let (x, y) = (target.x as f32 / scale, target.y as f32 / scale);
                        if x.is_finite() && y.is_finite() {
                            let _ = owner.update(cx, |dialog, cx| dialog.move_to(point(px(x), px(y)), window, cx));
                        }
                    })
            })
            .when_some(self.model.aria_label.as_ref(), |shell, text| shell.aria_label(text.resolve(cx)))
            .when_some(self.model.aria_description.as_ref(), |shell, text| shell.aria_description(text.resolve(cx)))
            .tab_group()
            .key_context("LumaFocus")
            .when(self.model.mode == OverlayWindowMode::Modeless, |shell| {
                shell
                    .on_action(|_: &NextFocus, window, cx| window.focus_next(cx))
                    .on_action(|_: &PreviousFocus, window, cx| window.focus_prev(cx))
            })
            .on_action(cx.listener(|this, _: &EscapeFocus, _, cx| {
                if this.model.dismiss().escape {
                    this.dismiss(cx);
                } else {
                    cx.propagate();
                }
            }))
            .when(self.model.mode == OverlayWindowMode::Modal, |shell| {
                shell
                    .a11y_synthetic_children(|tree| tree.parent_node().set_modal())
                    .capture_action(cx.listener(|this, _: &NextFocus, window, cx| {
                        this.cycle_focus(false, window, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &PreviousFocus, window, cx| {
                        this.cycle_focus(true, window, cx);
                        cx.stop_propagation();
                    }))
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.key.as_str() == "tab" && key.modifiers.is_subset_of(&gpui::Modifiers::shift()) {
                            this.cycle_focus(key.modifiers.shift, window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }))
                    .child(div().absolute().track_focus(&self.tab_end))
            })
    }
}

impl Focusable for OverlayWindowControl {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OverlayWindowControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_focus(window, cx);

        if !self.model.open {
            return div().into_any_element();
        }

        let resolved = self.model.template.resolve_style(self.model.mode);
        let look = resolved.root();
        let model = self.render_model(window, cx);
        let header_drag_handle = self.model.draggable.then(|| {
            div()
                .id("drag-header")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(look.number("drag_header_height")))
                .occlude()
                .cursor_grab()
                .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_header_mouse_down))
                .on_drag(OverlayWindowHeaderDrag { id: self.model.id.clone() }, |drag, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| drag.clone())
                })
                .into_any_element()
        });

        let shell = self.model.template.render(
            &model,
            look,
            OverlayWindowTemplateParts {
                header_drag_handle,
                handlers: OverlayWindowTemplateHandlers {
                    key_down: Box::new(cx.listener(Self::handle_key_down)),
                    header_mouse_down: Box::new(cx.listener(Self::handle_header_mouse_down)),
                    shell_mouse_down: Box::new(cx.listener(Self::handle_shell_mouse_down)),
                    shell_mouse_down_out: Box::new(cx.listener(Self::handle_shell_mouse_down_out)),
                },
            },
            window,
            cx,
        );

        let shell = self.dialog_shell(shell, cx).occlude().on_drag_move(cx.listener(Self::handle_drag_move));
        let viewport = window.viewport_size();
        let position = self.model.position;
        let direction = ReadingDirection::of(cx);
        let backdrop = look.color("backdrop");
        let owner = cx.entity();
        // Place the shell from this frame's layout so the first click can't move its target.
        let placed = gpui::canvas(
            move |_, window, cx| {
                let mut shell = shell.into_any_element();
                let size = shell.layout_as_root(
                    Size { width: gpui::AvailableSpace::MaxContent, height: gpui::AvailableSpace::MaxContent },
                    window,
                    cx,
                );
                let origin = resolve_overlay_window_origin(position, direction, viewport, resolved.root(), size);
                owner.update(cx, |this, _| this.shell_bounds = Some(gpui::Bounds::new(origin, size)));
                shell.prepaint_at(origin, window, cx);
                shell
            },
            |_, mut shell, window, cx| shell.paint(window, cx),
        )
        .absolute()
        .inset_0();
        let layer = div()
            .id((self.model.id.clone(), 0usize))
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .when(self.model.mode == OverlayWindowMode::Modal, |layer| {
                layer
                    .on_scroll(|_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .bg(backdrop)
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_backdrop_mouse_down)),
                    )
            })
            .when(self.dragging.is_some(), |layer| layer.child(div().absolute().inset_0().occlude()))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .child(placed);
        let overlay = anchored()
            .snap_to_window_with_margin(px(0.0))
            .anchor(Anchor::TopLeft)
            .position(point(px(0.0), px(0.0)))
            .child(layer);
        div().child(deferred(overlay).with_priority(10)).into_any_element()
    }
}

fn resolve_overlay_window_origin(
    position: OverlayWindowPosition,
    direction: LayoutDirection,
    viewport: Size<Pixels>,
    look: PartView<'_>,
    size: Size<Pixels>,
) -> Point<Pixels> {
    use OverlayWindowPosition::*;
    let inset = px(look.number("viewport_padding"));
    let x = viewport.width - size.width;
    let y = viewport.height - size.height;
    let left = inset;
    let right = x - inset;
    let (start, end) = match direction {
        LayoutDirection::LeftToRight => (left, right),
        LayoutDirection::RightToLeft => (right, left),
    };
    let origin = match position {
        Center => point(x * 0.5, y * 0.5),
        Top => point(x * 0.5, inset),
        Bottom => point(x * 0.5, y - inset),
        Start => point(start, y * 0.5),
        End => point(end, y * 0.5),
        Left => point(left, y * 0.5),
        Right => point(right, y * 0.5),
        TopLeft => point(left, inset),
        TopRight => point(right, inset),
        BottomLeft => point(left, y - inset),
        BottomRight => point(right, y - inset),
        Absolute(origin) => origin,
    };
    clamp_overlay_window_origin(origin, viewport, size, px(look.number("window_margin")))
}

fn clamp_overlay_window_origin(
    origin: Point<Pixels>,
    viewport: Size<Pixels>,
    size: Size<Pixels>,
    inset: Pixels,
) -> Point<Pixels> {
    let max_x = (viewport.width - size.width - inset).max(inset);
    let max_y = (viewport.height - size.height - inset).max(inset);
    point(origin.x.clamp(inset, max_x), origin.y.clamp(inset, max_y))
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    #[test]
    fn placement_and_drag_clamp_use_the_resolved_look() {
        use crate::style::lss::{Overrides, PartId, Prop};
        let root = PartId::ROOT;
        let overrides = Overrides::new()
            .set(root, Prop::<f32>::new("min_width"), 100.0)
            .set(root, Prop::<f32>::new("max_width"), 100.0)
            .set(root, Prop::<f32>::new("estimated_height"), 80.0)
            .set(root, Prop::<f32>::new("viewport_padding"), 31.0)
            .set(root, Prop::<f32>::new("window_margin"), 5.0);
        let binding = super::super::default_overlay_window_theme().style().overrides(overrides);
        let resolved = super::super::resolve_overlay_window(&binding, OverlayWindowMode::Modeless);
        let look = resolved.root();
        let viewport = gpui::size(px(300.0), px(200.0));
        use LayoutDirection::*;
        use OverlayWindowPosition::*;
        let measured = gpui::size(px(110.), px(90.));
        for (position, ltr, rtl, y) in [
            (TopLeft, 31., 31., 31.),
            (Center, 95., 95., 55.),
            (Start, 31., 159., 55.),
            (End, 159., 31., 55.),
            (Left, 31., 31., 55.),
            (Right, 159., 159., 55.),
            (BottomRight, 159., 159., 79.),
            (Absolute(point(px(45.), px(70.))), 45., 45., 70.),
            (Absolute(point(px(999.), px(999.))), 185., 185., 105.),
        ] {
            for (direction, x) in [(LeftToRight, ltr), (RightToLeft, rtl)] {
                assert_eq!(
                    resolve_overlay_window_origin(position, direction, viewport, look, measured),
                    point(px(x), px(y)),
                    "{position:?} {direction:?}"
                );
            }
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod dialog_tests {
    use super::*;
    use crate::infra::label::UiText;
    use crate::infra::popup_placement::{set_layout_direction, LayoutDirection::*};
    use gpui::{TestAppContext, accesskit::Node};

    #[test]
    fn accessible_dialog_resolves_messages_in_place_and_keeps_focus_without_children() {
        let mut app = TestAppContext::single();
        let (dialog, cx) = app.add_window_view(|_, cx| {
            let text = |en: &'static str, ar: &'static str| {
                UiText::localized(move |cx| match ReadingDirection::of(cx) {
                    LeftToRight => en.into(),
                    RightToLeft => ar.into(),
                })
            };
            OverlayWindowControl::from_builder(
                OverlayWindowBuilder::new("internal-id")
                    .open(true)
                    .aria_label(text("Delivery", "التوصيل"))
                    .aria_description(text("Pick a day", "اختر يوماً")),
                cx,
            )
        });
        cx.run_until_parked();
        for (direction, title, body) in [(LeftToRight, "Delivery", "Pick a day"), (RightToLeft, "التوصيل", "اختر يوماً")]
        {
            cx.update(|window, cx| {
                set_layout_direction(direction, cx);
                dialog.update(cx, |dialog, cx| {
                    assert!(dialog.is_open() && dialog.focus_handle.is_focused(window));
                    let shell = dialog.dialog_shell(div().id("internal-id"), cx);
                    let mut node = Node::new(shell.a11y_role().unwrap());
                    shell.write_a11y_info(&mut node);
                    assert_eq!(node.role(), gpui::Role::Dialog);
                    assert!(!node.supports_action(gpui::AccessibleAction::ScrollToPoint));
                    assert_eq!(node.label(), Some(title));
                    assert_eq!(node.description(), Some(body));
                });
            });
        }
        let origin = cx.update(|_, app| {
            dialog.update(app, |dialog, cx| {
                dialog.set_draggable(true, cx);
                let shell = dialog.dialog_shell(div().id("dialog"), cx);
                let mut node = Node::new(gpui::Role::Dialog);
                shell.write_a11y_info(&mut node);
                assert!(node.supports_action(gpui::AccessibleAction::ScrollToPoint));
                dialog.shell_bounds.unwrap().origin
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("alt-shift-right");
        cx.run_until_parked();
        cx.update(|_, app| assert_eq!(dialog.read(app).shell_bounds.unwrap().origin.x, origin.x + px(10.)));
        cx.simulate_keystrokes("tab shift-tab");
        cx.run_until_parked();
        assert!(cx.update(|window, cx| dialog.focus_handle(cx).is_focused(window)));
    }

    #[test]
    fn opening_centers_the_measured_dialog_before_the_first_click() {
        let mut app = TestAppContext::single();
        let (dialog, cx) = app.add_window_view(|_, cx| {
            OverlayWindowControl::from_builder(
                OverlayWindowBuilder::new("details")
                    .position(OverlayWindowPosition::Center)
                    .content(|_, _, _| div().h(px(480.)).into_any_element()),
                cx,
            )
        });
        let viewport = gpui::size(px(1200.), px(900.));
        cx.simulate_resize(viewport);
        cx.run_until_parked();
        dialog.update(cx, |dialog, cx| dialog.open(cx));
        cx.run_until_parked();
        let bounds = cx.update(|_, app| dialog.read(app).shell_bounds.unwrap());
        assert_eq!(bounds.center(), point(viewport.width * 0.5, viewport.height * 0.5));
        cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Default::default());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, app| dialog.read(app).shell_bounds), Some(bounds));
    }

    struct Host {
        dialog: super::super::OverlayWindow,
        outside: FocusHandle,
        child: FocusHandle,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(
                    div()
                        .id("outside")
                        .size_full()
                        .track_focus(&self.outside)
                        .on_mouse_down(MouseButton::Left, |_, _, _| panic!("backdrop click reached the page")),
                )
                .child(self.dialog.clone())
        }
    }

    #[test]
    fn backdrop_only_dismisses_when_allowed_and_never_clicks_through() {
        let mut app = TestAppContext::single();
        let (host, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            let dialog = OverlayWindowBuilder::new("private-id")
                .open(true)
                .dismiss(PopupDismiss::NEVER)
                .content(|_, _, _| div().h(px(60.)).into_any_element())
                .spawn(cx);
            Host { dialog, outside: cx.focus_handle(), child: cx.focus_handle() }
        });
        cx.run_until_parked();
        let dialog = cx.update(|_, cx| host.read(cx).dialog.clone());
        let at = point(px(5.), px(5.));
        for (policy, open) in [(PopupDismiss::NEVER, true), (PopupDismiss::CLICK_OUTSIDE, false)] {
            dialog.update(cx, |dialog, cx| {
                dialog.set_dismiss(policy, cx);
                let shell = dialog.dialog_shell(div().id("private-id"), cx);
                let mut node = Node::new(shell.a11y_role().unwrap());
                shell.write_a11y_info(&mut node);
                assert!(node.label().is_none() && node.description().is_none());
            });
            cx.run_until_parked();
            cx.simulate_click(at, Default::default());
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| dialog.read(cx).is_open()), open);
        }
    }

    #[test]
    fn focus_loss_respects_hosted_controls_and_the_new_focus_target() {
        let mut app = TestAppContext::single();
        app.update(crate::focus::bind_default_focus_keys);
        let (host, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            let outside = cx.focus_handle().tab_stop(true);
            let child = cx.focus_handle().tab_stop(true);
            let inside = child.clone();
            let dialog = OverlayWindowBuilder::new("modeless")
                .mode(OverlayWindowMode::Modeless)
                .dismiss(PopupDismiss::FOCUS_LOSS)
                .content(move |_, _, _| div().id("inside").track_focus(&inside).h(px(32.)).into_any_element())
                .spawn(cx);
            dialog.update(cx, |dialog, cx| dialog.open_from(Some(cx.focus_handle()), cx));
            Host { dialog, outside, child }
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let host = host.read(cx);
            assert!(host.dialog.read(cx).is_open());
            assert!(host.child.is_focused(window));
        });
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let host = host.read(cx);
            assert!(!host.dialog.read(cx).is_open());
            assert!(host.outside.is_focused(window));
        });
    }
}
