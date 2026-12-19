use gpui::{
    App, Context, Entity, EventEmitter, Focusable, IntoElement, Render, SharedString, Subscription, Window, div,
    prelude::*,
};

use super::model::{ToolbarBuilder, ToolbarItem, ToolbarItemSource};
use crate::infra::attachments::AttachmentTarget;
use crate::infra::label::Label;
use super::theme::ToolbarVariant;
use crate::controls::button::ButtonEvent;
use crate::controls::control_group::{
    ControlGroupEvent, ControlGroupArrowPolicy, ControlGroupControl, ControlGroupFocusStrategy,
    ControlGroupFocusTarget, ControlGroupLayout, ControlSelectionMode,
};
use crate::controls::popup_menu::PopupMenuEvent;
use crate::controls::selector::SelectorEvent;
use crate::controls::textfield::TextFieldEvent;
use crate::controls::toggle::ToggleEvent;

#[derive(Clone, Debug)]
pub enum ToolbarValue {
    Bool(bool),
    String(SharedString),
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ToolbarEvent {
    /// Focus entered or left the toolbar.
    FocusChanged { focused: bool },
    /// Triggered when a button or toggle is clicked.
    Activate { item_id: SharedString },
    /// Triggered when a toggle, menu, selector, or text field value changes.
    ItemValueChanged { item_id: SharedString, value: ToolbarValue },
}

pub struct ToolbarControl {
    group: Entity<ControlGroupControl<ToolbarItem>>,
    items: Vec<ToolbarItem>,
    variant: ToolbarVariant,
    focus_strategy: ControlGroupFocusStrategy,
    template: std::sync::Arc<dyn super::ToolbarTemplate>,
    enabled: bool,
    /// Only restore controls disabled by this toolbar or one of its items.
    held_disabled: Vec<ToolbarItemSource>,
    item_subscriptions: Vec<Subscription>,
}

impl EventEmitter<ToolbarEvent> for ToolbarControl {}

impl ToolbarControl {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<SharedString>) -> ToolbarBuilder {
        ToolbarBuilder::new(id)
    }

    pub fn inner_group(&self) -> Entity<ControlGroupControl<ToolbarItem>> {
        self.group.clone()
    }

    pub(crate) fn from_builder(builder: ToolbarBuilder, cx: &mut Context<Self>) -> Self {
        let model = builder.model.clone();
        let mut group = ControlGroupControl::new(model.id);
        if let Some(name) = model.aria_label {
            group = group.aria_label(name);
        }
        let group = group
            .items(model.items.clone())
            .selection_mode(ControlSelectionMode::SingleAllowNone)
            .layout(ControlGroupLayout::Horizontal)
            .focus_strategy(model.focus_strategy)
            .with_focus_target_provider(|item, _window, cx| {
                let focus_handle = item.focus_handle.clone()?;
                let arrow_policy = match &item.event_source {
                    Some(ToolbarItemSource::Selector(selector)) if selector.read(cx).is_open() => {
                        ControlGroupArrowPolicy::ChildOwnsWhenFocused
                    }
                    _ => item.arrow_policy,
                };
                Some(ControlGroupFocusTarget { focus_handle, arrow_policy })
            })
            .enabled(model.enabled)
            .template(builder.control_group_template())
            .spawn(cx);

        let mut toolbar = Self {
            group,
            items: model.items,
            variant: model.variant,
            focus_strategy: model.focus_strategy,
            template: model.template,
            enabled: model.enabled,
            held_disabled: Vec::new(),
            item_subscriptions: Vec::new(),
        };
        // The group owns the toolbar's focus.
        cx.subscribe(&toolbar.group, |_, _, event: &ControlGroupEvent, cx| {
            if let ControlGroupEvent::FocusChanged { focused } = event {
                cx.emit(ToolbarEvent::FocusChanged { focused: *focused });
            }
        })
        .detach();
        cx.on_release(|toolbar, cx| toolbar.detach_sources(cx)).detach();
        toolbar.attach_sources(cx);
        toolbar
    }

    pub fn active_id(&self, cx: &App) -> Option<SharedString> {
        self.group.read(cx).active_id().cloned()
    }

    pub fn focus_strategy(&self) -> ControlGroupFocusStrategy {
        self.focus_strategy
    }

    pub fn set_focus_strategy(&mut self, strategy: ControlGroupFocusStrategy, cx: &mut Context<Self>) {
        if self.focus_strategy == strategy {
            return;
        }
        self.focus_strategy = strategy;
        self.group.update(cx, |group, cx| {
            group.set_focus_strategy(strategy, cx);
        });
    }

    pub fn set_items(&mut self, items: impl IntoIterator<Item = ToolbarItem>, cx: &mut Context<Self>) {
        self.detach_sources(cx);
        self.items = items.into_iter().collect();
        self.group.update(cx, |group, cx| {
            group.set_items(self.items.clone(), cx);
        });
        self.attach_sources(cx);
    }

    /// Enable or disable the toolbar and the controls it hosts. A hosted control that was already
    /// disabled stays disabled when the toolbar is enabled again.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.group.update(cx, |group, cx| {
            group.set_enabled(enabled, cx);
        });
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if enabled {
            self.release_sources(cx);
        }
        self.hold_sources(cx);
        self.sync_enabled_items(cx);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_variant(&mut self, variant: ToolbarVariant, cx: &mut Context<Self>) {
        if self.variant == variant {
            return;
        }
        self.variant = variant;
        self.sync_group_template(cx);
    }

    pub fn set_template(&mut self, template: std::sync::Arc<dyn super::ToolbarTemplate>, cx: &mut Context<Self>) {
        self.template = template;
        self.sync_group_template(cx);
    }

    /// Notify the toolbar shell and any hosted event-source controls.
    pub fn notify_items(&self, cx: &mut Context<Self>) {
        cx.notify();
        self.group.update(cx, |_, cx| cx.notify());
        for item in &self.items {
            let Some(source) = &item.event_source else {
                continue;
            };
            match source {
                ToolbarItemSource::CommandButton(entity) => entity.update(cx, |_, cx| cx.notify()),
                ToolbarItemSource::ToggleButton(entity) => entity.update(cx, |_, cx| cx.notify()),
                ToolbarItemSource::Menu(entity) => entity.update(cx, |_, cx| cx.notify()),
                ToolbarItemSource::Selector(entity) => entity.update(cx, |_, cx| cx.notify()),
                ToolbarItemSource::TextField(entity) => entity.update(cx, |_, cx| cx.notify()),
            }
        }
    }

    fn sync_group_template(&mut self, cx: &mut Context<Self>) {
        let template = super::template::toolbar_control_group_template(self.variant, self.template.clone());
        self.group.update(cx, |group, cx| {
            group.set_template(template, cx);
        });
    }

    fn attach_sources(&mut self, cx: &mut Context<Self>) {
        self.hold_sources(cx);
        for item in &self.items {
            if let (Some(source), Some(label)) = (&item.event_source, &item.label) {
                source.set_host_label(Some(label.clone()), cx);
            }
        }
        self.item_subscriptions = wire_item_subscriptions(&self.items, cx);
        self.sync_enabled_items(cx);
    }

    fn detach_sources(&mut self, cx: &mut App) {
        self.item_subscriptions.clear();
        self.release_sources(cx);
        for item in &self.items {
            if let Some(source) = &item.event_source
                && item.label.is_some()
            {
                source.set_host_label(None, cx);
            }
        }
    }

    // Keep the navigation list in step with controls disabled independently by the application.
    fn sync_enabled_items(&self, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        let enabled = |item: &ToolbarItem| item.enabled && item.event_source.as_ref().is_none_or(|s| s.is_enabled(cx));
        if self
            .items
            .iter()
            .zip(self.group.read(cx).items())
            .any(|(item, grouped)| enabled(item) != grouped.enabled)
        {
            let items = self.items.iter().map(|item| item.clone().enabled(enabled(item))).collect::<Vec<_>>();
            self.group.update(cx, |group, cx| group.set_items(items, cx));
        }
    }

    fn hold_sources(&mut self, cx: &mut Context<Self>) {
        for item in &self.items {
            if (!self.enabled || !item.enabled)
                && let Some(source) = &item.event_source
                && source.is_enabled(cx)
            {
                source.set_enabled(false, cx);
                self.held_disabled.push(source.clone());
            }
        }
    }

    /// Re-enable the hosted controls [`Self::hold_sources`] disabled.
    fn release_sources(&mut self, cx: &mut App) {
        for source in std::mem::take(&mut self.held_disabled) {
            source.set_enabled(true, cx);
        }
    }

    fn dispatch_click(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if let Some(handler) = self.items.iter().find(|item| &item.id == id).and_then(|item| item.on_click.clone()) {
            handler(cx);
        }
        cx.emit(ToolbarEvent::Activate { item_id: id.clone() });
    }

    fn dispatch_change(&mut self, id: &SharedString, value: ToolbarValue, cx: &mut Context<Self>) {
        if let Some(handler) = self.items.iter().find(|item| &item.id == id).and_then(|item| item.on_change.clone()) {
            handler(&value, cx);
        }
        cx.emit(ToolbarEvent::ItemValueChanged { item_id: id.clone(), value });
    }
}

impl ToolbarItemSource {
    fn set_host_label(&self, label: Option<Label>, cx: &mut App) {
        fn set<T: AttachmentTarget>(entity: &Entity<T>, label: Option<Label>, cx: &mut App) {
            entity.update(cx, |target, cx| {
                target.attachments_mut().host_label = label;
                cx.notify();
            });
        }
        match self {
            Self::CommandButton(button) => set(button, label, cx),
            Self::ToggleButton(toggle) => set(&toggle.read(cx).button.clone(), label, cx),
            Self::Menu(menu) => set(menu, label, cx),
            Self::Selector(selector) => set(selector, label, cx),
            Self::TextField(field) => set(field, label, cx),
        }
    }
}

fn wire_item_subscriptions(items: &[ToolbarItem], cx: &mut Context<ToolbarControl>) -> Vec<Subscription> {
    let mut subscriptions = Vec::new();
    for item in items {
        let Some(source) = item.event_source.clone() else {
            continue;
        };
        let id = item.id.clone();
        match source {
            ToolbarItemSource::CommandButton(entity) => {
                subscriptions.push(cx.observe(&entity, |toolbar, _, cx| toolbar.sync_enabled_items(cx)));
                subscriptions.push(cx.subscribe(&entity, move |this, _, event: &ButtonEvent, cx| {
                    if matches!(event, ButtonEvent::Activate) {
                        this.dispatch_click(&id, cx);
                    }
                }));
            }
            ToolbarItemSource::ToggleButton(entity) => {
                subscriptions.push(cx.observe(&entity, |toolbar, _, cx| toolbar.sync_enabled_items(cx)));
                subscriptions.push(cx.subscribe(&entity, move |this, _, event: &ToggleEvent, cx| {
                    if let ToggleEvent::ValueChanged { selected } = event {
                        this.dispatch_click(&id, cx);
                        this.dispatch_change(&id, ToolbarValue::Bool(*selected), cx);
                    }
                }));
            }
            ToolbarItemSource::Menu(entity) => {
                subscriptions.push(cx.observe(&entity, |toolbar, _, cx| toolbar.sync_enabled_items(cx)));
                subscriptions.push(cx.subscribe(&entity, move |this, _, event: &PopupMenuEvent, cx| {
                    if let PopupMenuEvent::Select { item_id, .. } = event {
                        this.dispatch_change(&id, ToolbarValue::String(item_id.clone()), cx);
                    }
                }));
            }
            ToolbarItemSource::Selector(entity) => {
                subscriptions.push(cx.observe(&entity, |toolbar, _, cx| toolbar.sync_enabled_items(cx)));
                subscriptions.push(cx.subscribe(&entity, move |this, _, event: &SelectorEvent, cx| {
                    if let SelectorEvent::SelectionChanged { item_id, .. } = event {
                        this.dispatch_change(&id, ToolbarValue::String(item_id.clone()), cx);
                    }
                }));
            }
            ToolbarItemSource::TextField(entity) => {
                subscriptions.push(cx.observe(&entity, |toolbar, _, cx| toolbar.sync_enabled_items(cx)));
                subscriptions.push(cx.subscribe(&entity, move |this, _, event: &TextFieldEvent, cx| {
                    if let TextFieldEvent::ValueChanged { value } = event {
                        this.dispatch_change(&id, ToolbarValue::String(SharedString::from(value.clone())), cx);
                    }
                }));
            }
        }
    }
    subscriptions
}

impl Focusable for ToolbarControl {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.group.read(cx).focus_handle(cx)
    }
}

impl Render for ToolbarControl {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().child(self.group.clone()).into_any_element()
    }
}

/// Convenience helper for hosted controls that need caret / horizontal arrow ownership.
pub fn horizontal_arrow_policy() -> ControlGroupArrowPolicy {
    ControlGroupArrowPolicy::ChildOwnsHorizontalWhenFocused
}

#[cfg(test)]
mod tests {
    use crate::controls::toolbar::{ToolbarBuilder, ToolbarControl, ToolbarItem};
    use crate::focus::LumaFocusScopeExt;
    use gpui::{AppContext, Context, Entity, FocusHandle, Focusable, Render, Window, div, prelude::*, px};

    struct Host {
        bar: Entity<ToolbarControl>,
        /// What focus can be on, by name: before the bar, its two buttons, after it.
        stops: [(&'static str, FocusHandle); 4],
        scope: FocusHandle,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .luma_focus_scope(&self.scope)
                .child(div().track_focus(&self.stops[0].1).size(px(10.)))
                .child(self.bar.clone())
                .child(div().track_focus(&self.stops[3].1).size(px(10.)))
        }
    }

    /// A toolbar's default focus walks its items with Tab and Shift-Tab and leaves at either end (#409).
    #[test]
    fn tab_walks_a_toolbar_and_leaves_at_either_end() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| {
            crate::focus::bind_default_focus_keys(cx);
            crate::key_handling::bind_default_control_keys(cx);
        });
        let (host, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            let one = crate::controls::button::Button::new("one").spawn(cx);
            let two = crate::controls::button::Button::new("two").spawn(cx);
            let before = cx.focus_handle().tab_stop(true);
            let stops = [
                ("before", before.clone()),
                ("one", one.read(cx).focus_handle(cx)),
                ("two", two.read(cx).focus_handle(cx)),
                ("after", cx.focus_handle().tab_stop(true)),
            ];
            let bar = ToolbarBuilder::new("bar")
                .with_template_modifier(|root, model| {
                    use gpui::{Element, Role, accesskit::Node};
                    assert_eq!(root.a11y_role(), Some(Role::Toolbar));
                    let mut node = Node::new(Role::Toolbar);
                    root.write_a11y_info(&mut node);
                    assert_eq!(node.orientation(), Some(gpui::Orientation::Horizontal));
                    assert!(model.items[0].label.title.is_empty());
                    root
                })
                .item(ToolbarItem::command_button("one", one, cx))
                .item(ToolbarItem::command_button("two", two, cx))
                .spawn(cx);
            before.focus(window, cx);
            Host { bar, stops, scope: cx.focus_handle() }
        });
        cx.run_until_parked();
        for (key, expected) in [
            ("tab", "one"),
            ("tab", "two"),
            ("tab", "after"),
            ("shift-tab", "two"),
            ("shift-tab", "one"),
            ("shift-tab", "before"),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.update(|window, cx| {
                let at =
                    host.read(cx).stops.iter().find(|(_, handle)| handle.is_focused(window)).map(|(name, _)| *name);
                assert_eq!(at, Some(expected), "{key}");
            });
        }
    }

    #[test]
    fn hosted_field_keeps_its_caret_and_navigation_skips_disabled_controls() {
        use crate::controls::{button::Button, textfield::TextFieldBuilder};
        use crate::infra::popup_placement::LayoutDirection;
        let mut app = gpui::TestAppContext::single();
        app.update(crate::key_handling::bind_default_control_keys);
        let (host, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            let first = Button::new("first").spawn(cx);
            let last = Button::new("last").spawn(cx);
            let field = TextFieldBuilder::new("field").spawn(cx);
            let stops = [
                ("first", first.read(cx).focus_handle(cx)),
                ("last", last.read(cx).focus_handle(cx)),
                ("field", field.read(cx).focus_handle(cx)),
                ("outside", cx.focus_handle()),
            ];
            let bar = ToolbarBuilder::new("bar")
                .item(ToolbarItem::command_button("first", first, cx))
                .separator("split")
                .item(ToolbarItem::command_button("last", last, cx))
                .item(ToolbarItem::textfield_control("field", field, cx))
                .spawn(cx);
            stops[0].1.focus(window, cx);
            Host { bar, stops, scope: cx.focus_handle() }
        });
        cx.run_until_parked();
        let (button, field) = cx.update(|_, cx| {
            let items = &host.read(cx).bar.read(cx).items;
            let Some(super::ToolbarItemSource::CommandButton(button)) = &items[2].event_source else {
                unreachable!()
            };
            let Some(super::ToolbarItemSource::TextField(field)) = &items[3].event_source else {
                unreachable!()
            };
            (button.clone(), field.clone())
        });
        button.update(cx, |button, cx| button.set_enabled(false, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        cx.update(|window, cx| assert!(field.read(cx).focus_handle(cx).is_focused(window)));
        cx.simulate_input("abc");
        cx.run_until_parked();
        cx.simulate_keystrokes("left");
        cx.update(|_, cx| {
            cx.set_global(LayoutDirection::RightToLeft);
            cx.refresh_windows();
        });
        cx.run_until_parked();
        cx.simulate_input("x");
        cx.simulate_keystrokes("right");
        cx.simulate_input("y");
        cx.simulate_keystrokes("home");
        cx.simulate_input("z");
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(field.read(cx).focus_handle(cx).is_focused(window));
            assert_eq!(field.read(cx).value(), "zabxcy");
        });
    }

    #[test]
    fn toolbar_names_the_hosted_button_and_releases_its_label_on_removal() {
        use crate::controls::button::Button;
        use crate::infra::attachments::AttachmentTarget;
        use crate::infra::label::{Label, UiText};
        use gpui::{Element, Role, accesskit::Node};
        let mut app = gpui::TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| gpui::Empty);
        let owner = cx.new(|_| ());
        let (bar, button) = owner.update(cx, |_, cx| {
            let button = Button::new("internal").spawn(cx);
            let label = Label::new(UiText::localized(|_| "حفظ".into())).description("حفظ الملف");
            let bar = ToolbarBuilder::new("bar")
                .aria_label("أوامر")
                .item(ToolbarItem::command_button("private", button.clone(), cx).label(label))
                .spawn(cx);
            (bar, button)
        });
        let inspect = |cx: &mut gpui::VisualTestContext| {
            button.update(cx, |button, cx| {
                let root = button.attachments().render(div().id("button"), Default::default(), cx);
                assert_eq!(root.a11y_role(), Some(Role::Button));
                let mut node = Node::new(Role::Button);
                root.write_a11y_info(&mut node);
                node
            })
        };
        let node = inspect(cx);
        assert_eq!((node.label(), node.description()), (Some("حفظ"), Some("حفظ الملف")));
        bar.update(cx, |bar, cx| bar.set_items([ToolbarItem::command_button("private", button.clone(), cx)], cx));
        let node = inspect(cx);
        assert_eq!((node.label(), node.description()), (None, None));
    }

    /// A disabled toolbar disables the controls it hosts; one already disabled stays so afterwards (#409).
    #[test]
    fn a_disabled_toolbar_disables_hosted_controls_and_restores_only_those() {
        let mut app = gpui::TestAppContext::single();
        // The window view only lends the builders a context to spawn from.
        let (_, cx) = app.add_window_view(|_, _| gpui::Empty);
        let owner = cx.new(|_| ());
        owner.update(cx, |_, cx| {
            let on = crate::controls::button::Button::new("on").spawn(cx);
            let off = crate::controls::button::Button::new("off").enabled(false).spawn(cx);
            let blocked = crate::controls::button::Button::new("blocked").spawn(cx);
            let toolbar = ToolbarBuilder::new("bar")
                .item(ToolbarItem::command_button("on", on.clone(), cx))
                .item(ToolbarItem::command_button("off", off.clone(), cx))
                .item(ToolbarItem::command_button("blocked", blocked.clone(), cx).enabled(false))
                .spawn(cx);
            for (enabled, expected) in [(false, [false, false]), (true, [true, false])] {
                toolbar.update(cx, |toolbar, cx| toolbar.set_enabled(enabled, cx));
                assert!(!blocked.read(cx).is_enabled());
                assert_eq!([&on, &off].map(|button| button.read(cx).is_enabled()), expected, "toolbar: {enabled}");
            }
        });
    }
}
