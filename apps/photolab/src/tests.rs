use gpui::{TestAppContext, VisualTestContext, px};
use xgpui_luma::controls::sidebar::SidebarEvent;

use crate::app::{Destination, PhotolabApp};
use crate::style::*;

fn open(app: &mut TestAppContext) -> (gpui::Entity<PhotolabApp>, VisualTestContext) {
    let (window, view) = app.update(|cx| {
        xgpui_luma::init(cx).unwrap();
        crate::titlebar::open(cx, None).unwrap()
    });
    let visual = VisualTestContext::from_window(window.into(), app);
    visual.run_until_parked();
    (view, visual)
}

fn assert_aligned(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let separator = cx.debug_bounds("photolab-separator").unwrap();
    let workspace = cx.debug_bounds("photolab-workspace").unwrap();
    assert!(
        (separator.origin.x - workspace.origin.x).abs() <= px(1.0),
        "separator {separator:?}, workspace {workspace:?}"
    );
    assert_eq!(cx.debug_bounds("photolab-sidebar-fill").unwrap().right(), workspace.left());
    assert!(separator.bottom() < workspace.top(), "the two separators must remain disconnected");
    assert_eq!(cx.debug_bounds("photolab-rail-bounds").unwrap().size.width, RAIL_WIDTH);
    let title = cx.debug_bounds("photolab-title-label").unwrap();
    let toggle = cx.debug_bounds("photolab-toggle-sidebar").unwrap();
    assert!((title.center().y - toggle.center().y).abs() <= px(1.0), "title {title:?}, toggle {toggle:?}");
}

#[test]
fn shell_opens_aligned_on_develop() {
    let mut app = TestAppContext::single();
    let (view, mut cx) = open(&mut app);
    assert_aligned(&mut cx);
    cx.update(|_, cx| assert_eq!(view.read(cx).destination(), Destination::Develop));
}

#[test]
fn rail_activation_switches_every_destination_and_back() {
    let mut app = TestAppContext::single();
    let (view, mut cx) = open(&mut app);
    for destination in Destination::ALL.into_iter().chain([Destination::Develop]) {
        let rail = cx.update(|_, cx| view.read(cx).rail_navigation().clone());
        rail.update(&mut cx, |_, cx| cx.emit(SidebarEvent::Activate { item_id: destination.id().into() }));
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).destination(), destination));
        assert_aligned(&mut cx);
    }
}

#[test]
fn sidebar_toggle_collapses_and_restores_the_aligned_layout() {
    let mut app = TestAppContext::single();
    let (view, mut cx) = open(&mut app);
    let toggle = cx.debug_bounds("photolab-toggle-sidebar").unwrap().center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    let workspace = cx.debug_bounds("photolab-workspace").unwrap();
    assert_eq!(workspace.left(), RAIL_WIDTH + CANVAS_BORDER, "the hidden sidebar leaves only the rail");
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    assert_aligned(&mut cx);
    cx.update(|_, cx| assert!(view.read(cx).sidebar_width > px(0.0)));
}

#[test]
fn the_bottom_of_the_develop_panel_can_be_scrolled_into_a_short_window() {
    let mut app = TestAppContext::single();
    let (_, mut cx) = open(&mut app);
    cx.simulate_resize(gpui::size(px(1400.0), px(800.0)));
    cx.run_until_parked();
    let side = cx.debug_bounds("photolab-sidebar").unwrap();
    assert!(cx.debug_bounds("photolab-grade-balance").unwrap().top() > side.bottom(), "starts below the fold");
    for _ in 0..40 {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(side.left() + px(20.0), side.top() + px(300.0)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-200.0))),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    let balance = cx.debug_bounds("photolab-grade-balance").unwrap();
    assert!(balance.top() >= side.top() && balance.bottom() <= side.bottom(), "{balance:?} within {side:?}");
}

#[test]
fn the_original_toggle_needs_an_image() {
    let mut app = TestAppContext::single();
    let (view, mut cx) = open(&mut app);
    let button = cx.debug_bounds("photolab-original-button").unwrap().center();
    cx.simulate_click(button, Default::default());
    cx.dispatch_action(crate::ToggleOriginal);
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!view.read(cx).viewport.read(cx).showing_original()));
}
