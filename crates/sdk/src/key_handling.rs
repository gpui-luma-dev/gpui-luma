use gpui::{Action, App, KeyBinding, SharedString, actions};

pub(crate) fn context_key(event: &gpui::KeyDownEvent) -> bool {
    let key = &event.keystroke;
    matches!(key.key.as_str(), "menu" | "contextmenu") && key.modifiers == gpui::Modifiers::default()
        || key.key == "f10" && key.modifiers == gpui::Modifiers::shift()
}

/// Activate the focused control. `key` is the key the binding is for; it travels to the control's press events, so
/// a binding of your own should name it.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = luma_controls, no_json)]
pub struct ActivateControl {
    pub key: SharedString,
}

impl ActivateControl {
    pub fn key(key: impl Into<SharedString>) -> Self {
        Self { key: key.into() }
    }
}

actions!(
    luma_controls,
    [
        OpenControl,
        CommitSelection,
        SelectNextItem,
        SelectPreviousItem,
        SelectNextRow,
        SelectPreviousRow,
        SelectFirstItem,
        SelectLastItem,
        OpenSubmenu,
        CloseSubmenu,
        IncreaseValue,
        DecreaseValue,
        IncreaseValueLarge,
        DecreaseValueLarge,
        MoveToStart,
        MoveToEnd,
        RemoveValue,
        OpenContextMenu
    ]
);

// A hosted menu or selector also listens for SelectNextItem/SelectPreviousItem
// to move vertically. Keep physical arrows distinct from those actions.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = luma_controls, no_json)]
pub(crate) struct GroupArrow {
    pub right: bool,
}

// Physical arrows follow the current reading direction. Explicit ExpandNode
// and CollapseNode bindings always retain their semantic meaning.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = luma_controls, no_json)]
pub(crate) struct TreeArrow {
    pub right: bool,
}

// Physical movement depends on the track's orientation and resolved minimum.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = luma_controls, no_json)]
pub(crate) struct SliderArrow {
    pub horizontal: bool,
    pub positive: bool,
}

const COMMAND_CONTEXT: &str = "LumaCommandControl";
const CHOICE_CONTEXT: &str = "LumaChoiceControl";
// SDK controls add this to their context to receive the crate's direction-aware arrow actions.
// A context without it receives the public actions.
const PHYSICAL_ARROWS: &str = "LumaPhysicalArrows";
const RANGE_VALUE_CONTEXT: &str = "LumaRangeValue";
const SCROLL_OFFSET_CONTEXT: &str = "LumaScrollOffset";
const MENU_CONTROL_CONTEXT: &str = "LumaMenuControl";
const SELECTOR_CONTROL_CONTEXT: &str = "LumaSelectorControl";
const CONTEXT_MENU_CONTROL_CONTEXT: &str = "LumaContextMenuControl";
const NAVIGATION_CONTEXT: &str = "LumaNavigationControl";
const TAB_LIST_CONTEXT: &str = "LumaTabList";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ControlKeyProfile {
    Command,
    Choice,
    RangeValue,
    ScrollOffset,
    Menu,
    Selector,
    TreeView,
    TreeViewExtended,
    ContextMenu,
    Navigation,
    TabList,
}

impl ControlKeyProfile {
    pub const fn context(self) -> &'static str {
        match self {
            Self::Command => COMMAND_CONTEXT,
            Self::Choice => CHOICE_CONTEXT,
            Self::RangeValue => RANGE_VALUE_CONTEXT,
            Self::ScrollOffset => SCROLL_OFFSET_CONTEXT,
            Self::Menu => MENU_CONTROL_CONTEXT,
            Self::Selector => SELECTOR_CONTROL_CONTEXT,
            Self::TreeView => "LumaTreeView",
            Self::TreeViewExtended => "LumaTreeViewExtended",
            Self::ContextMenu => CONTEXT_MENU_CONTROL_CONTEXT,
            Self::Navigation => NAVIGATION_CONTEXT,
            Self::TabList => TAB_LIST_CONTEXT,
        }
    }

    /// Key context for an SDK control that resolves arrows itself.
    pub(crate) fn physical_context(self) -> gpui::KeyContext {
        let mut context = gpui::KeyContext::default();
        context.add(self.context());
        context.add(PHYSICAL_ARROWS);
        context
    }

    /// Key context for a menu host in the current reading direction. Recompute on each render
    /// so the physical arrows mapped to OpenSubmenu and CloseSubmenu follow the locale.
    pub fn menu_context(self, cx: &App) -> gpui::KeyContext {
        use crate::infra::{label::ReadingDirection, popup_placement::LayoutDirection};
        let mut context = gpui::KeyContext::default();
        context.add(self.context());
        if ReadingDirection::of(cx) == LayoutDirection::RightToLeft {
            context.add("LumaMenuRtl");
        }
        context
    }

    pub fn default_bindings(self) -> Vec<KeyBinding> {
        let context = self.context();
        let public = format!("{context} && !{PHYSICAL_ARROWS}");
        let physical = format!("{context} && {PHYSICAL_ARROWS}");

        match self {
            Self::Command => vec![
                KeyBinding::new("enter", ActivateControl::key("enter"), Some(context)),
                KeyBinding::new("space", ActivateControl::key("space"), Some(context)),
            ],
            Self::Choice => vec![KeyBinding::new("space", ActivateControl::key("space"), Some(context))],
            Self::RangeValue => vec![
                KeyBinding::new("left", DecreaseValue, Some(&public)),
                KeyBinding::new("down", DecreaseValue, Some(&public)),
                KeyBinding::new("right", IncreaseValue, Some(&public)),
                KeyBinding::new("up", IncreaseValue, Some(&public)),
                KeyBinding::new("left", SliderArrow { horizontal: true, positive: false }, Some(&physical)),
                KeyBinding::new("down", SliderArrow { horizontal: false, positive: false }, Some(&physical)),
                KeyBinding::new("right", SliderArrow { horizontal: true, positive: true }, Some(&physical)),
                KeyBinding::new("up", SliderArrow { horizontal: false, positive: true }, Some(&physical)),
                KeyBinding::new("pagedown", DecreaseValueLarge, Some(context)),
                KeyBinding::new("pageup", IncreaseValueLarge, Some(context)),
                KeyBinding::new("home", MoveToStart, Some(context)),
                KeyBinding::new("end", MoveToEnd, Some(context)),
                KeyBinding::new("delete", RemoveValue, Some(context)),
                KeyBinding::new("backspace", RemoveValue, Some(context)),
            ],
            Self::ScrollOffset => {
                let vertical = format!("{context} && !LumaScrollHorizontal");
                // A host that names no orientation takes all four arrows.
                let unoriented = format!("{context} && !LumaScrollHorizontal && !LumaScrollVertical");
                let ltr = format!("{context} && LumaScrollHorizontal && !LumaScrollRtl");
                let rtl = format!("{context} && LumaScrollHorizontal && LumaScrollRtl");
                vec![
                    KeyBinding::new("up", DecreaseValue, Some(&vertical)),
                    KeyBinding::new("down", IncreaseValue, Some(&vertical)),
                    KeyBinding::new("left", DecreaseValue, Some(&unoriented)),
                    KeyBinding::new("right", IncreaseValue, Some(&unoriented)),
                    KeyBinding::new("left", DecreaseValue, Some(&ltr)),
                    KeyBinding::new("right", IncreaseValue, Some(&ltr)),
                    KeyBinding::new("right", DecreaseValue, Some(&rtl)),
                    KeyBinding::new("left", IncreaseValue, Some(&rtl)),
                    KeyBinding::new("pagedown", IncreaseValueLarge, Some(context)),
                    KeyBinding::new("pageup", DecreaseValueLarge, Some(context)),
                    KeyBinding::new("home", MoveToStart, Some(context)),
                    KeyBinding::new("end", MoveToEnd, Some(context)),
                ]
            }
            Self::Menu | Self::ContextMenu | Self::Navigation => {
                let ltr = format!("{context} && !LumaMenuRtl");
                let rtl = format!("{context} && LumaMenuRtl");
                let mut bindings = vec![
                    KeyBinding::new("down", SelectNextItem, Some(context)),
                    KeyBinding::new("up", SelectPreviousItem, Some(context)),
                    KeyBinding::new("home", SelectFirstItem, Some(context)),
                    KeyBinding::new("end", SelectLastItem, Some(context)),
                    KeyBinding::new("cmd-up", SelectFirstItem, Some(context)),
                    KeyBinding::new("cmd-down", SelectLastItem, Some(context)),
                    KeyBinding::new("ctrl-a", SelectFirstItem, Some(context)),
                    KeyBinding::new("ctrl-e", SelectLastItem, Some(context)),
                    KeyBinding::new("right", OpenSubmenu, Some(&ltr)),
                    KeyBinding::new("left", CloseSubmenu, Some(&ltr)),
                    KeyBinding::new("left", OpenSubmenu, Some(&rtl)),
                    KeyBinding::new("right", CloseSubmenu, Some(&rtl)),
                    KeyBinding::new("enter", ActivateControl::key("enter"), Some(context)),
                    KeyBinding::new("space", ActivateControl::key("space"), Some(context)),
                ];
                bindings.push(KeyBinding::new("escape", crate::focus::EscapeFocus, Some(context)));
                if self == Self::ContextMenu {
                    bindings.push(KeyBinding::new("shift-f10", OpenContextMenu, Some(context)));
                    bindings.push(KeyBinding::new("menu", OpenContextMenu, Some(context)));
                }
                bindings
            }
            Self::Selector => vec![
                KeyBinding::new("escape", crate::focus::EscapeFocus, Some(context)),
                KeyBinding::new("down", SelectNextItem, Some(context)),
                KeyBinding::new("up", SelectPreviousItem, Some(context)),
                KeyBinding::new("pagedown", IncreaseValueLarge, Some(context)),
                KeyBinding::new("pageup", DecreaseValueLarge, Some(context)),
                KeyBinding::new("home", SelectFirstItem, Some(context)),
                KeyBinding::new("end", SelectLastItem, Some(context)),
                KeyBinding::new("cmd-up", SelectFirstItem, Some(context)),
                KeyBinding::new("cmd-down", SelectLastItem, Some(context)),
                KeyBinding::new("ctrl-a", SelectFirstItem, Some(context)),
                KeyBinding::new("ctrl-e", SelectLastItem, Some(context)),
                KeyBinding::new("enter", ActivateControl::key("enter"), Some(context)),
                KeyBinding::new("space", ActivateControl::key("space"), Some(context)),
            ],
            Self::TreeView => vec![
                KeyBinding::new("escape", crate::focus::EscapeFocus, Some(context)),
                KeyBinding::new("down", SelectNextItem, Some(context)),
                KeyBinding::new("up", SelectPreviousItem, Some(context)),
                KeyBinding::new("pagedown", IncreaseValueLarge, Some(context)),
                KeyBinding::new("pageup", DecreaseValueLarge, Some(context)),
                KeyBinding::new("home", SelectFirstItem, Some(context)),
                KeyBinding::new("end", SelectLastItem, Some(context)),
                KeyBinding::new("cmd-up", SelectFirstItem, Some(context)),
                KeyBinding::new("cmd-down", SelectLastItem, Some(context)),
                KeyBinding::new("ctrl-a", SelectFirstItem, Some(context)),
                KeyBinding::new("ctrl-e", SelectLastItem, Some(context)),
                KeyBinding::new("right", crate::controls::tree_view::ExpandNode, Some(&public)),
                KeyBinding::new("left", crate::controls::tree_view::CollapseNode, Some(&public)),
                KeyBinding::new("right", TreeArrow { right: true }, Some(&physical)),
                KeyBinding::new("left", TreeArrow { right: false }, Some(&physical)),
                KeyBinding::new("enter", ActivateControl::key("enter"), Some(context)),
                KeyBinding::new("space", ActivateControl::key("space"), Some(context)),
            ],
            Self::TreeViewExtended => vec![
                KeyBinding::new("escape", crate::focus::EscapeFocus, Some(context)),
                KeyBinding::new("pagedown", IncreaseValueLarge, Some(context)),
                KeyBinding::new("pageup", DecreaseValueLarge, Some(context)),
                KeyBinding::new("right", crate::controls::tree_view::ExpandNode, Some(&public)),
                KeyBinding::new("left", crate::controls::tree_view::CollapseNode, Some(&public)),
                KeyBinding::new("right", TreeArrow { right: true }, Some(&physical)),
                KeyBinding::new("left", TreeArrow { right: false }, Some(&physical)),
            ],
            Self::TabList => vec![
                KeyBinding::new("escape", crate::focus::EscapeFocus, Some(context)),
                KeyBinding::new("left", SelectPreviousItem, Some(&public)),
                KeyBinding::new("right", SelectNextItem, Some(&public)),
                KeyBinding::new("left", GroupArrow { right: false }, Some(&physical)),
                KeyBinding::new("right", GroupArrow { right: true }, Some(&physical)),
                KeyBinding::new("up", SelectPreviousRow, Some(context)),
                KeyBinding::new("down", SelectNextRow, Some(context)),
                KeyBinding::new("home", SelectFirstItem, Some(context)),
                KeyBinding::new("end", SelectLastItem, Some(context)),
                KeyBinding::new("cmd-left", SelectFirstItem, Some(context)),
                KeyBinding::new("cmd-right", SelectLastItem, Some(context)),
                KeyBinding::new("ctrl-a", SelectFirstItem, Some(context)),
                KeyBinding::new("ctrl-e", SelectLastItem, Some(context)),
                KeyBinding::new("enter", ActivateControl::key("enter"), Some(context)),
                KeyBinding::new("space", ActivateControl::key("space"), Some(context)),
            ],
        }
    }
}

pub fn bind_default_control_keys(cx: &mut App) {
    cx.bind_keys(default_control_key_bindings());
}

pub fn default_control_key_bindings() -> Vec<KeyBinding> {
    [
        ControlKeyProfile::Command,
        ControlKeyProfile::Choice,
        ControlKeyProfile::RangeValue,
        ControlKeyProfile::ScrollOffset,
        ControlKeyProfile::Menu,
        ControlKeyProfile::Selector,
        ControlKeyProfile::TreeView,
        ControlKeyProfile::TreeViewExtended,
        ControlKeyProfile::ContextMenu,
        ControlKeyProfile::Navigation,
        ControlKeyProfile::TabList,
    ]
    .into_iter()
    .flat_map(ControlKeyProfile::default_bindings)
    .collect()
}

#[cfg(test)]
mod tests {
    use gpui::{Action, KeyBinding, Keystroke};

    use super::{
        ActivateControl, CloseSubmenu, ControlKeyProfile, DecreaseValueLarge, IncreaseValue, IncreaseValueLarge,
        OpenSubmenu, SelectFirstItem, SelectLastItem, SelectNextItem, SelectNextRow, SelectPreviousItem,
        SelectPreviousRow, default_control_key_bindings,
    };

    #[test]
    fn host_contexts_receive_public_actions_and_sdk_contexts_physical_ones() {
        use gpui::{Context, FocusHandle, IntoElement, KeyContext, Render, TestAppContext, Window, div, prelude::*};
        use std::{cell::RefCell, rc::Rc};
        use crate::controls::tree_view::{CollapseNode, ExpandNode};
        use super::DecreaseValue;

        struct Host {
            context: KeyContext,
            focus: FocusHandle,
            seen: Rc<RefCell<Vec<&'static str>>>,
        }

        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                macro_rules! record {
                    ($root:expr, $($action:ident),+) => {
                        $root$(.on_action({
                            let seen = self.seen.clone();
                            move |_: &$action, _, _| seen.borrow_mut().push(stringify!($action))
                        }))+
                    };
                }
                let root = div().track_focus(&self.focus).key_context(self.context.clone());
                record!(
                    root,
                    DecreaseValue,
                    IncreaseValue,
                    SelectPreviousItem,
                    SelectNextItem,
                    CollapseNode,
                    ExpandNode
                )
            }
        }

        let public = |profile: ControlKeyProfile| KeyContext::parse(profile.context()).unwrap();
        for (context, expected) in [
            (public(ControlKeyProfile::RangeValue), &["DecreaseValue", "IncreaseValue"][..]),
            (public(ControlKeyProfile::ScrollOffset), &["DecreaseValue", "IncreaseValue"]),
            (public(ControlKeyProfile::TabList), &["SelectPreviousItem", "SelectNextItem"]),
            (public(ControlKeyProfile::TreeView), &["CollapseNode", "ExpandNode"]),
            (public(ControlKeyProfile::TreeViewExtended), &["CollapseNode", "ExpandNode"]),
            (ControlKeyProfile::RangeValue.physical_context(), &[]),
            (ControlKeyProfile::TabList.physical_context(), &[]),
            (ControlKeyProfile::TreeView.physical_context(), &[]),
        ] {
            let mut app = TestAppContext::single();
            app.update(|cx| cx.bind_keys(default_control_key_bindings()));
            let seen = Rc::new(RefCell::new(Vec::new()));
            let (host, cx) = app.add_window_view(|_, cx| Host {
                context: context.clone(),
                focus: cx.focus_handle(),
                seen: seen.clone(),
            });
            cx.update(|window, cx| host.read(cx).focus.clone().focus(window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("left right");
            assert_eq!(seen.borrow().as_slice(), expected, "{context:?}");
        }
    }

    #[test]
    fn default_control_key_bindings_are_parseable() {
        assert_eq!(default_control_key_bindings().len(), 128);
    }

    #[test]
    fn profile_binding_counts_are_stable() {
        assert_eq!(ControlKeyProfile::Command.default_bindings().len(), 2);
        assert_eq!(ControlKeyProfile::Choice.default_bindings().len(), 1);
        assert_eq!(ControlKeyProfile::RangeValue.default_bindings().len(), 14);
        assert_eq!(ControlKeyProfile::ScrollOffset.default_bindings().len(), 12);
        assert_eq!(ControlKeyProfile::Menu.default_bindings().len(), 15);
        assert_eq!(ControlKeyProfile::Selector.default_bindings().len(), 13);
        assert_eq!(ControlKeyProfile::TreeView.default_bindings().len(), 17);
        assert_eq!(ControlKeyProfile::TreeViewExtended.default_bindings().len(), 7);
        assert_eq!(ControlKeyProfile::ContextMenu.default_bindings().len(), 17);
        assert_eq!(ControlKeyProfile::Navigation.default_bindings().len(), 15);
        assert_eq!(ControlKeyProfile::TabList.default_bindings().len(), 15);
    }

    #[test]
    fn range_value_and_scroll_offset_profiles_have_different_vertical_semantics() {
        let range = ControlKeyProfile::RangeValue.default_bindings();
        let scroll = ControlKeyProfile::ScrollOffset.default_bindings();

        assert!(has_binding::<super::SliderArrow>(&range, "down"));
        assert!(has_binding::<IncreaseValueLarge>(&range, "pageup"));
        assert!(has_binding::<IncreaseValue>(&scroll, "down"));
        assert!(has_binding::<DecreaseValueLarge>(&scroll, "pageup"));
    }

    #[test]
    fn navigation_profile_binds_collection_accelerators() {
        let bindings = ControlKeyProfile::Navigation.default_bindings();

        assert!(has_binding::<SelectPreviousItem>(&bindings, "up"));
        assert!(has_binding::<SelectNextItem>(&bindings, "down"));
        assert!(has_binding::<SelectFirstItem>(&bindings, "home"));
        assert!(has_binding::<SelectLastItem>(&bindings, "end"));
        assert!(has_binding::<SelectFirstItem>(&bindings, "cmd-up"));
        assert!(has_binding::<SelectLastItem>(&bindings, "cmd-down"));
        assert!(has_binding::<SelectFirstItem>(&bindings, "ctrl-a"));
        assert!(has_binding::<SelectLastItem>(&bindings, "ctrl-e"));
        assert!(has_binding::<OpenSubmenu>(&bindings, "right"));
        assert!(has_binding::<CloseSubmenu>(&bindings, "left"));
        assert!(has_binding::<OpenSubmenu>(&bindings, "left"));
        assert!(has_binding::<CloseSubmenu>(&bindings, "right"));
        assert!(has_binding::<ActivateControl>(&bindings, "enter"));
        assert!(has_binding::<ActivateControl>(&bindings, "space"));
    }

    #[test]
    fn tab_list_profile_binds_roving_tab_accelerators() {
        let bindings = ControlKeyProfile::TabList.default_bindings();

        assert!(has_binding::<super::GroupArrow>(&bindings, "left"));
        assert!(has_binding::<SelectPreviousRow>(&bindings, "up"));
        assert!(has_binding::<super::GroupArrow>(&bindings, "right"));
        assert!(has_binding::<SelectNextRow>(&bindings, "down"));
        assert!(has_binding::<SelectFirstItem>(&bindings, "home"));
        assert!(has_binding::<SelectLastItem>(&bindings, "end"));
        assert!(has_binding::<SelectFirstItem>(&bindings, "cmd-left"));
        assert!(has_binding::<SelectLastItem>(&bindings, "cmd-right"));
        assert!(has_binding::<SelectFirstItem>(&bindings, "ctrl-a"));
        assert!(has_binding::<SelectLastItem>(&bindings, "ctrl-e"));
        assert!(has_binding::<ActivateControl>(&bindings, "enter"));
        assert!(has_binding::<ActivateControl>(&bindings, "space"));
    }

    fn has_binding<A: Action>(bindings: &[KeyBinding], keystrokes: &'static str) -> bool {
        let expected = Keystroke::parse(keystrokes).expect("valid test keystroke");
        bindings.iter().any(|binding| {
            binding.keystrokes().len() == 1
                && {
                    let actual = binding.keystrokes()[0].inner();
                    actual.key == expected.key && actual.modifiers == expected.modifiers
                }
                && binding.action().as_any().is::<A>()
        })
    }
}
