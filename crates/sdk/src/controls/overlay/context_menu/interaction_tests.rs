use super::*;
use crate::infra::menu_item::MenuItem;
use gpui::{TestAppContext, MouseClickEvent, px};

fn export() -> MenuItem {
    MenuItem::new("export")
        .label("Export")
        .submenu([MenuItem::new("pdf").label("PDF"), MenuItem::new("png").label("PNG")])
}

#[gpui::test]
fn escape_closes_only_the_innermost_pane(cx: &mut TestAppContext) {
    let (menu, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        cx.bind_keys(ControlKeyProfile::ContextMenu.default_bindings());
        ContextMenu::from_builder(ContextMenu::new("menu").label("Target").item(export()).motion_enabled(false), cx)
    });
    cx.update(|window, app| menu.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-f10 right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-pdf").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-pdf").is_none());
    assert!(cx.debug_bounds("menu-row-export").is_some());
    cx.update(|_, app| assert_eq!(menu.read(app).menu_state.active_path(), Some(MenuPath::Root(0))));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("menu-row-export").is_none());
}

#[gpui::test]
fn hovering_a_submenu_row_moves_the_keyboard_cursor(cx: &mut TestAppContext) {
    let (menu, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        cx.bind_keys(ControlKeyProfile::ContextMenu.default_bindings());
        ContextMenu::from_builder(ContextMenu::new("menu").label("Target").item(export()).motion_enabled(false), cx)
    });
    cx.update(|window, app| menu.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    cx.simulate_keystrokes("menu");
    cx.run_until_parked();
    for id in ["menu-row-export", "menu-row-png"] {
        let center = cx.debug_bounds(id).unwrap().center();
        cx.simulate_mouse_move(center, None, Default::default());
        cx.run_until_parked();
    }
    cx.update(|_, app| {
        assert_eq!(menu.read(app).menu_state.active_path(), Some(MenuPath::Submenu { parent: 0, child: 1 }))
    });
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(menu.read(app).menu_state.active_path(), Some(MenuPath::Submenu { parent: 0, child: 0 }))
    });
}

#[gpui::test]
fn delayed_actions_recheck_the_command_and_open_parent(cx: &mut TestAppContext) {
    let (menu, cx) = cx.add_window_view(|_, cx| {
        ContextMenu::from_builder(ContextMenu::new("menu").items([export(), MenuItem::new("save")]), cx)
    });
    let (child, save) = menu.update(cx, |menu, cx| {
        menu.open_keyboard_menu(cx);
        menu.open_active_submenu(cx);
        let mut clicks = menu.template_handlers("Menu".into(), cx).item_clicks;
        menu.close_active_submenu(cx);
        (clicks.remove(0), clicks.pop().unwrap())
    });
    cx.update(|window, app| child(&ClickEvent::Mouse(MouseClickEvent::default()), window, app));
    menu.update(cx, |menu, cx| {
        assert!(menu.presence.is_logical_open());
        menu.set_items([MenuItem::new("save"), MenuItem::new("delete")], cx);
        menu.open_keyboard_menu(cx);
    });
    let selected = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let _subscription = cx.update(|_, cx| {
        let selected = selected.clone();
        cx.subscribe(&menu, move |_, event: &ContextMenuEvent, _| {
            if let ContextMenuEvent::Select { item_id, .. } = event {
                selected.borrow_mut().push(item_id.clone());
            }
        })
    });
    cx.update(|window, app| save(&ClickEvent::Keyboard(Default::default()), window, app));
    assert_eq!(*selected.borrow(), [SharedString::from("save")]);
}

#[gpui::test]
fn keyboard_reveals_the_active_row_in_both_panes(cx: &mut TestAppContext) {
    let (menu, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        cx.bind_keys(ControlKeyProfile::ContextMenu.default_bindings());
        let rows = |prefix: &'static str| (0..120).map(move |i| MenuItem::new(format!("{prefix}-{i}")).label("Item"));
        let parent = MenuItem::new("more")
            .label("More")
            .submenu(rows("child").chain([MenuItem::new("last").label("Last")]));
        ContextMenu::from_builder(
            ContextMenu::new("menu").label("Actions").items(rows("item").chain([parent])).motion_enabled(false),
            cx,
        )
    });
    cx.update(|window, app| menu.read(app).focus_handle(app).focus(window, app));
    cx.run_until_parked();
    for (keys, id) in [
        ("menu end", "menu-row-more"),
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
fn accessible_target_uses_keyboard_placement_and_live_names(cx: &mut TestAppContext) {
    use crate::infra::label::UiText;
    use crate::infra::popup_placement::{layout_direction, set_layout_direction};
    use gpui::{
        Element, Role,
        accesskit::{Action, Node},
    };
    let (menu, cx) = cx.add_window_view(|_, cx| {
        let title = UiText::localized(|cx| match layout_direction(cx) {
            LayoutDirection::LeftToRight => "Page".into(),
            LayoutDirection::RightToLeft => "صفحة".into(),
        });
        ContextMenu::from_builder(
            ContextMenu::new("internal")
                .label(title)
                .items([MenuItem::new("disabled").enabled(false), export()])
                .motion_enabled(false),
            cx,
        )
    });
    menu.update_in(cx, |menu, window, cx| {
        let target = |menu: &mut ContextMenu, window: &mut Window, cx: &mut Context<ContextMenu>| {
            let root = menu.target_root(window, cx);
            assert_eq!(root.a11y_role(), Some(Role::Group));
            let mut node = Node::new(Role::Group);
            root.write_a11y_info(&mut node);
            node
        };
        let closed = target(menu, window, cx);
        assert_eq!(closed.label(), Some("Page"));
        assert_eq!(closed.is_expanded(), Some(false));
        assert!(closed.supports_action(Action::ShowContextMenu) && closed.supports_action(Action::Expand));
        assert!(!closed.supports_action(Action::Click));
        menu.accessible_action(Action::ShowContextMenu, window, cx);
        assert!(menu.focus_handle(cx).is_focused(window));
        assert_eq!(menu.anchor, MenuAnchor::Target);
        assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Root(1)));
        set_layout_direction(LayoutDirection::RightToLeft, cx);
        let open = target(menu, window, cx);
        assert_eq!(open.label(), Some("صفحة"));
        assert_eq!(open.is_expanded(), Some(true));
        assert!(open.supports_action(Action::Collapse) && !open.supports_action(Action::Expand));
        let id = "export".into();
        menu.set_submenu_expanded(&id, true, cx);
        assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Submenu { parent: 1, child: 0 }));
        menu.set_submenu_expanded(&id, false, cx);
        assert_eq!(menu.menu_state.active_path(), Some(MenuPath::Root(1)));
        menu.accessible_action(Action::Collapse, window, cx);
        menu.set_aria_label(Some("إجراءات الصفحة".into()), cx);
        assert_eq!(target(menu, window, cx).label(), Some("إجراءات الصفحة"));
        menu.set_aria_label(None, cx);
        assert_eq!(target(menu, window, cx).label(), Some("صفحة"));
        menu.set_label("", cx);
        menu.set_enabled(false, cx);
        menu.accessible_action(Action::ShowContextMenu, window, cx);
        let disabled = target(menu, window, cx);
        assert_eq!(disabled.label(), None);
        assert_eq!(disabled.is_expanded(), Some(false));
        assert!(!disabled.supports_action(Action::ShowContextMenu) && !disabled.supports_action(Action::Expand));
    });
}

#[gpui::test]
fn exiting_submenu_does_not_consume_the_next_root_command(cx: &mut TestAppContext) {
    use crate::motion::{Easing, Transition};
    use std::time::Duration;
    let (menu, cx) = cx.add_window_view(|window, cx| {
        window.activate_window();
        ContextMenu::from_builder(
            ContextMenu::new("target")
                .label("Target")
                .items([export(), MenuItem::new("save").label("Save")])
                .motion(|motion| motion.submenu.exit = Transition::timed(Duration::from_secs(1), Easing::Linear)),
            cx,
        )
    });
    menu.update(cx, |menu, cx| {
        menu.open_keyboard_menu(cx);
        menu.open_active_submenu(cx);
        menu.submenu_presence.snap_open(true);
        menu.close_active_submenu(cx);
        assert!(!menu.submenu_presence.is_logical_open() && menu.submenu_presence.should_paint());
    });
    cx.run_until_parked();
    let pdf = cx.debug_bounds("menu-row-pdf").unwrap();
    cx.simulate_click(pdf.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, app| assert!(menu.read(app).presence.is_logical_open()));
    let save = cx.debug_bounds("menu-row-save").unwrap();
    cx.simulate_click(save.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, app| assert!(!menu.read(app).presence.is_logical_open()));
}
