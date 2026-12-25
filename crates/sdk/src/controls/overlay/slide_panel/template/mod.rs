use gpui::{
    AnyElement, App, Anchor, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, Size, Window, anchored, div, point,
    prelude::*, px, transparent_black,
};

use crate::style::PartRead;

mod handle;
mod resize;

pub use handle::{
    SlidePanelResizeHandlers, SlidePanelResizeHitHandlers, render_slide_panel_inner_resize_handle,
    render_slide_panel_resize_handle,
};
pub use resize::SlidePanelResizeDrag;

use super::model::{SUPPORTED_TOP_ANCHORS, SlidePanelEdge, SlidePanelState};

pub type SlidePanelKeyDownHandler = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App) + 'static>;
pub type SlidePanelMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

pub struct SlidePanelOverlayHandlers {
    pub key_down: SlidePanelKeyDownHandler,
    pub backdrop_mouse_down: SlidePanelMouseDownHandler,
}

/// Draw a window drawer, resolving its messages and logical edge for this render.
#[allow(clippy::too_many_arguments)]
pub fn render_slide_panel_overlay(
    panel_background: Hsla,
    panels_look: &crate::style::lss::Resolved,
    state: &SlidePanelState,
    viewport: Size<gpui::Pixels>,
    panel_content: AnyElement,
    handlers: SlidePanelOverlayHandlers,
    resize_handlers: SlidePanelResizeHandlers,
    cx: &App,
) -> AnyElement {
    if state.active_edge().is_none() {
        return div().into_any_element();
    }
    anchored()
        .snap_to_window_with_margin(px(0.0))
        .anchor(Anchor::TopLeft)
        .position(point(px(0.0), state.top_anchor().inset()))
        .child(render_slide_panel_surface(
            panel_background,
            panels_look,
            state,
            viewport,
            panel_content,
            handlers,
            resize_handlers,
            cx,
        ))
        .into_any_element()
}

/// Render the SDK overlay inside a bounded local viewport, without window anchoring.
/// Uses the same drawer/resize chrome as the window overlay; handlers remain owner-supplied.
#[allow(clippy::too_many_arguments)]
pub fn render_slide_panel_surface(
    panel_background: Hsla,
    panels_look: &crate::style::lss::Resolved,
    state: &SlidePanelState,
    viewport: Size<gpui::Pixels>,
    panel_content: AnyElement,
    handlers: SlidePanelOverlayHandlers,
    resize_handlers: SlidePanelResizeHandlers,
    cx: &App,
) -> AnyElement {
    debug_assert_eq!(SUPPORTED_TOP_ANCHORS.len(), 2);

    let Some(edge) = state.active_edge().map(|edge| edge.resolve(cx)) else {
        return div().into_any_element();
    };

    let overlay_top_inset = state.top_anchor().inset();
    let available_height = (viewport.height - overlay_top_inset).max(px(1.0));

    let range = state.dimensions(edge, viewport);
    let extent = px(range.size);
    let offset = -extent * (1. - state.open_progress());
    // Keep the splitter inside the drawer in both the layout and accessibility trees.
    // Its local position stays constant throughout the slide.
    let split_px = if edge.grows_with_pointer() { range.size } else { 0. };

    let panel_shell = panel_shell(state, gpui::Role::Dialog, cx)
        .absolute()
        .occlude()
        .when(matches!(edge, SlidePanelEdge::Left), |panel| panel.left(offset).top_0().bottom_0().w(extent))
        .when(matches!(edge, SlidePanelEdge::Right), |panel| panel.right(offset).top_0().bottom_0().w(extent))
        .when(matches!(edge, SlidePanelEdge::Top), |panel| panel.top(offset).left_0().right_0().h(extent))
        .when(matches!(edge, SlidePanelEdge::Bottom), |panel| panel.bottom(offset).left_0().right_0().h(extent))
        .bg(panel_background)
        .child(panel_content);

    let handle_metrics = state.resize_handle_metrics();
    let handle_active = state.handle_active();
    let SlidePanelResizeHandlers { mouse_down, drag_move, mouse_up, mouse_up_out, hover } = resize_handlers;
    let resize_handle = handle::resize_handle(
        edge,
        panels_look,
        &handle_metrics,
        split_px,
        handle_active,
        SlidePanelResizeHitHandlers { mouse_down, hover },
    );

    let resize_handle = handle::accessible_handle(resize_handle, state.resize.as_ref(), edge, range, cx);
    let mut overlay_root = div()
        .id("slide-panel-window-overlay")
        .on_key_down(handlers.key_down)
        .relative()
        .w(viewport.width)
        .h(available_height)
        .overflow_hidden()
        .on_drag_move(drag_move)
        .on_mouse_up(MouseButton::Left, mouse_up)
        .on_mouse_up_out(MouseButton::Left, mouse_up_out);

    if state.backdrop_click_closes() {
        overlay_root = overlay_root.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h_full()
                .occlude()
                .bg(transparent_black())
                .on_mouse_down(MouseButton::Left, handlers.backdrop_mouse_down),
        );
    }

    overlay_root.child(panel_shell.child(resize_handle)).into_any_element()
}

fn panel_shell(state: &SlidePanelState, role: gpui::Role, cx: &App) -> gpui::Stateful<gpui::Div> {
    div()
        .id("slide-panel-shell")
        .debug_selector(|| "slide-panel-shell".into())
        .role(role)
        .when(role == gpui::Role::Dialog && state.backdrop_click_closes(), |panel| {
            panel.a11y_synthetic_children(|tree| tree.parent_node().set_modal())
        })
        .when_some(state.aria_label.as_ref(), |el, name| el.aria_label(name.resolve(cx)))
        .when_some(state.aria_description.as_ref(), |el, text| el.aria_description(text.resolve(cx)))
}

/// Draw a side drawer inside a local viewport. Top and bottom use the surface renderer.
#[allow(clippy::too_many_arguments)]
pub fn render_slide_panel_inset(
    panels_look: &crate::style::lss::Resolved,
    state: &SlidePanelState,
    viewport: Size<gpui::Pixels>,
    panel_content: AnyElement,
    panel_background: Hsla,
    handlers: SlidePanelOverlayHandlers,
    resize_handlers: SlidePanelResizeHandlers,
    cx: &App,
) -> AnyElement {
    let Some(edge) = state.active_edge().filter(|edge| edge.is_horizontal_main_axis()).map(|edge| edge.resolve(cx))
    else {
        return div().into_any_element();
    };
    let range = state.dimensions(edge, viewport);
    let panel_width = px(range.size);
    let horizontal_offset = -panel_width * (1. - state.open_progress());

    let handle_metrics = state.resize_handle_metrics();
    let handle_active = state.handle_active();
    let SlidePanelResizeHandlers { mouse_down, drag_move, mouse_up, mouse_up_out, hover } = resize_handlers;
    let resize_handle = handle::inner_handle(
        edge,
        panels_look,
        &handle_metrics,
        handle_active,
        SlidePanelResizeHitHandlers { mouse_down, hover },
    );

    let resize_handle = handle::accessible_handle(resize_handle, state.resize.as_ref(), edge, range, cx);
    let divider = px(panels_look.root().number("divider_width"));
    let panel_shell = panel_shell(state, gpui::Role::Region, cx)
        .absolute()
        .occlude()
        .when(edge == SlidePanelEdge::Right, |panel| panel.right(horizontal_offset).border_l(divider))
        .when(edge == SlidePanelEdge::Left, |panel| panel.left(horizontal_offset).border_r(divider))
        .top_0()
        .bottom_0()
        .w(panel_width)
        .border_color(panels_look.root().color("divider"))
        .bg(panel_background)
        .on_key_down(handlers.key_down)
        .child(panel_content)
        .child(resize_handle);

    let mut overlay_root = div()
        .id("slide-panel-inset-overlay")
        .absolute()
        .inset_0()
        .overflow_hidden()
        .on_drag_move(drag_move)
        .on_mouse_up(MouseButton::Left, mouse_up)
        .on_mouse_up_out(MouseButton::Left, mouse_up_out);

    if state.backdrop_click_closes() {
        overlay_root = overlay_root.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h_full()
                .occlude()
                .bg(transparent_black())
                .on_mouse_down(MouseButton::Left, handlers.backdrop_mouse_down),
        );
    }

    overlay_root.child(panel_shell).into_any_element()
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use super::super::{SlidePanelSizeConfig, SlidePanelTopAnchor};
    use crate::infra::label::{ReadingDirection, UiText};
    use crate::infra::popup_placement::{set_layout_direction, LayoutDirection::*};
    use gpui::{
        TestAppContext,
        accesskit::{Node, Orientation},
        size,
    };

    #[test]
    fn inset_follows_reading_start_with_its_divider_on_the_inside() {
        struct Inset(SlidePanelState);
        impl gpui::Render for Inset {
            fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let look = crate::style::StyleBinding::sdk("resizable_panels").resolve(&[], 1.);
                let viewport = size(px(520.), px(260.));
                let inset = render_slide_panel_inset(
                    &look,
                    &self.0,
                    viewport,
                    div().into_any_element(),
                    transparent_black(),
                    SlidePanelOverlayHandlers {
                        key_down: Box::new(|_, _, _| {}),
                        backdrop_mouse_down: Box::new(|_, _, _| {}),
                    },
                    SlidePanelResizeHandlers {
                        mouse_down: Box::new(|_, _, _| {}),
                        drag_move: Box::new(|_, _, _| {}),
                        mouse_up: Box::new(|_, _, _| {}),
                        mouse_up_out: Box::new(|_, _, _| {}),
                        hover: Box::new(|_, _, _| {}),
                    },
                    cx,
                );
                div().relative().w(viewport.width).h(viewport.height).child(inset)
            }
        }
        let mut app = TestAppContext::single();
        let (view, cx) = app.add_window_view(|_, cx| {
            let mut state =
                SlidePanelState::new(SlidePanelTopAnchor::WindowEdge, SlidePanelSizeConfig::new(200., 80., 400.))
                    .motion_enabled(false);
            state.open(SlidePanelEdge::Start, cx.focus_handle());
            Inset(state)
        });
        for (dir, left, split) in [(LeftToRight, 0., 200.), (RightToLeft, 320., 320.)] {
            view.update(cx, |_, cx| {
                set_layout_direction(dir, cx);
                cx.notify();
            });
            cx.run_until_parked();
            let panel = cx.debug_bounds("slide-panel-shell").unwrap();
            let divider = cx.debug_bounds("slide-panel-splitter").unwrap();
            assert_eq!(panel.left(), px(left));
            assert!((divider.center().x - px(split)).abs() <= px(1.), "{divider:?}");
        }
    }

    #[test]
    fn accessible_drawer_and_splitter_resolve_live_text_and_bounds() {
        struct Owner(SlidePanelState);
        let app = TestAppContext::single();
        app.update(|cx| {
            let text = |en: &'static str, ar: &'static str| {
                UiText::localized(move |cx| match ReadingDirection::of(cx) {
                    LeftToRight => en.into(),
                    RightToLeft => ar.into(),
                })
            };
            let owner = cx.new(|cx| {
                Owner(
                    SlidePanelState::new(SlidePanelTopAnchor::WindowEdge, SlidePanelSizeConfig::new(320., 120., 800.))
                        .aria_label(text("Filters", "التصفية"))
                        .aria_description(text("Display options", "خيارات العرض"))
                        .resize_handle(text("Resize", "تغيير الحجم"), cx, |owner: &mut Owner| &mut owner.0),
                )
            });
            for (dir, name, description, resize) in [
                (LeftToRight, "Filters", "Display options", "Resize"),
                (RightToLeft, "التصفية", "خيارات العرض", "تغيير الحجم"),
            ] {
                set_layout_direction(dir, cx);
                let state = &owner.read(cx).0;
                for role in [gpui::Role::Dialog, gpui::Role::Region] {
                    let panel = panel_shell(state, role, cx);
                    let mut node = Node::new(panel.a11y_role().unwrap());
                    panel.write_a11y_info(&mut node);
                    assert_eq!(node.role(), role);
                    assert_eq!(node.label(), Some(name));
                    assert_eq!(node.description(), Some(description));
                }
                for (edge, orientation, max) in [
                    (SlidePanelEdge::End, Orientation::Vertical, 500.),
                    (SlidePanelEdge::Bottom, Orientation::Horizontal, 400.),
                ] {
                    let range = state.dimensions(edge, size(px(500.), px(400.)));
                    let handle = handle::accessible_handle(
                        div().id("handle"),
                        state.resize.as_ref(),
                        edge.resolve(cx),
                        range,
                        cx,
                    );
                    let mut node = Node::new(handle.a11y_role().unwrap());
                    handle.write_a11y_info(&mut node);
                    assert_eq!(node.role(), gpui::Role::Splitter);
                    assert_eq!(node.label(), Some(resize));
                    assert_eq!(node.orientation(), Some(orientation));
                    assert_eq!(node.numeric_value(), Some(320.));
                    assert_eq!(node.min_numeric_value(), Some(120.));
                    assert_eq!(node.max_numeric_value(), Some(max));
                }
            }
        });
    }
}
