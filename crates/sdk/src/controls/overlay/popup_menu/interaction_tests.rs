use super::*;
use crate::infra::menu_item::MenuItem;
use gpui::{TestAppContext, MouseClickEvent, px};

#[gpui::test]
fn escape_returns_to_the_parent_before_dismissing_the_menu(cx: &mut TestAppContext) {
    let (menu, cx) = cx.add_window_view(|_, cx| {
        let parent = MenuItem::new("export").submenu([MenuItem::new("pdf")]);
        PopupMenu::from_builder(PopupMenu::new("menu").items([parent]), cx)
    });
    menu.update_in(cx, |menu, window, cx| {
        for hover in [false, true] {
            menu.open_menu_at_boundary(true, cx);
            if hover {
                menu.handle_item_hover(0, true, cx);
            } else {
                menu.open_active_submenu(cx);
            }
            assert_eq!(menu.menu_state.open_submenu(), Some(0));
            menu.handle_escape_focus(&EscapeFocus, window, cx);
            assert!(menu.lifecycle.is_open());
            assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Root(0)));
            assert_eq!(menu.menu_state.open_submenu(), None);
            menu.handle_escape_focus(&EscapeFocus, window, cx);
            assert!(!menu.lifecycle.is_open());
        }
    });
}

#[gpui::test]
fn delayed_click_never_activates_a_replacement_or_a_closed_submenu(cx: &mut TestAppContext) {
    let (menu, cx) =
        cx.add_window_view(|_, cx| PopupMenu::from_builder(PopupMenu::new("menu").items([MenuItem::new("old")]), cx));
    let old = menu.update(cx, |menu, cx| {
        menu.open_menu_at_boundary(true, cx);
        menu.template_handlers("Menu".into(), cx).item_clicks.remove(0)
    });
    let child = menu.update(cx, |menu, cx| {
        menu.set_items([MenuItem::new("new"), MenuItem::new("parent").submenu([MenuItem::new("child")])], cx);
        menu.open_menu_at_boundary(false, cx);
        menu.open_active_submenu(cx);
        let child = menu.template_handlers("Menu".into(), cx).item_clicks.remove(1);
        menu.close_active_submenu(cx);
        child
    });
    for click in [old, child] {
        cx.update(|window, cx| click(&ClickEvent::Mouse(MouseClickEvent::default()), window, cx));
        cx.update(|_, cx| assert!(menu.read(cx).lifecycle.is_open()));
    }

    // An accessible click still works when the same command moves to a new row.
    let moved = menu.update(cx, |menu, cx| {
        let click = menu.template_handlers("Menu".into(), cx).item_clicks.remove(0);
        menu.set_items([MenuItem::separator("divider"), MenuItem::new("new").label("جديد")], cx);
        menu.open_menu_at_boundary(true, cx);
        click
    });
    cx.update(|window, cx| moved(&ClickEvent::Keyboard(Default::default()), window, cx));
    cx.update(|_, cx| assert!(!menu.read(cx).lifecycle.is_open()));
}

#[gpui::test]
fn keyboard_reveals_the_active_row_in_both_panes(cx: &mut TestAppContext) {
    let (menu, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        cx.bind_keys(ControlKeyProfile::Menu.default_bindings());
        let rows = |prefix: &'static str| (0..120).map(move |i| MenuItem::new(format!("{prefix}-{i}")).label("Item"));
        let parent = MenuItem::new("more")
            .label("More")
            .submenu(rows("child").chain([MenuItem::new("last").label("Last")]));
        PopupMenu::from_builder(
            PopupMenu::new("menu").label("Actions").items(rows("item").chain([parent])).motion_enabled(false),
            cx,
        )
    });
    cx.update(|window, app| menu.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    for (keys, id) in [
        ("space end", "menu-row-more"),
        ("right end", "menu-row-last"),
        ("home", "menu-row-child-0"),
        ("left home", "menu-row-item-0"),
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let bounds = cx.debug_bounds(id).unwrap();
        let viewport = cx.update(|_, app| {
            let menu = menu.read(app);
            match menu.menu_state.active_path().unwrap() {
                MenuPath::Root(_) => menu.root_scroll.bounds(),
                MenuPath::Submenu { .. } => menu.submenu_scroll.bounds(),
            }
        });
        assert!(
            bounds.top() >= viewport.top() - px(1.) && bounds.bottom() <= viewport.bottom() + px(1.),
            "{keys}: {bounds:?} in {viewport:?}"
        );
    }
}

#[gpui::test]
fn trigger_and_submenu_follow_localized_names_and_enabled_state(cx: &mut TestAppContext) {
    use crate::infra::label::UiText;
    use crate::infra::popup_placement::{LayoutDirection, layout_direction, set_layout_direction};
    use gpui::{
        Element, Role,
        accesskit::{Action, Node},
    };

    let (menu, cx) = cx.add_window_view(|_, cx| {
        let actions = UiText::localized(|cx| match layout_direction(cx) {
            LayoutDirection::LeftToRight => "Actions".into(),
            LayoutDirection::RightToLeft => "إجراءات".into(),
        });
        PopupMenu::from_builder(
            PopupMenu::new("internal-id")
                .label(actions)
                .items([
                    MenuItem::new("disabled").enabled(false),
                    MenuItem::new("export")
                        .label("Export")
                        .submenu([MenuItem::separator("divider"), MenuItem::new("pdf").label("PDF")]),
                ])
                .motion_enabled(false),
            cx,
        )
    });
    menu.update_in(cx, |menu, window, cx| {
        let trigger = |menu: &mut PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>| {
            let root = menu.trigger_root(window, cx);
            assert_eq!(root.a11y_role(), Some(Role::Button));
            let mut node = Node::new(Role::Button);
            root.write_a11y_info(&mut node);
            node
        };
        let closed = trigger(menu, window, cx);
        assert_eq!(closed.label(), Some("Actions"));
        assert_eq!(closed.is_expanded(), Some(false));
        assert!(closed.supports_action(Action::Expand) && closed.supports_action(Action::Click));
        menu.set_expanded(true, window, cx);
        assert!(menu.focus_handle(cx).is_focused(window));
        assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Root(1)));
        set_layout_direction(LayoutDirection::RightToLeft, cx);
        let open = trigger(menu, window, cx);
        assert_eq!(open.label(), Some("إجراءات"));
        assert_eq!(open.is_expanded(), Some(true));
        assert!(open.supports_action(Action::Collapse) && !open.supports_action(Action::Expand));
        let export = "export".into();
        menu.set_submenu_expanded(&export, true, cx);
        assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Submenu { parent: 1, child: 1 }));
        menu.set_submenu_expanded(&export, false, cx);
        assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Root(1)));
        menu.set_expanded(false, window, cx);
        menu.set_aria_label(Some("القائمة".into()), cx);
        assert_eq!(trigger(menu, window, cx).label(), Some("القائمة"));
        menu.set_aria_label(None, cx);
        menu.set_label("", cx);
        menu.set_enabled(false, cx);
        menu.set_expanded(true, window, cx);
        let disabled = trigger(menu, window, cx);
        assert_eq!(disabled.label(), None);
        assert_eq!(disabled.is_expanded(), Some(false));
        assert!(!disabled.supports_action(Action::Expand) && !disabled.supports_action(Action::Click));
    });
}

#[gpui::test]
fn split_actions_keep_focus_and_recheck_each_face_before_dispatch(cx: &mut TestAppContext) {
    use crate::infra::trigger::TriggerOpenOn;
    use std::{cell::Cell, rc::Rc};
    let (popup, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        PopupMenu::from_builder(
            PopupMenu::new("split")
                .split()
                .open_on(TriggerOpenOn::Press)
                .motion_enabled(false)
                .items([MenuItem::new("disabled").enabled(false), MenuItem::new("save")]),
            cx,
        )
    });
    let activated = Rc::new(Cell::new(0));
    let _subscription = cx.update(|_, cx| {
        let activated = activated.clone();
        cx.subscribe(&popup, move |_, event: &PopupMenuEvent, _| {
            if matches!(event, PopupMenuEvent::Activate) {
                activated.set(activated.get() + 1);
            }
        })
    });
    let faces = popup.update(cx, |popup, cx| popup.template_handlers("Save".into(), cx).split_faces.unwrap());
    cx.update(|window, cx| (faces.activate_primary)(window, cx));
    assert_eq!(activated.get(), 1);
    popup.update(cx, |popup, cx| popup.set_primary_enabled(false, cx));
    cx.update(|window, cx| {
        (faces.activate_primary)(window, cx);
        (faces.set_menu_expanded)(true, window, cx);
        (faces.set_menu_expanded)(true, window, cx);
        let popup = popup.read(cx);
        assert!(popup.focus_handle(cx).is_focused(window));
        assert!(popup.lifecycle.is_open());
        assert_eq!(popup.menu_state.active_path(), Some(MenuPath::Root(1)));
    });
    assert_eq!(activated.get(), 1);
    cx.update(|window, cx| {
        (faces.set_menu_expanded)(false, window, cx);
        assert!(!popup.read(cx).lifecycle.is_open());
        assert!(popup.read(cx).focus_handle(cx).is_focused(window));
    });
    popup.update(cx, |popup, cx| {
        popup.set_primary_enabled(true, cx);
        popup.set_enabled(false, cx);
    });
    cx.update(|window, cx| {
        (faces.activate_primary)(window, cx);
        (faces.set_menu_expanded)(true, window, cx);
        assert!(!popup.read(cx).lifecycle.is_open());
    });
    assert_eq!(activated.get(), 1);
}
