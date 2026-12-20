//! The Emoji design: a rating slider whose handle is a face that changes with the value.
//!
//! A full template: the handle is not a plain disc, so the themed template cannot draw it. The
//! pointer handling is still the SDK's (`attach_linear_interaction`, `attach_thumb_drag`); only the
//! drawing is custom.
use std::sync::Arc;

use gpui::{App, Div, Hsla, Stateful, Window, div, hsla, linear_color_stop, linear_gradient, prelude::*, px, relative};
use lucide_svg_static::Icon;
use xgpui_luma::style::lss::InlinePosition;
use xgpui_luma::theme::InteractionState;
use xgpui_luma::controls::slider::{
    display_position, SliderInteractionHandlers, SliderRenderModel, SliderTemplate, SliderTemplateHandlers, ThumbId,
    attach_linear_interaction, attach_thumb_drag, track_bounds_canvas,
};
use xgpui_luma::infra::icon::lucide_icon;
use xgpui_luma_l10n::Message;

use crate::language::messages::*;

/// The rating's faces and words, worst to best.
pub(crate) const FACES: [(Icon, fn() -> Message<'static>); 5] = [
    (Icon::FaceAngry, msg_cc_face_terrible),
    (Icon::FaceSlightlyFrowning, msg_cc_face_bad),
    (Icon::FaceNeutral, msg_cc_face_okay),
    (Icon::FaceSlightlySmiling, msg_cc_face_good),
    (Icon::FaceGrinning, msg_cc_face_loved),
];

/// Which of the five faces a position (0..1) shows.
pub(crate) fn face_index(position: f32) -> usize {
    ((position.clamp(0., 1.) * (FACES.len() - 1) as f32).round() as usize).min(FACES.len() - 1)
}

/// The color at a position: red at 0, through amber, to green at 1.
pub(crate) fn mood(position: f32) -> Hsla {
    hsla(position.clamp(0., 1.) * 125. / 360., 0.78, 0.58, 1.)
}

const HANDLE: f32 = 30.;
const TRACK: f32 = 8.;

pub(crate) struct EmojiTemplate {
    /// The face's own color on the handle.
    pub ink: Hsla,
    pub track: Hsla,
}

impl EmojiTemplate {
    pub(crate) fn new(ink: Hsla, track: Hsla) -> Arc<dyn SliderTemplate> {
        Arc::new(Self { ink, track })
    }
}

impl SliderTemplate for EmojiTemplate {
    fn minimum_position(&self, _state: InteractionState, cx: &App) -> InlinePosition {
        crate::custom_controls::kit::minimum_position(cx)
    }

    fn render(
        &self,
        model: &SliderRenderModel<'_>,
        handlers: SliderTemplateHandlers,
        _primary_thumb_id: ThumbId,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Stateful<Div> {
        let SliderTemplateHandlers {
            track_bounds,
            hover,
            mouse_down,
            mouse_move,
            mouse_up,
            mouse_up_out,
            drag_move,
            thumb_mouse_down,
        } = handlers;
        let interaction = SliderInteractionHandlers {
            hover,
            mouse_down,
            mouse_move,
            mouse_up,
            mouse_up_out,
            drag_move: drag_move.clone(),
        };
        let model_id = model.id.clone();
        let (ink, enabled) = (self.ink, model.enabled);
        let position = model.thumbs.first().map_or(0.5, |thumb| thumb.position.clamp(0., 1.));

        let handle = model.thumbs.first().map(|thumb| {
            let node = div()
                .debug_selector(|| "cc-emoji-handle".into())
                .id(("custom-controls-emoji-handle", thumb.id.as_u64() as usize))
                .absolute()
                .left(relative(display_position(position, model.reversed)))
                .ml(px(-HANDLE / 2.))
                .top(px(0.))
                .size(px(HANDLE))
                .rounded_full()
                .bg(mood(position))
                .flex()
                .items_center()
                .justify_center()
                .shadow_md()
                .child(lucide_icon(FACES[face_index(position)].0, ink, 26.));
            attach_thumb_drag(node, &model_id, thumb.id, thumb_mouse_down.clone(), drag_move.clone(), enabled)
        });

        // The inner box is the track: the handle's center runs from its left to its right edge.
        let track = div()
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px((HANDLE - TRACK) / 2.))
                    .h(px(TRACK))
                    .rounded_full()
                    .bg(self.track),
            )
            .child(
                div()
                    .debug_selector(|| "cc-emoji-fill".into())
                    .absolute()
                    .when(model.reversed, |fill| fill.right_0())
                    .when(!model.reversed, |fill| fill.left_0())
                    .w(relative(position))
                    .top(px((HANDLE - TRACK) / 2.))
                    .h(px(TRACK))
                    .rounded_full()
                    .bg(linear_gradient(
                        if model.reversed { 270. } else { 90. },
                        linear_color_stop(mood(0.), 0.),
                        linear_color_stop(mood(position), 1.),
                    )),
            )
            .child(track_bounds_canvas(track_bounds))
            .children(handle);
        let root = div()
            .debug_selector(|| "cc-emoji-track".into())
            .id(model.id.clone())
            .w_full()
            .h(px(HANDLE))
            .px(px(HANDLE / 2.))
            .child(track);
        attach_linear_interaction(root, model, interaction)
    }
}
