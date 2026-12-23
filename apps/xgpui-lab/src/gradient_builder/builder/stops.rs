//! Gradients tab stop list: a [`ColorStopList`] mirroring the gradient bar.
//!
//! The gradient bar ([`SliderControl`] thumbs plus `stop_colors`) stays the
//! source of truth. The list is keyed by `ThumbId::as_u64`, so rows, selection
//! and the inline editor survive edits made on the bar. List edits are applied
//! to the bar, and `rebuild_stops` pushes the canonical result back.
//!
//! Colors are source [`ColorValue`]s end to end (list ↔ `stop_colors` ↔
//! slider track ↔ renderers); nothing here maps them to a gamut. The pickers
//! edit over Display P3, so stops can be wider than sRGB.

use xgpui_color::RgbSpace;
use super::*;

use gpui::{App, Focusable, Window};

use crate::color_stop_list::{ColorStopListBuilder, ColorStopListEvent, HeaderActions, StopData, StopKey};

/// Rebuild the slider as a unit on preset changes. Inserting each thumb via
/// user actions would emit edits and clamp stops against the outgoing palette.
pub(super) struct StopBar {
    pub slider: Entity<SliderControl>,
    pub colors: HashMap<ThumbId, ColorValue>,
    pub domain: Arc<ColorSliderDomainRenderer>,
    pub track: ColorSliderTrackContext,
}

impl StopBar {
    pub fn new(stops: &[(f32, ColorValue)], look: &Look, cx: &mut Context<GradientBuilder>) -> Self {
        let builder = ColorSliderBuilder::gradient(
            "color-viz-gradient-stops",
            0.,
            stops.iter().map(|(_, color)| *color).collect(),
        )
        .expect("valid gradient colors")
        .thumb_policy(SliderThumbPolicy {
            min_count: STOP_LIMITS.0,
            max_count: STOP_LIMITS.1,
            min_distance: 0.02,
            allow_insert: true,
            allow_remove: true,
            allow_overlap: false,
        })
        .thumb_values(stops.iter().map(|&(position, color)| (position, Some(encode(color, OutputSpace::Srgb)))))
        .track_thickness(14.)
        .thumb_medium()
        .theme_is_dark(matches!(look.mode(), ThemeMode::Dark));
        let domain = builder.domain_renderer();
        let track = builder.track_context();
        let slider = builder.spawn(cx);
        let colors = slider.read(cx).thumbs().iter().zip(stops).map(|(thumb, &(_, color))| (thumb.id, color)).collect();
        cx.subscribe(&slider, |this, _, event, cx| this.handle_stops_event(event, cx)).detach();
        Self { slider, colors, domain, track }
    }
}

impl GradientBuilder {
    pub(super) fn spawn_stop_list(look: Arc<Look>, cx: &mut App) -> Entity<ColorStopList> {
        ColorStopListBuilder::new("color-viz-stop-list")
            .look(look)
            .positioned_stops(std::iter::empty())
            .count_limits(STOP_LIMITS.0, STOP_LIMITS.1)
            .header_actions(HeaderActions::ALL)
            .edit_gamut(RgbSpace::DisplayP3)
            .spawn(cx)
    }

    pub(super) fn wire_stop_list(&mut self, cx: &mut Context<Self>) {
        self._subscriptions.push(cx.subscribe(&self.stop_list, |this, _, event: &ColorStopListEvent, cx| {
            this.handle_stop_list_event(event, cx);
        }));
    }

    /// Push the bar's stops and selection into the list (host setters; no events).
    pub(super) fn sync_stop_list(&mut self, cx: &mut Context<Self>) {
        let stops: Vec<StopData> = self
            .ordered_stop_rows(cx)
            .into_iter()
            .map(|(thumb_id, position, color)| StopData { key: thumb_id.as_u64(), color, position: Some(position) })
            .collect();
        let selected = self.selected_stop.map(ThumbId::as_u64);
        self.stop_list.update(cx, |list, cx| {
            list.set_keyed_stops(stops, cx);
            list.select(selected, cx);
        });
    }

    /// The user grabbed a knob: select its stop and hold the stop's picker open
    /// while the knob keeps focus.
    pub(super) fn open_stop_editor(&mut self, thumb_id: ThumbId, cx: &mut Context<Self>) {
        self.linear.inspecting = false;
        self.linear.focus_editor = true;
        self.selected_stop = Some(thumb_id);
        self.stop_list.update(cx, |list, cx| list.open_editor(Some(thumb_id.as_u64()), cx));
        cx.notify();
    }

    /// A press outside the bar and list: the knob gives up focus, the picker
    /// closes, and nothing stays selected.
    pub(super) fn release_stop_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gradient_stops.read(cx).focus_handle(cx).contains_focused(window, cx) {
            window.blur(cx);
        }
        self.dismiss_linear_editor(cx);
    }

    fn thumb_for_key(&self, key: StopKey, cx: &Context<Self>) -> Option<ThumbId> {
        self.gradient_stops.read(cx).thumbs().iter().map(|thumb| thumb.id).find(|id| id.as_u64() == key)
    }

    pub(super) fn handle_stop_list_event(&mut self, event: &ColorStopListEvent, cx: &mut Context<Self>) {
        match *event {
            ColorStopListEvent::SelectionChanged(key) => match key.and_then(|key| self.thumb_for_key(key, cx)) {
                Some(thumb_id) => self.select_stop_row(thumb_id, cx),
                None => {
                    self.selected_stop = None;
                    cx.notify();
                }
            },
            ColorStopListEvent::ColorChanged { key, color } => {
                if let Some(thumb_id) = self.thumb_for_key(key, cx) {
                    self.stop_colors.insert(thumb_id, color);
                    self.rebuild_stops(cx);
                }
            }
            ColorStopListEvent::Added(key) => self.adopt_added_stop(key, cx),
            ColorStopListEvent::Removed(key) => match self.thumb_for_key(key, cx) {
                Some(thumb_id) => self.handle_delete_stop(thumb_id, cx),
                None => self.rebuild_stops(cx),
            },
            ColorStopListEvent::Reordered | ColorStopListEvent::Reversed | ColorStopListEvent::Distributed => {
                self.adopt_stop_slots(cx);
            }
            ColorStopListEvent::Activated(_) => {}
        }
    }

    /// The list inserted a stop under its own key; create the matching thumb
    /// and let the next sync replace the list's key with the thumb's.
    fn adopt_added_stop(&mut self, key: StopKey, cx: &mut Context<Self>) {
        let added = self.stop_list.read(cx).stops().iter().find(|stop| stop.key == key).copied();
        let Some(StopData { color, position: Some(position), .. }) = added else {
            self.rebuild_stops(cx);
            return;
        };
        let mut inserted = None;
        self.gradient_stops.update(cx, |slider, cx| inserted = slider.insert_thumb_at(position, cx));
        if let Some(thumb_id) = inserted {
            self.stop_colors.insert(thumb_id, color);
            self.selected_stop = Some(thumb_id);
        }
        self.rebuild_stops(cx);
    }

    /// Reorder / reverse / distribute: the list's sorted stops become the
    /// bar's sorted thumbs slot by slot, so thumbs never need to cross.
    fn adopt_stop_slots(&mut self, cx: &mut Context<Self>) {
        let list = self.stop_list.read(cx);
        let targets: Vec<StopData> = list.stops().to_vec();
        let selected_index = list.selected().and_then(|key| targets.iter().position(|stop| stop.key == key));
        let thumbs: Vec<ThumbId> = self.ordered_stop_rows(cx).into_iter().map(|(id, _, _)| id).collect();
        if thumbs.len() != targets.len() {
            self.rebuild_stops(cx);
            return;
        }
        for (thumb_id, stop) in thumbs.iter().zip(&targets) {
            self.stop_colors.insert(*thumb_id, stop.color);
        }
        // Moving in order can still clamp against a neighbour that has not moved
        // yet; a few passes settle every thumb because the order is preserved.
        for _ in 0..thumbs.len() {
            let mut moved = false;
            self.gradient_stops.update(cx, |slider, cx| {
                for (thumb_id, stop) in thumbs.iter().zip(&targets) {
                    moved |= slider.set_thumb_position(*thumb_id, stop.position.unwrap_or(0.0), cx);
                }
            });
            if !moved {
                break;
            }
        }
        if let Some(index) = selected_index {
            self.selected_stop = thumbs.get(index).copied();
        }
        self.rebuild_stops(cx);
    }
}

/// Matches the gradient bar's thumb policy.
pub(super) const STOP_LIMITS: (usize, usize) = (2, 8);
