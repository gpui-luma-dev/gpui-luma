use crate::infra::trigger::TriggerOpenOn;
use std::sync::Arc;
use crate::infra::label::UiText;
use crate::key_handling::{ActivateControl, ControlKeyProfile};

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, IntoElement, MouseButton, Pixels, Render, SharedString, Window,
    div, prelude::*,
};

use super::model::{PopoverButtonBuilder, PopoverButtonEvent, PopoverPlacement, PopoverRenderModel, PopoverTrigger};
use super::panel::{PopoverPanel, PopoverPanelEvent, PopoverPanelPlacement};

pub struct PopoverButton<D = ()> {
    id: SharedString,
    data: Arc<D>,
    trigger: PopoverTrigger<D>,
    aria_label: Option<UiText>,
    focus_handle: FocusHandle,
    panel: Entity<PopoverPanel>,
    open_on: TriggerOpenOn,
    measure_trigger: bool,
    /// The builder set these explicitly, so [`Self::set_geometry`] leaves them alone.
    explicit_offset_y: bool,
    explicit_window_margin: bool,
}

impl<D: 'static> EventEmitter<PopoverButtonEvent> for PopoverButton<D> {}

impl<D: Default + 'static> PopoverButton<D> {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> PopoverButtonBuilder<D> {
        PopoverButtonBuilder::new(id)
    }
    pub fn set_motion_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.set_motion_enabled(enabled, cx));
        cx.notify();
    }
    pub(super) fn from_builder(builder: PopoverButtonBuilder<D>, cx: &mut Context<Self>) -> Self {
        let motion = builder.motion_profile();
        let id = builder.id.clone();
        let data = Arc::new(builder.data);
        let content = builder.content;
        let content_id = id.clone();
        let content_data_for_panel = data.clone();
        let mut panel = PopoverPanel::new(format!("{id}-panel"))
            .content(move |panel, window, cx| {
                let model = PopoverRenderModel { id: &content_id, data: &*content_data_for_panel, open: panel.open };
                (content)(&model, window, cx)
            })
            .placement(match builder.placement {
                PopoverPlacement::Smart => PopoverPanelPlacement::SmartStart,
                PopoverPlacement::BelowStart => PopoverPanelPlacement::BelowStart,
                PopoverPlacement::BelowCenter => PopoverPanelPlacement::BelowCenter,
                PopoverPlacement::AboveStart => PopoverPanelPlacement::AboveStart,
            })
            .dismiss(builder.dismiss)
            .offset_y(builder.offset_y)
            .window_margin(builder.window_margin)
            .focus_on_open(builder.focus_on_open)
            .motion_enabled(builder.motion_enabled)
            .motion_defaults(motion)
            .style(builder.panel_style);
        if builder.open_on == TriggerOpenOn::Never && !builder.focus_on_open {
            panel.model.role = gpui::Role::Group;
        }
        panel.model.aria_label = builder.panel_aria_label.or_else(|| builder.aria_label.clone());
        let panel = if let Some(size) = builder.initial_content_size {
            panel.initial_content_size(size).spawn(cx)
        } else {
            panel.spawn(cx)
        };
        let measure_trigger = builder.measure_trigger;
        cx.subscribe(&panel, move |_popover, _, event: &PopoverPanelEvent, cx| match event {
            PopoverPanelEvent::OpenChanged { open } => {
                cx.emit(PopoverButtonEvent::OpenChanged { open: *open });
                cx.notify();
            }
            PopoverPanelEvent::Dismiss => cx.emit(PopoverButtonEvent::Dismiss),
            PopoverPanelEvent::FocusChanged { focused } => {
                cx.emit(PopoverButtonEvent::FocusChanged { focused: *focused })
            }
        })
        .detach();
        Self {
            id,
            data,
            trigger: builder.trigger,
            aria_label: builder.aria_label,
            focus_handle: cx.focus_handle().tab_stop(builder.open_on != TriggerOpenOn::Never),
            panel,
            open_on: builder.open_on,
            measure_trigger,
            explicit_offset_y: builder.explicit_offset_y,
            explicit_window_margin: builder.explicit_window_margin,
        }
    }
    /// Rebind where the popover opens (a look's `popover.lss`), e.g. after a theme change. Values set
    /// explicitly on the builder are kept.
    pub fn set_geometry(&mut self, geometry: crate::theme::stylesheet::PopoverGeometry, cx: &mut Context<Self>) {
        let (offset_y, window_margin) = (!self.explicit_offset_y, !self.explicit_window_margin);
        self.panel.update(cx, |panel, cx| {
            if offset_y {
                panel.set_offset_y(gpui::px(geometry.button_offset_y), cx);
            }
            if window_margin {
                panel.set_window_margin(gpui::px(geometry.window_margin), cx);
            }
        });
    }
    /// Rebind the panel drawn around the content: a `popover` style (a look's `popover.lss` `panel` part, #433).
    pub fn set_panel_style(&mut self, style: crate::style::StyleBinding, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.set_style(style, cx));
    }
    pub fn is_open(&self, cx: &App) -> bool {
        self.panel.read(cx).is_open()
    }
    /// Open without a pointer-dismissal guard, for programmatic and hover entry.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        let opener = (self.open_on != TriggerOpenOn::Never).then(|| self.focus_handle.clone());
        self.panel.update(cx, |panel, cx| panel.open_from(opener, cx));
    }
    pub fn toggle_guarded(&mut self, cx: &mut Context<Self>) {
        let opener = (self.open_on != TriggerOpenOn::Never).then(|| self.focus_handle.clone());
        self.toggle_guarded_from(opener, cx);
    }
    pub fn toggle_guarded_from(&mut self, opener: Option<FocusHandle>, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.toggle_guarded_from(opener, cx));
    }
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.dismiss(cx));
    }
    pub fn set_anchor_bounds(&mut self, bounds: gpui::Bounds<Pixels>, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.set_anchor_bounds(bounds, cx));
    }
}

impl<D: 'static> gpui::Focusable for PopoverButton<D> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl<D: 'static> PopoverButton<D> {
    fn activate(&self, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| {
            if panel.is_open() {
                panel.dismiss(cx);
            } else {
                panel.open_from(Some(self.focus_handle.clone()), cx);
            }
        });
    }

    fn render_trigger(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let model = PopoverRenderModel { id: &self.id, data: &*self.data, open: self.panel.read(cx).is_open() };
        let trigger = (self.trigger)(&model, cx);
        let open_on = self.open_on;
        let trigger = div()
            .id((self.id.clone(), 0usize))
            .on_hover(cx.listener(|_, hovered: &bool, _, cx| {
                cx.emit(PopoverButtonEvent::HoverChanged { hovered: *hovered });
            }))
            .child(trigger);
        // Custom controls and hover cards own their own semantics and focus.
        if open_on == TriggerOpenOn::Never {
            return trigger;
        }
        trigger
            .role(gpui::Role::Button)
            .aria_expanded(model.open)
            .when_some(self.aria_label.as_ref(), |el, label| el.aria_label(label.resolve(cx)))
            .a11y_synthetic_children(|tree| tree.parent_node().set_has_popup(gpui::accesskit::HasPopup::Dialog))
            .track_focus(&self.focus_handle)
            .key_context(ControlKeyProfile::Command.context())
            .on_action(cx.listener(|this, _: &ActivateControl, _, cx| this.activate(cx)))
            .on_action(cx.listener(|this, event, window, cx| {
                this.panel.update(cx, |panel, cx| panel.handle_escape_focus(event, window, cx));
            }))
            .when(open_on == TriggerOpenOn::Press, |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.panel
                            .update(cx, |panel, cx| panel.toggle_guarded_from(Some(this.focus_handle.clone()), cx));
                    }),
                )
            })
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                // Keyboard activation already ran through the command binding.
                if this.open_on == TriggerOpenOn::Click && !event.is_keyboard() {
                    this.activate(cx);
                }
            }))
    }
}

impl<D: 'static> Render for PopoverButton<D> {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .relative()
            .when(self.open_on != TriggerOpenOn::Never, |el| el.key_context("LumaFocus"))
            .child(self.render_trigger(cx));
        if self.measure_trigger {
            let panel_for_bounds = self.panel.clone();
            root = root.on_children_prepainted(move |bounds, _, cx| {
                if let Some(bounds) = bounds.first() {
                    panel_for_bounds.update(cx, |panel, cx| panel.set_anchor_bounds(*bounds, cx));
                }
            });
        }
        root = root.child(self.panel.clone());
        root
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::{Context, Entity, Render, TestAppContext, Window, div, px};

    use super::*;
    use crate::controls::popover_button::{resolve_popover_panel, show_popover_panel};
    use crate::style::{PartRead, StyleBinding};
    use crate::style::lss::PartId;

    struct Host(Entity<PopoverButton<()>>);

    impl Host {
        fn new(style: Option<StyleBinding>, cx: &mut Context<Self>) -> Self {
            let mut builder = PopoverButton::<()>::new("popover")
                .trigger(|_, _| div().w(px(80.)).h(px(20.)).into_any_element())
                .content(|_, _, _| div().w(px(100.)).h(px(40.)).into_any_element())
                .motion_enabled(false);
            if let Some(style) = style {
                builder = builder.panel_style(style);
            }
            Self(builder.spawn(cx))
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }

    fn open(
        app: &mut TestAppContext,
        style: Option<StyleBinding>,
    ) -> (Entity<PopoverButton<()>>, &mut gpui::VisualTestContext) {
        let (host, cx) = app.add_window_view(|_, cx| Host::new(style, cx));
        let button = cx.update(|_, cx| host.read(cx).0.clone());
        button.update(cx, |button, cx| button.open(cx));
        cx.run_until_parked();
        (button, cx)
    }

    fn info(element: gpui::Stateful<gpui::Div>) -> gpui::accesskit::Node {
        let mut node = gpui::accesskit::Node::new(element.a11y_role().unwrap());
        element.write_a11y_info(&mut node);
        node
    }

    #[test]
    fn trigger_and_panel_names_resolve_live_without_exposing_ids() {
        use crate::infra::popup_placement::{LayoutDirection::*, layout_direction, set_layout_direction};
        let localized = |en: &'static str, ar: &'static str| {
            UiText::localized(move |cx| match layout_direction(cx) {
                LeftToRight => en.into(),
                RightToLeft => ar.into(),
            })
        };
        let mut app = TestAppContext::single();
        let (button, cx) = app.add_window_view(|_, cx| {
            PopoverButton::from_builder(
                PopoverButton::<()>::new("internal")
                    .aria_label(localized("Delivery", "التوصيل"))
                    .panel_aria_label(localized("Options", "الخيارات"))
                    .motion_enabled(false),
                cx,
            )
        });
        for (direction, open, name, heading) in [
            (LeftToRight, false, "Delivery", "Options"),
            (LeftToRight, true, "Delivery", "Options"),
            (RightToLeft, true, "التوصيل", "الخيارات"),
        ] {
            cx.update(|_, cx| {
                set_layout_direction(direction, cx);
                button.update(cx, |button, cx| {
                    if open && !button.is_open(cx) {
                        button.open(cx);
                    }
                    let trigger = info(button.render_trigger(cx));
                    assert_eq!(trigger.role(), gpui::Role::Button);
                    assert_eq!(trigger.label(), Some(name));
                    assert_eq!(trigger.is_expanded(), Some(open));
                    assert!(trigger.supports_action(gpui::accesskit::Action::Click));
                    let panel = button.panel.update(cx, |panel, cx| info(panel.render_shell(cx)));
                    assert_eq!(panel.role(), gpui::Role::Dialog);
                    assert_eq!(panel.label(), Some(heading));
                });
            });
        }
    }

    #[test]
    fn pointer_modes_preserve_trigger_ownership_and_first_outside_click_dismisses() {
        use TriggerOpenOn::*;
        for mode in [Press, Click, Never] {
            let mut app = TestAppContext::single();
            let (host, cx) = app.add_window_view(|window, cx| {
                window.activate_window();
                Host(
                    PopoverButton::<()>::new("internal")
                        .open_on(mode)
                        .focus_on_open(false)
                        .aria_label("Options")
                        .trigger(|_, _| div().w(px(80.)).h(px(20.)).into_any_element())
                        .content(|_, _, _| div().w(px(100.)).h(px(40.)).into_any_element())
                        .motion_enabled(false)
                        .spawn(cx),
                )
            });
            cx.run_until_parked();
            let button = cx.update(|_, cx| host.read(cx).0.clone());
            let at = gpui::point(px(10.), px(10.));
            cx.simulate_mouse_down(at, MouseButton::Left, Default::default());
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| button.read(cx).is_open(cx)), mode == Press);
            cx.simulate_mouse_up(at, MouseButton::Left, Default::default());
            cx.run_until_parked();
            button.update(cx, |button, cx| {
                assert_eq!(button.is_open(cx), mode != Never);
                if mode == Never {
                    assert!(button.render_trigger(cx).a11y_role().is_none());
                }
                let panel = button.panel.update(cx, |panel, cx| info(panel.render_shell(cx)));
                assert_eq!(panel.label(), Some("Options"));
                assert_eq!(
                    panel.role(),
                    if mode == Never {
                        gpui::Role::Group
                    } else {
                        gpui::Role::Dialog
                    }
                );
            });
            cx.simulate_click(gpui::point(px(150.), px(150.)), Default::default());
            cx.run_until_parked();
            assert!(!cx.update(|_, cx| button.read(cx).is_open(cx)), "{mode:?}");
        }
    }

    /// The SDK popover draws no panel; turned on, it draws the part's fill around border and padding (#397).
    #[test]
    fn the_panel_is_off_in_the_sdk_and_drawn_when_shown() {
        let mut app = TestAppContext::single();
        let (_, cx) = open(&mut app, None);
        assert!(cx.debug_bounds("popover-panel").is_none(), "no panel in the SDK");

        let style = show_popover_panel(StyleBinding::sdk("popover"), true);
        let resolved = resolve_popover_panel(&style);
        let look = resolved.part(PartId::new("panel"));
        let mut app = TestAppContext::single();
        let (button, cx) = open(&mut app, Some(style.clone()));
        let panel = cx.debug_bounds("popover-panel").expect("a shown panel is drawn");
        let width = 100. + 2. * look.number("padding") + 2. * look.number("border_width");
        assert_eq!(panel.size.width, px(width), "content, padding and border");
        let filled = cx.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .any(|quad| quad.background == gpui::Background::from(look.color("background")))
        });
        assert!(filled, "the panel's fill is painted");

        // Rebinding to the SDK's look turns the panel off again.
        button.update(cx, |button, cx| button.set_panel_style(StyleBinding::sdk("popover"), cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("popover-panel").is_none(), "rebinding turns it off");
    }
}
