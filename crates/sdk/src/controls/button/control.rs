use crate::infra::attachments::{AttachmentHost, AttachmentTarget};
use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusOutEvent, KeyUpEvent, Focusable, IntoElement, MouseButton,
    MouseDownEvent, MouseUpEvent, Render, SharedString, Subscription, Window, div, prelude::*,
};

pub use crate::infra::presenter::{ControlPresenter, HasPresenter};

use super::{ButtonBuilder, ButtonContentContext, ButtonRenderModel};
pub use super::core::{CommandCore, CommandEvent as ButtonEvent};
use crate::key_handling::{ActivateControl, ControlKeyProfile};
use super::model::ControlIcon;
use crate::controls::button_family::ButtonFamilyRole;
use crate::theme::observe_theme_revision;
use crate::infra::label::{Label, UiText};

pub struct Button<D = ()> {
    pub(crate) model: super::model::ButtonModel<D>,
    command: CommandCore,
    /// The key holding it pressed, from the activating key going down until a key comes up. Apart from the mouse
    /// press, so neither ends the other.
    key_held: Option<SharedString>,
    attachments: AttachmentHost,
    // Keep the retained message on the UI thread. Only resolved strings enter a presenter.
    pub(crate) label: Option<Box<Label>>,
    aria_label: Option<UiText>,
    pub(super) callback_subscriptions: Vec<Subscription>,
    focus_subscriptions: crate::infra::focus_report::FocusSubscriptions,
}

impl<D: 'static> EventEmitter<ButtonEvent> for Button<D> {}

impl Button<()> {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> ButtonBuilder<()> {
        ButtonBuilder::new(id)
    }

    pub fn icon(id: impl Into<SharedString>, icon: impl Into<ControlIcon>) -> ButtonBuilder<()> {
        ButtonBuilder::new(id).role(ButtonFamilyRole::Icon).round(true).icon(icon)
    }
}

impl<D: Clone + 'static> Button<D> {
    pub(crate) fn from_builder(builder: ButtonBuilder<D>, cx: &mut Context<Self>) -> Self {
        let enabled = builder.model.enabled;
        let tab_stop = builder.model.tab_stop;
        observe_theme_revision(cx, |_, cx| cx.notify()).detach();
        Self {
            model: builder.model,
            label: builder.label,
            aria_label: builder.aria_label,
            attachments: AttachmentHost::with_accessible_role(gpui::Role::Button),
            command: CommandCore::new_with_tab_stop(enabled, tab_stop, cx),
            key_held: None,
            callback_subscriptions: Vec::new(),
            focus_subscriptions: Default::default(),
        }
    }

    pub fn set_presenter(&mut self, content: ControlPresenter<ButtonContentContext<D>>, cx: &mut Context<Self>) {
        self.label = None;
        self.model.content = content;
        cx.notify();
    }

    /// Replace the visible content with a retained label, keeping the icon and accessible override.
    pub fn set_label(&mut self, label: impl Into<Label>, cx: &mut Context<Self>) {
        self.label = Some(Box::new(label.into()));
        self.model.content = Arc::new(|_, _| div().into_any_element());
        cx.notify();
    }

    /// Override the accessible name. Clearing it restores the visible title, if present.
    pub fn set_aria_label(&mut self, name: Option<UiText>, cx: &mut Context<Self>) {
        self.aria_label = name;
        cx.notify();
    }

    pub fn set_template(&mut self, template: Arc<dyn super::template::ButtonTemplate<D>>, cx: &mut Context<Self>) {
        self.model.template = template;
        cx.notify();
    }

    pub fn set_data(&mut self, data: D, cx: &mut Context<Self>) {
        self.model.data = data;
        cx.notify();
    }

    /// Whether the button takes input.
    pub fn is_enabled(&self) -> bool {
        self.model.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.model.enabled = enabled;
        if !enabled {
            self.release_key(cx);
            if self.command.is_pressed() {
                cx.emit(ButtonEvent::PressedChanged { pressed: false, key: None });
            }
        }
        if self.command.set_enabled(enabled, cx) {
            cx.notify();
        }
    }

    pub fn data(&self) -> &D {
        &self.model.data
    }

    pub fn render_model(&self, window: &Window) -> ButtonRenderModel<D> {
        let mut state = self.command.render_state(self.model.enabled, window);
        state.pressed |= self.key_held.is_some();
        ButtonRenderModel {
            id: self.model.id.clone(),
            data: self.model.data.clone(),
            content: self.model.content.clone(),
            icon: self.model.icon.clone(),
            role: self.model.role,
            state,
            round: self.model.round,
            radius_override: std::cell::Cell::new(None),
            elevation: self.model.elevation,
            compact: self.model.compact,
            switch_track_width_extra: self.model.switch_track_width_extra,
            switch_track_width: self.model.switch_track_width,
            switch_track_height: self.model.switch_track_height,
            switch_thumb_size: self.model.switch_thumb_size,
            switch_orientation: self.model.switch_orientation,
            switch_track_content: self.model.switch_track_content.clone(),
            switch_thumb_content: self.model.switch_thumb_content.clone(),
            overrides: self.model.overrides.clone(),
        }
    }

    fn render_root(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut model = self.render_model(window);
        let label = self.label.as_ref().map(|label| label.resolve(cx));
        let root = if let Some(label) = &label {
            self.model.template.render_labeled(&mut model, label, window, cx)
        } else {
            self.model.template.render(&model, window, cx)
        };
        let mut root = self.attachments.render_with_description(
            root,
            self.command.attachment_state(self.model.enabled, window),
            label.as_ref().and_then(|label| label.description.clone()),
            cx,
        );
        if let Some(name) = &self.aria_label {
            root = root.aria_label(name.resolve(cx));
        } else if let Some(label) = &label {
            root = root.aria_label(label.title.clone());
        }

        if !self.model.enabled {
            return root.a11y_synthetic_children(|tree| tree.parent_node().set_disabled());
        }
        root.track_focus(self.command.focus_handle())
            .key_context(ControlKeyProfile::Command.context())
            .on_action(cx.listener(Self::handle_activate_control))
            .on_key_up(cx.listener(Self::handle_key_up))
            .on_hover(cx.listener(Self::handle_hover))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_click(cx.listener(Self::handle_click))
    }

    fn handle_click(&mut self, event: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !event.is_keyboard() {
            // A click stops the mouse up before this element's own mouse-up handler: release here.
            self.release_mouse(cx);
            if self.model.enabled {
                self.attachments.dismiss(cx);
            }
        }
        self.command.handle_click(self.model.enabled, event, cx);
    }

    fn handle_activate_control(&mut self, event: &ActivateControl, _window: &mut Window, cx: &mut Context<Self>) {
        if self.model.enabled {
            self.attachments.dismiss(cx);
            // A key that repeats while held is still the one press.
            if self.key_held.is_none() {
                self.key_held = Some(event.key.clone());
                cx.emit(ButtonEvent::PressedChanged { pressed: true, key: self.key_held.clone() });
                cx.notify();
            }
        }
        self.command.handle_activate_control(self.model.enabled, event, cx);
    }

    fn handle_hover(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        if self.command.handle_hover(self.model.enabled, *hovered, cx) {
            cx.notify();
        }
    }

    fn handle_focus_in(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.command.handle_focus_changed(self.model.enabled, true, cx) {
            cx.notify();
        }
    }

    /// Any key: the activating one is not known here, and bindings can be changed.
    fn handle_key_up(&mut self, _: &KeyUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.release_key(cx);
    }

    fn release_key(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.key_held.take() {
            cx.emit(ButtonEvent::PressedChanged { pressed: false, key: Some(key) });
            cx.notify();
        }
    }

    fn handle_focus_out(&mut self, _: FocusOutEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // The key's release goes wherever focus went.
        self.release_key(cx);
        if self.command.handle_focus_changed(self.model.enabled, false, cx) {
            cx.notify();
        }
    }

    fn handle_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let was_pressed = self.command.is_pressed();
        if self.command.handle_mouse_down(self.model.enabled, event, window, cx) {
            if !was_pressed {
                cx.emit(ButtonEvent::PressedChanged { pressed: true, key: None });
            }
            cx.notify();
        }
    }

    fn handle_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.release_mouse(cx);
    }

    fn release_mouse(&mut self, cx: &mut Context<Self>) {
        if self.command.release() {
            cx.emit(ButtonEvent::PressedChanged { pressed: false, key: None });
            cx.notify();
        }
    }
}

impl<D: 'static> Focusable for Button<D> {
    fn focus_handle(&self, _cx: &App) -> gpui::FocusHandle {
        self.command.focus_handle().clone()
    }
}

impl<D: Clone + 'static> Render for Button<D> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.command.focus_handle().clone();
        self.focus_subscriptions
            .ensure(&focus_handle, window, cx, Self::handle_focus_in, Self::handle_focus_out);

        div().child(self.render_root(window, cx)).into_any_element()
    }
}

impl<D: Clone + 'static> IntoElement for Button<D> {
    type Element = AnyElement;

    fn into_element(self) -> Self::Element {
        self.into_any_element()
    }
}

impl<D: Clone + 'static> From<Button<D>> for AnyElement {
    fn from(button: Button<D>) -> Self {
        button.into_element()
    }
}

impl<D: 'static> AttachmentTarget for Button<D> {
    fn attachments(&self) -> &AttachmentHost {
        &self.attachments
    }
    fn attachments_mut(&mut self) -> &mut AttachmentHost {
        &mut self.attachments
    }
}

#[cfg(all(test, feature = "test-support"))]
#[path = "callback_tests.rs"]
mod callback_tests;

#[cfg(all(test, feature = "test-support"))]
#[path = "perf_tests.rs"]
mod perf_tests;
#[cfg(all(test, feature = "test-support"))]
mod render_tests {
    use gpui::{MouseMoveEvent, TestAppContext, point, px};

    use super::*;

    #[test]
    fn names_follow_the_visible_label_or_the_explicit_accessible_name() {
        use gpui::{Element, Role, accesskit::Node};
        use lucide_svg_static::Icon;
        use std::rc::Rc;
        use std::cell::Cell;

        let mut app = TestAppContext::single();
        let rtl = Rc::new(Cell::new(false));
        let language = rtl.clone();
        let name = UiText::localized(move |_| {
            if language.get() {
                "الإعدادات"
            } else {
                "Settings"
            }
            .into()
        });
        let (icon, cx) = app.add_window_view(|_, cx| {
            Button::from_builder(Button::icon("settings-id", Icon::Settings).aria_label(name), cx)
        });
        let inspect = |button: &gpui::Entity<Button>, cx: &mut gpui::VisualTestContext| {
            cx.update(|window, app| {
                button.update(app, |button, cx| {
                    let root = button.render_root(window, cx);
                    assert_eq!(root.a11y_role(), Some(Role::Button));
                    let mut node = Node::new(Role::Button);
                    root.write_a11y_info(&mut node);
                    node
                })
            })
        };
        assert_eq!(inspect(&icon, cx).label(), Some("Settings"));
        for enabled in [false, true] {
            icon.update(cx, |button, cx| button.set_enabled(enabled, cx));
            let node = inspect(&icon, cx);
            assert_eq!(node.supports_action(gpui::AccessibleAction::Click), enabled);
            assert_eq!(node.supports_action(gpui::AccessibleAction::Focus), enabled);
        }
        rtl.set(true);
        assert_eq!(inspect(&icon, cx).label(), Some("الإعدادات"));
        let plain = cx.update(|_, cx| cx.new(|cx| Button::from_builder(Button::new("private-id"), cx)));
        assert_eq!(inspect(&plain, cx).label(), None);
        plain.update(cx, |button, cx| {
            button.set_label(Label::new("Apply").description("Save changes"), cx);
            button.set_aria_label(Some("Confirm".into()), cx);
        });
        let node = inspect(&plain, cx);
        assert_eq!((node.label(), node.description()), (Some("Confirm"), Some("Save changes")));
        use crate::infra::attachments::TooltipEntityExt;
        cx.update(|_, app| plain.clone().help(UiText::localized(|_| "Apply now".into()), app));
        let node = inspect(&plain, cx);
        assert_eq!((node.label(), node.description()), (Some("Confirm"), Some("Save changes\nApply now")));
        cx.update(|_, app| plain.clone().help("Save changes", app));
        assert_eq!(inspect(&plain, cx).description(), Some("Save changes"));
        cx.update(|_, app| plain.clone().clear_tooltip(app));
        assert_eq!(inspect(&plain, cx).description(), Some("Save changes"));
        plain.update(cx, |button, cx| button.set_aria_label(None, cx));
        assert_eq!(inspect(&plain, cx).label(), Some("Apply"));
        plain.update(cx, |button, cx| button.set_presenter(Arc::new(|_, _| div().into_any_element()), cx));
        let node = inspect(&plain, cx);
        assert_eq!((node.label(), node.description()), (None, None));
    }

    /// One focus-ring rule (#433): focus after pointer input draws no ring, keyboard input draws one, and
    /// attachments still see the real focus either way.
    #[test]
    fn the_ring_follows_keyboard_input_and_attachments_see_real_focus() {
        let mut app = TestAppContext::single();
        let (button, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            Button::from_builder(Button::new("ring"), cx)
        });
        cx.simulate_event(MouseMoveEvent { position: point(px(400.0), px(400.0)), ..Default::default() });
        cx.update(|window, app| button.read(app).focus_handle(app).focus(window, app));
        cx.run_until_parked();
        cx.update(|window, app| {
            let button = button.read(app);
            assert!(!button.render_model(window).state.focused, "pointer focus draws no ring");
            assert!(button.command.attachment_state(true, window).focused, "attachments see focus");
        });

        cx.simulate_keystrokes("right");
        cx.update(|window, app| {
            assert!(button.read(app).render_model(window).state.focused, "keyboard input draws the ring");
        });
    }
}
