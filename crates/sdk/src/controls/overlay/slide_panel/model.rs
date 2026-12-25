use crate::infra::label::{ReadingDirection, UiText};
use crate::infra::popup_placement::LayoutDirection;
use std::rc::Rc;
use gpui::{App, Context, Size, FocusHandle, KeyDownEvent, Point, Pixels, Window, px};

crate::motion_profile!(SlidePanelMotion => slide_panel {
    presence: crate::motion::PresenceMotion,
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlidePanelEdge {
    /// Left in LTR, right in RTL.
    Start,
    /// Right in LTR, left in RTL.
    End,
    Left,
    Right,
    Top,
    Bottom,
}

impl SlidePanelEdge {
    /// Resolve a logical edge for the active language. Physical edges stay fixed.
    pub fn resolve(self, cx: &App) -> Self {
        match (self, ReadingDirection::of(cx)) {
            (Self::Start, LayoutDirection::LeftToRight) | (Self::End, LayoutDirection::RightToLeft) => Self::Left,
            (Self::Start, LayoutDirection::RightToLeft) | (Self::End, LayoutDirection::LeftToRight) => Self::Right,
            _ => self,
        }
    }

    pub(super) fn grows_with_pointer(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }

    pub fn is_horizontal_main_axis(self) -> bool {
        matches!(self, Self::Start | Self::End | Self::Left | Self::Right)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlidePanelTopAnchor {
    WindowEdge,
    BelowTopBar,
}

pub(super) const SUPPORTED_TOP_ANCHORS: [SlidePanelTopAnchor; 2] =
    [SlidePanelTopAnchor::WindowEdge, SlidePanelTopAnchor::BelowTopBar];

impl SlidePanelTopAnchor {
    pub fn inset(self) -> gpui::Pixels {
        match self {
            Self::WindowEdge => px(0.0),
            Self::BelowTopBar => crate::shell::TITLE_BAR_HEIGHT,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SlidePanelResizeSession {
    edge: SlidePanelEdge,
    start_pointer: f32,
    start_size: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SlidePanelSizeConfig {
    pub(super) size: f32,
    pub(super) min: f32,
    pub(super) max: f32,
}

impl SlidePanelSizeConfig {
    pub fn new(size: f32, min: f32, max: f32) -> Self {
        Self { size, min, max }
    }
}

type ResizeCallback = Rc<dyn Fn(f32, &mut App)>;

pub(super) struct ResizeHandle {
    pub name: UiText,
    pub focus: FocusHandle,
    focused: bool,
    pub set_size: ResizeCallback,
}

pub struct SlidePanelState {
    pub(super) aria_label: Option<UiText>,
    pub(super) aria_description: Option<UiText>,
    pub(super) resize: Option<ResizeHandle>,
    active_edge: Option<SlidePanelEdge>,
    open_progress: f32,
    transition: crate::motion::VisualTransition,
    motion: crate::motion::MotionConfig<SlidePanelMotion>,
    closing: bool,
    restore_focus: Option<FocusHandle>,
    pending_panel_focus: bool,
    pending_focus_restore: bool,
    backdrop_click_closes: bool,
    top_anchor: SlidePanelTopAnchor,
    size_config: SlidePanelSizeConfig,
    resize_drag: Option<SlidePanelResizeSession>,
    resize_handle_hovered: bool,
    geometry: super::SlidePanelGeometry,
    handle_metrics: crate::controls::resizable_panels::ResizeHandleMetrics,
}

impl SlidePanelState {
    crate::motion_methods!(SlidePanelMotion, motion);
    pub fn motion_enabled(mut self, enabled: bool) -> Self {
        self.set_motion_enabled(enabled);
        self
    }
    /// Control-wide policy. `false` settles motion immediately and keeps [`Self::motion_profile`].
    pub fn is_motion_enabled(&self) -> bool {
        self.motion.enabled()
    }

    pub fn set_motion_enabled(&mut self, enabled: bool) {
        self.motion.set_enabled(enabled);
        let profile = self.motion.resolve();
        self.transition.set_transition(
            if self.closing {
                profile.presence.exit
            } else {
                profile.presence.enter
            }
            .enabled(enabled),
        );
        self.sync_animation();
    }

    pub fn new(top_anchor: SlidePanelTopAnchor, size_config: SlidePanelSizeConfig) -> Self {
        Self {
            aria_label: None,
            aria_description: None,
            resize: None,
            active_edge: None,
            open_progress: 0.0,
            transition: crate::motion::VisualTransition::with_transition(0.0, crate::motion::Transition::instant()),
            motion: Default::default(),
            closing: false,
            restore_focus: None,
            pending_panel_focus: false,
            pending_focus_restore: false,
            backdrop_click_closes: true,
            top_anchor,
            size_config,
            resize_drag: None,
            resize_handle_hovered: false,
            geometry: super::SlidePanelGeometry::sdk(),
            handle_metrics: crate::controls::resizable_panels::ResizeHandleMetrics::default(),
        }
    }

    /// Name the panel for assistive technology in the current language.
    pub fn aria_label(mut self, name: impl Into<UiText>) -> Self {
        self.aria_label = Some(name.into());
        self
    }

    /// Optional localized panel description.
    pub fn aria_description(mut self, description: impl Into<UiText>) -> Self {
        self.aria_description = Some(description.into());
        self
    }

    /// Make the splitter focusable and resizable with arrows, Home, End and assistive technology.
    /// The accessor returns the state owned by the view, without keeping that view alive.
    pub fn resize_handle<T: 'static>(
        mut self,
        name: impl Into<UiText>,
        cx: &mut Context<T>,
        state: fn(&mut T) -> &mut Self,
    ) -> Self {
        let owner = cx.weak_entity();
        self.resize = Some(ResizeHandle {
            name: name.into(),
            focus: cx.focus_handle().tab_stop(true),
            focused: false,
            set_size: Rc::new(move |size, cx| {
                let _ = owner.update(cx, |this, cx| {
                    let panel = state(this);
                    if panel.active_edge.is_some() && !panel.closing && panel.set_size(size) {
                        cx.notify();
                    }
                });
            }),
        });
        self
    }

    /// Include the splitter in the owner's focus cycle.
    pub fn resize_focus_handle(&self) -> Option<&FocusHandle> {
        self.resize.as_ref().map(|resize| &resize.focus)
    }

    /// Rebind geometry without resetting the open state or an explicit size.
    pub fn set_geometry(&mut self, geometry: super::SlidePanelGeometry) {
        self.geometry = geometry;
    }

    /// The drawer's size (a look's `slide_panel.lss`); the SDK's by default. Explicit size config still wins.
    pub fn with_geometry(mut self, geometry: super::SlidePanelGeometry) -> Self {
        self.geometry = geometry;
        self
    }

    /// The resize edge's handle size (a look's resizable panels handle); the SDK's by default.
    pub fn handle_metrics(mut self, metrics: crate::controls::resizable_panels::ResizeHandleMetrics) -> Self {
        self.handle_metrics = metrics;
        self
    }

    /// The drawer's size.
    pub fn geometry(&self) -> super::SlidePanelGeometry {
        self.geometry
    }

    pub fn resize_handle_metrics(&self) -> crate::controls::resizable_panels::ResizeHandleMetrics {
        self.handle_metrics
    }

    pub fn set_size_config(&mut self, config: SlidePanelSizeConfig) {
        self.size_config = config;
    }

    pub fn main_axis_size(&self, fallback: f32) -> f32 {
        if self.size_config.size > 0.0 {
            self.size_config.size
        } else {
            fallback
        }
    }

    pub fn resize_handle_hovered(&self) -> bool {
        self.resize_handle_hovered
    }

    pub fn set_resize_handle_hovered(&mut self, hovered: bool) -> bool {
        if self.resize_handle_hovered == hovered {
            return false;
        }
        self.resize_handle_hovered = hovered;
        true
    }

    pub(super) fn handle_active(&self) -> bool {
        self.resize_handle_hovered || self.is_resizing() || self.resize.as_ref().is_some_and(|r| r.focused)
    }

    pub fn is_resizing(&self) -> bool {
        self.resize_drag.is_some()
    }

    /// Use the rendered extent, including stylesheet defaults and the available viewport.
    pub(super) fn dimensions(&self, edge: SlidePanelEdge, viewport: Size<Pixels>) -> SlidePanelSizeConfig {
        let (available, default) = if edge.is_horizontal_main_axis() {
            (viewport.width.as_f32(), self.geometry.side_width)
        } else {
            let available = (viewport.height - self.top_anchor.inset()).as_f32().max(1.);
            (available, self.geometry.edge_height.min(available * self.geometry.edge_max_viewport_ratio))
        };
        let max = self.size_config.max.min(available).max(0.);
        // Zero requests the default extent, so keep an interactive splitter above zero.
        let min = self.size_config.min.max(1.).min(max);
        SlidePanelSizeConfig::new(self.main_axis_size(default).clamp(min, max), min, max)
    }

    /// Start a drag at the same physical edge and size used for layout.
    pub fn begin_resize(&mut self, pointer: Point<Pixels>, viewport: Size<Pixels>, cx: &App) -> bool {
        let Some(edge) = self.active_edge.filter(|_| !self.closing).map(|edge| edge.resolve(cx)) else {
            return false;
        };
        self.resize_drag = Some(SlidePanelResizeSession {
            edge,
            start_pointer: main_axis_pointer(pointer, edge),
            start_size: self.dimensions(edge, viewport).size,
        });
        true
    }

    /// Move the divider with the pointer. A language change that swaps sides ends this drag.
    pub fn update_resize(&mut self, pointer: Point<Pixels>, viewport: Size<Pixels>, cx: &App) -> bool {
        let Some(drag) = self.resize_drag else { return false };
        if self.active_edge.map(|edge| edge.resolve(cx)) != Some(drag.edge) {
            return self.finish_resize();
        }
        let delta = main_axis_pointer(pointer, drag.edge) - drag.start_pointer;
        let size = if drag.edge.grows_with_pointer() {
            drag.start_size + delta
        } else {
            drag.start_size - delta
        };
        let range = self.dimensions(drag.edge, viewport);
        self.set_size(size.clamp(range.min, range.max))
    }

    fn set_size(&mut self, size: f32) -> bool {
        if (size - self.size_config.size).abs() <= f32::EPSILON {
            return false;
        }
        self.size_config.size = size;
        true
    }

    pub fn finish_resize(&mut self) -> bool {
        self.resize_drag.take().is_some()
    }

    pub fn active_edge(&self) -> Option<SlidePanelEdge> {
        self.active_edge
    }

    pub fn open_progress(&self) -> f32 {
        self.open_progress
    }

    pub fn backdrop_click_closes(&self) -> bool {
        self.backdrop_click_closes
    }

    pub fn top_anchor(&self) -> SlidePanelTopAnchor {
        self.top_anchor
    }

    pub fn set_backdrop_click_closes(&mut self, backdrop_click_closes: bool) {
        self.backdrop_click_closes = backdrop_click_closes;
    }

    pub fn open(&mut self, edge: SlidePanelEdge, opener: FocusHandle) {
        self.finish_resize();
        self.resize_handle_hovered = false;
        self.restore_focus = Some(opener);
        self.active_edge = Some(edge);
        self.pending_panel_focus = true;
        self.pending_focus_restore = false;
        self.start_animation(1.0);
    }

    pub fn request_close(&mut self) -> bool {
        if self.active_edge.is_none() && self.open_progress <= 0.0 {
            return false;
        }

        self.finish_resize();
        self.resize_handle_hovered = false;
        self.pending_panel_focus = false;
        self.pending_focus_restore = self.restore_focus.is_some();
        self.start_animation(0.0);
        true
    }

    pub fn handle_escape<T>(&mut self, window: &mut Window, cx: &mut Context<T>) -> bool
    where
        T: 'static,
    {
        if self.active_edge.is_none() {
            return false;
        }

        if !self.request_close() {
            return false;
        }

        window.prevent_default();
        cx.stop_propagation();
        true
    }

    pub fn handle_tab_navigation<T>(
        &self,
        primary_focus: FocusHandle,
        extra_focuses: &[FocusHandle],
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> bool
    where
        T: 'static,
    {
        if self.active_edge.is_none() {
            return false;
        }

        let mut focus_handles = Vec::with_capacity(extra_focuses.len() + 1);
        focus_handles.push(primary_focus);
        focus_handles.extend(extra_focuses.iter().cloned());

        if let Some(handle) = self.resize_focus_handle() {
            focus_handles.push(handle.clone());
        }
        let backwards = event.keystroke.modifiers.shift;
        let focused_index = focus_handles.iter().position(|handle| handle.is_focused(window));
        let next_index = match (focused_index, backwards) {
            (Some(0), true) => focus_handles.len() - 1,
            (Some(index), true) => index.saturating_sub(1),
            (Some(index), false) => (index + 1) % focus_handles.len(),
            (None, true) => focus_handles.len() - 1,
            (None, false) => 0,
        };

        focus_handles[next_index].focus(window, cx);
        cx.notify();
        window.prevent_default();
        cx.stop_propagation();
        true
    }

    pub fn sync_animation(&mut self) -> bool {
        let was_animating = self.transition.is_animating();
        self.transition.sync();
        self.open_progress = self.transition.progress();
        if !self.transition.is_animating() && self.closing {
            self.active_edge = None;
        }
        was_animating
    }

    pub fn schedule_animation_frame<T: 'static>(&self, window: &mut Window, cx: &mut Context<T>) {
        self.transition.schedule_frame(window, cx);
    }

    pub fn schedule_pending_focus<T>(&mut self, window: &mut Window, cx: &mut Context<T>, primary_focus: FocusHandle)
    where
        T: 'static,
    {
        if let Some(resize) = &mut self.resize {
            resize.focused = resize.focus.is_focused(window);
        }
        if self.pending_panel_focus && !self.closing {
            self.pending_panel_focus = false;
            primary_focus.focus(window, cx);
        }

        if self.pending_focus_restore && self.active_edge.is_none() && self.open_progress <= 0.001 {
            self.pending_focus_restore = false;
            if let Some(focus) = self.restore_focus.take() {
                focus.focus(window, cx);
            }
        }
    }

    fn start_animation(&mut self, target: f32) {
        self.motion.freeze();
        self.closing = target == 0.0;
        let profile = self.motion.profile();
        let definition = if self.closing {
            &profile.presence.exit
        } else {
            &profile.presence.enter
        };
        self.transition.set_transition(definition.enabled(self.motion.enabled()));
        self.transition.set_target(target);
        self.open_progress = self.transition.progress();
        if self.closing && !self.transition.is_animating() {
            self.active_edge = None;
        }
    }
}

fn main_axis_pointer(pointer: Point<Pixels>, edge: SlidePanelEdge) -> f32 {
    match edge {
        SlidePanelEdge::Start | SlidePanelEdge::End | SlidePanelEdge::Left | SlidePanelEdge::Right => {
            pointer.x.as_f32()
        }
        SlidePanelEdge::Top | SlidePanelEdge::Bottom => pointer.y.as_f32(),
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn drag_starts_at_rendered_size_and_ends_if_the_edge_moves() {
        use crate::infra::popup_placement::set_layout_direction;
        use gpui::{TestAppContext, point, size};
        use SlidePanelEdge::*;
        use LayoutDirection::*;
        let app = TestAppContext::single();
        app.update(|cx| {
            let viewport = size(px(480.), px(300.));
            let pointer = |p| point(px(p), px(p));
            for (edge, ltr, rtl) in [
                (Start, Left, Right),
                (End, Right, Left),
                (Left, Left, Left),
                (Right, Right, Right),
                (Top, Top, Top),
                (Bottom, Bottom, Bottom),
            ] {
                set_layout_direction(LeftToRight, cx);
                let mut panel =
                    SlidePanelState::new(SlidePanelTopAnchor::WindowEdge, SlidePanelSizeConfig::new(0., 80., 600.))
                        .motion_enabled(false);
                panel.open(edge, cx.focus_handle());
                assert_eq!(edge.resolve(cx), ltr);
                let initial = panel.dimensions(edge, viewport).size;
                assert!(panel.begin_resize(pointer(100.), viewport, cx));
                panel.update_resize(pointer(if matches!(ltr, Left | Top) { 120. } else { 80. }), viewport, cx);
                assert_eq!(panel.main_axis_size(0.), initial + 20.);
                set_layout_direction(RightToLeft, cx);
                assert_eq!(edge.resolve(cx), rtl);
                panel.update_resize(pointer(105.), viewport, cx);
                assert_eq!(panel.is_resizing(), ltr == rtl);
                if ltr != rtl {
                    assert_eq!(panel.main_axis_size(0.), initial + 20.);
                }
                assert_eq!(panel.dimensions(edge, size(px(50.), px(50.))).size, 50.);
                panel.request_close();
                assert!(!panel.is_resizing());
            }
        });
    }

    #[test]
    fn default_duration_and_custom_exit_preserve_presence_lifecycle() {
        let mut state =
            SlidePanelState::new(SlidePanelTopAnchor::WindowEdge, SlidePanelSizeConfig::new(360., 200., 500.));
        state.active_edge = Some(SlidePanelEdge::Left);
        state.transition.elapse_for_test(Duration::ZERO);
        state.start_animation(1.);
        state.transition.elapse_for_test(Duration::from_millis(110));
        state.sync_animation();
        assert_eq!(state.open_progress(), 0.875);
        state.request_close();
        assert!(state.active_edge().is_some());
        state.transition.elapse_for_test(Duration::from_millis(220));
        state.sync_animation();
        assert!(state.active_edge().is_none());
        let mut state = state.motion(|m| m.presence.exit = crate::motion::Transition::instant());
        state.active_edge = Some(SlidePanelEdge::Right);
        state.start_animation(1.);
        state.transition.elapse_for_test(Duration::from_millis(220));
        state.sync_animation();
        state.request_close();
        assert!(state.active_edge().is_none());
        assert!(!state.transition.is_animating());
    }
}
