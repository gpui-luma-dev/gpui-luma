use gpui::{AnyElement, App, Div, IntoElement, RenderOnce, Window, div, px, prelude::*};
use crate::infra::{label::ReadingDirection, popup_placement::LayoutDirection};

/// A logical or physical docking edge.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DockSide {
    /// Left in LTR, right in RTL.
    Start,
    /// Right in LTR, left in RTL.
    End,
    Top,
    Bottom,
    Left,
    Right,
}

impl DockSide {
    /// Resolve the physical edge for the current language.
    pub fn resolve(self, cx: &App) -> Self {
        match (self, ReadingDirection::of(cx)) {
            (Self::Start, LayoutDirection::LeftToRight) | (Self::End, LayoutDirection::RightToLeft) => Self::Left,
            (Self::Start, LayoutDirection::RightToLeft) | (Self::End, LayoutDirection::LeftToRight) => Self::Right,
            _ => self,
        }
    }

    /// Convert a physical splitter displacement to a change in this pane's width or height.
    pub fn resize_delta(self, total_delta: f32, cx: &App) -> f32 {
        if matches!(self.resolve(cx), Self::Right | Self::Bottom) {
            -total_delta
        } else {
            total_delta
        }
    }
}

/// A lightweight edge-docked layout primitive inspired by WPF's `DockPanel`.
///
/// `DockPanel` keeps children in declaration order. By default, the last child
/// stretches to fill the remaining space (`last_child_fill = true`), while all
/// earlier children dock to their requested side. Undocked children use WPF's
/// default dock behavior (`Left`) when they are not the filling last child.
///
/// The resulting layout fills its parent (`size_full`) and applies the
/// `min_w(0)` / `min_h(0)` constraints needed for scrollable or clipped
/// remainder content inside flex containers.
pub struct DockPanel {
    children: Vec<(Option<DockSide>, AnyElement)>,
    last_child_fill: bool,
}

impl DockPanel {
    pub fn new() -> Self {
        Self { children: Vec::new(), last_child_fill: true }
    }

    pub fn last_child_fill(mut self, last_child_fill: bool) -> Self {
        self.last_child_fill = last_child_fill;
        self
    }

    pub fn top(mut self, element: impl IntoElement) -> Self {
        self.children.push((Some(DockSide::Top), element.into_any_element()));
        self
    }

    pub fn bottom(mut self, element: impl IntoElement) -> Self {
        self.children.push((Some(DockSide::Bottom), element.into_any_element()));
        self
    }

    /// Dock at reading start, following live language changes.
    pub fn start(mut self, element: impl IntoElement) -> Self {
        self.children.push((Some(DockSide::Start), element.into_any_element()));
        self
    }

    /// Dock at reading end, following live language changes.
    pub fn end(mut self, element: impl IntoElement) -> Self {
        self.children.push((Some(DockSide::End), element.into_any_element()));
        self
    }

    pub fn left(mut self, element: impl IntoElement) -> Self {
        self.children.push((Some(DockSide::Left), element.into_any_element()));
        self
    }

    pub fn right(mut self, element: impl IntoElement) -> Self {
        self.children.push((Some(DockSide::Right), element.into_any_element()));
        self
    }

    pub fn child(mut self, element: impl IntoElement) -> Self {
        self.children.push((None, element.into_any_element()));
        self
    }

    pub fn fill(self, element: impl IntoElement) -> Self {
        self.child(element)
    }

    pub fn build(self) -> Div {
        let DockPanel { mut children, last_child_fill } = self;

        if children.is_empty() {
            return stretch(div().into_any_element());
        }

        let mut root = if last_child_fill {
            let (_, element) = children.pop().expect("checked non-empty dock panel children");
            stretch(element)
        } else {
            stretch(div().into_any_element())
        };

        for (side, element) in children.into_iter().rev() {
            root = dock_child(side.unwrap_or(DockSide::Left), element, root.into_any_element());
        }

        root
    }

    pub fn into_any_element(self) -> AnyElement {
        self.build().into_any_element()
    }
}

impl Default for DockPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl IntoElement for DockPanel {
    type Element = Div;

    fn into_element(self) -> Self::Element {
        self.build()
    }
}

// DockPanel::build and IntoElement have no App. Defer logical rows until GPUI
// supplies it, keeping the same child order and identities on either side.
#[derive(IntoElement)]
struct LogicalRow {
    side: DockSide,
    pane: AnyElement,
    rest: AnyElement,
}

impl RenderOnce for LogicalRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(self.side.resolve(cx) == DockSide::Right, |row| row.flex_row_reverse())
            .child(self.pane)
            .child(remainder(self.rest))
    }
}

fn dock_child(side: DockSide, element: AnyElement, remainder_content: AnyElement) -> Div {
    match side {
        DockSide::Start | DockSide::End => {
            stretch(LogicalRow { side, pane: element, rest: remainder_content }.into_any_element())
        }
        DockSide::Top => div()
            .size_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(element)
            .child(remainder(remainder_content)),
        DockSide::Bottom => div()
            .size_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(remainder(remainder_content))
            .child(element),
        DockSide::Left => div()
            .size_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .child(element)
            .child(remainder(remainder_content)),
        DockSide::Right => div()
            .size_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .child(remainder(remainder_content))
            .child(element),
    }
}

fn stretch(content: AnyElement) -> Div {
    div().size_full().min_w(px(0.0)).min_h(px(0.0)).child(content)
}

// `content` is already a full-size root:
// - the initial fill host is wrapped with `stretch(...)`
// - each dock wrapper returns `size_full()`
// so the remainder host only needs to provide flex growth and shrink constraints.
fn remainder(content: AnyElement) -> Div {
    div().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(content)
}

#[cfg(test)]
mod tests {
    use super::{DockPanel, DockSide};
    use gpui::{IntoElement, div};

    fn assert_into_element<E: IntoElement>(_element: E) {}

    #[test]
    fn empty_dock_panel_is_into_element() {
        assert_into_element(DockPanel::new());
    }

    #[test]
    fn dock_panel_with_only_docked_children_is_into_element() {
        assert_into_element(DockPanel::new().top(div()).left(div()).right(div()).bottom(div()));
    }

    #[test]
    fn dock_panel_supports_plain_children() {
        assert_into_element(DockPanel::new().left(div()).child(div()).right(div()));
    }

    #[test]
    fn dock_panel_preserves_child_order_and_dock_metadata() {
        let panel = DockPanel::new().left(div()).child(div()).top(div()).fill(div()).right(div());
        let sides: Vec<_> = panel.children.iter().map(|(side, _)| *side).collect();

        assert_eq!(sides, vec![Some(DockSide::Left), None, Some(DockSide::Top), None, Some(DockSide::Right)]);
    }

    #[test]
    fn dock_panel_defaults_last_child_fill_to_true() {
        assert!(DockPanel::new().last_child_fill);
    }

    #[test]
    fn dock_panel_can_disable_last_child_fill() {
        assert!(!DockPanel::new().last_child_fill(false).last_child_fill);
    }
    #[cfg(feature = "test-support")]
    #[test]
    fn logical_docks_swap_in_place_and_physical_docks_and_fill_stay_put() {
        use crate::infra::popup_placement::{set_layout_direction, LayoutDirection::*};
        use gpui::{Context, Render, TestAppContext, Window, prelude::*, px};
        struct Host;
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let pane =
                    |id: &'static str, width| div().debug_selector(move || id.into()).w(px(width)).h_full().flex_none();
                div().w(px(500.)).h(px(120.)).child(crate::dock_panel! {
                    left:pane("left",20.),
                    right:pane("right",30.),
                    start:pane("start",80.),
                    end:pane("end",80.),
                    fill:div().debug_selector(||"fill".into()).size_full(),
                })
            }
        }
        let mut app = TestAppContext::single();
        let (host, cx) = app.add_window_view(|_, _| Host);
        for (dir, start, end) in [(LeftToRight, 20., 390.), (RightToLeft, 390., 20.)] {
            host.update(cx, |_, cx| {
                set_layout_direction(dir, cx);
                cx.notify();
            });
            cx.run_until_parked();
            for (id, left, width) in [
                ("left", 0., 20.),
                ("right", 470., 30.),
                ("start", start, 80.),
                ("end", end, 80.),
                ("fill", 100., 290.),
            ] {
                let bounds = cx.debug_bounds(id).unwrap();
                assert_eq!((bounds.left(), bounds.size.width), (px(left), px(width)), "{id} {dir:?}");
            }
        }
    }
}
