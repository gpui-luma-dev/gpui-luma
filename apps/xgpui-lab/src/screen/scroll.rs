use gpui::{
    Along, App, Axis, Context, Div, Entity, IntoElement, Pixels, RenderOnce, ScrollHandle, SharedString, UniformList,
    UniformListScrollHandle, Window, div, prelude::*, px,
};
use xgpui_luma::controls::{
    scroll_container::{ScrollContainer, ScrollbarVisibility},
    scrollbar::{Scrollbar, ScrollbarEventExt, ScrollbarOrientation},
};

use crate::theme::{ColorVizLookExt, Look};

/// Keep the viewport and its scrollbar together across renders of the same page.
pub(crate) fn scroll_container(id: &'static str, look: &Look, window: &mut Window, cx: &mut App) -> ScrollContainer {
    let state = window.use_keyed_state(id, cx, |_, cx: &mut Context<ScrollContainer>| {
        let scroll =
            ScrollContainer::new(id, look.scrollbar_template(), cx).visibility(ScrollbarVisibility::AlwaysVisible);
        scroll.scrollbar().on_value_changed(cx, |scroll, value, cx| scroll.set_vertical_offset(value, cx));
        scroll
    });
    let scroll = state.update(cx, |scroll, cx| {
        scroll.sync_scrollbar(cx);
        scroll.clone()
    });
    // Layout discovers changes to overflow after the scrollbar has been rendered.
    // Invalidate after drawing so the gutter updates even without another input.
    let previous = scroll.max_vertical_offset();
    let owner = window.current_view();
    cx.defer(move |cx| {
        if state.read(cx).max_vertical_offset() != previous {
            cx.notify(owner);
        }
    });
    scroll
}

/// Anchored editors shrink to their contents up to the available window height.
pub(crate) fn popup_scroll(id: &'static str, look: &Look, limit: Pixels, content: Div) -> impl IntoElement + use<> {
    PopupScroll { id, look: look.clone(), limit, content }
}

#[derive(IntoElement)]
struct PopupScroll {
    id: &'static str,
    look: Look,
    limit: Pixels,
    content: Div,
}

impl RenderOnce for PopupScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = scroll_container(self.id, &self.look, window, cx);
        // The SDK viewport is absolutely positioned, so its host needs an explicit height.
        let measured = window.use_keyed_state((self.id, 0usize), cx, |_, _| self.limit);
        let height = self.limit.min(*measured.read(cx));
        let content = div().w_full().child(self.content).on_children_prepainted(move |bounds, _, cx| {
            if let Some(child) = bounds.first()
                && *measured.read(cx) != child.size.height
            {
                let next = child.size.height;
                let measured = measured.clone();
                cx.defer(move |cx| {
                    measured.update(cx, |height, cx| {
                        *height = next;
                        cx.notify();
                    })
                });
            }
        });
        scroll.render(content.into_any_element()).h(height)
    }
}

/// The SDK container scrolls vertically. Horizontal previews and virtualized
/// lists keep their GPUI handle and use the same SDK scrollbar directly.
pub(crate) fn horizontal_scroll(id: SharedString, look: &Look, content: Div) -> impl IntoElement + use<> {
    NativeScroll { id, look: look.clone(), viewport: Viewport::Horizontal(content) }
}

pub(crate) fn scrolling_list(
    id: &'static str,
    look: &Look,
    list: UniformList,
    handle: &UniformListScrollHandle,
) -> impl IntoElement + use<> {
    NativeScroll {
        id: id.into(),
        look: look.clone(),
        viewport: Viewport::List(list.track_scroll(handle).into_any_element(), handle.0.borrow().base_handle.clone()),
    }
}

enum Viewport {
    Horizontal(Div),
    List(gpui::AnyElement, ScrollHandle),
}

#[derive(IntoElement)]
struct NativeScroll {
    id: SharedString,
    look: Look,
    viewport: Viewport,
}

struct NativeState {
    handle: ScrollHandle,
    bar: Entity<Scrollbar>,
}

impl RenderOnce for NativeScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (axis, orientation) = match self.viewport {
            Viewport::Horizontal(_) => (Axis::Horizontal, ScrollbarOrientation::Horizontal),
            Viewport::List(..) => (Axis::Vertical, ScrollbarOrientation::Vertical),
        };
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx: &mut Context<NativeState>| {
            let handle = match &self.viewport {
                Viewport::Horizontal(_) => ScrollHandle::new(),
                Viewport::List(_, handle) => handle.clone(),
            };
            let bar = Scrollbar::new(format!("{}-scrollbar", self.id))
                .orientation(orientation)
                .template(self.look.scrollbar_template())
                .step(24.)
                .on_value_changed(cx, move |state, value, cx| {
                    state.handle.set_offset(state.handle.offset().apply_along(axis, |_| px(-value)));
                    cx.notify();
                })
                .spawn(cx);
            NativeState { handle, bar }
        });
        let NativeState { handle, bar } = state.read(cx);
        let bar = bar.clone();
        let handle = handle.clone();
        let geometry = move |handle: &ScrollHandle| (handle.bounds().size.along(axis), handle.max_offset().along(axis));
        let (length, max) = geometry(&handle);
        let owner = window.current_view();
        cx.defer(move |cx| {
            if geometry(&state.read(cx).handle) != (length, max) {
                cx.notify(owner);
            }
        });
        let value = -handle.offset().along(axis);
        let visible = max > px(0.5);
        if visible {
            bar.update(cx, |bar, cx| {
                bar.set_length(length.as_f32(), cx);
                bar.set_page_step(length.as_f32() * 0.85, cx);
                bar.set_viewport(0., (length + max).as_f32(), value.as_f32(), (value + length).as_f32(), cx);
            });
        }
        // GPUI applies the native wheel delta before bubbling to the page.
        let wheel = handle.clone();
        let consume_movement = move |_: &gpui::ScrollEvent, _: &mut Window, cx: &mut App| {
            if (-wheel.offset().along(axis)).clamp(px(0.), max) != value {
                cx.stop_propagation();
            }
        };
        let root = match self.viewport {
            Viewport::Horizontal(content) => div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .child(content.id(self.id).overflow_x_scroll().track_scroll(&handle).on_scroll(consume_movement)),
            Viewport::List(list, _) => div().size_full().flex().on_scroll(consume_movement).child(list),
        };
        root.children(visible.then_some(bar))
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{Render, TestAppContext, point, uniform_list};

    #[derive(Default)]
    struct Probe {
        rows: UniformListScrollHandle,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let look = crate::theme::default_look();
            let list = uniform_list("rows", 100, |range, _, _| range.map(|_| div().h(px(20.))).collect::<Vec<_>>())
                .flex_1()
                .min_w_0();
            let wide = div().w_full().child(div().w(px(800.)).h(px(50.)).debug_selector(|| "wide".into()));
            div()
                .w(px(300.))
                .flex()
                .flex_col()
                .child(horizontal_scroll("preview".into(), &look, wide))
                .child(div().h(px(180.)).debug_selector(|| "list".into()).child(scrolling_list(
                    "probe-list",
                    &look,
                    list,
                    &self.rows,
                )))
                .child(div().debug_selector(|| "short-editor".into()).child(popup_scroll(
                    "short",
                    &look,
                    px(220.),
                    div().h(px(80.)),
                )))
                .child(div().debug_selector(|| "tall-editor".into()).child(popup_scroll(
                    "tall",
                    &look,
                    px(220.),
                    div().h(px(800.)).debug_selector(|| "editor-body".into()),
                )))
        }
    }

    #[test]
    fn scrollbars_reach_wide_previews_virtual_rows_and_height_limited_editors() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (probe, cx) = app.add_window_view(|_, _| Probe::default());
        let wide = cx.debug_bounds("wide").unwrap();
        let list = cx.debug_bounds("list").unwrap();
        assert_eq!(cx.debug_bounds("short-editor").unwrap().size.height, px(80.));
        let editor = cx.debug_bounds("tall-editor").unwrap();
        assert_eq!(editor.size.height, px(220.));
        cx.simulate_click(point(px(280.), wide.bottom() + px(5.)), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("wide").unwrap().left() < wide.left());
        cx.simulate_click(point(list.right() - px(6.), list.bottom() - px(10.)), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert!(probe.read(cx).rows.0.borrow().base_handle.offset().y < px(0.)));
        cx.simulate_click(point(editor.right() - px(6.), editor.bottom() - px(10.)), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("editor-body").unwrap().top() < editor.top());
    }
}
