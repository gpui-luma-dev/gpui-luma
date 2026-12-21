// Shell geometry from xgpui-luma/apps/shells/shell-2026.
use gpui::{Hsla, PathBuilder, Pixels, Point, Styled as _, point, px};
use xgpui_luma_look_radix::Look;
use crate::theme::ColorVizLookExt;

pub(super) const RAIL_WIDTH: Pixels = px(52.0);
pub(super) const CANVAS_BORDER: Pixels = px(1.0);
pub(super) const CANVAS_RADIUS: Pixels = px(10.0);
pub(super) const INITIAL_SIDEBAR_WIDTH: Pixels = px(260.0);
pub(super) const MIN_SIDEBAR_WIDTH: Pixels = px(200.0);
pub(super) const MAX_SIDEBAR_WIDTH: Pixels = px(480.0);
pub(super) const MIN_WORKSPACE_WIDTH: Pixels = px(380.0);
pub(super) const CANVAS_TOP_INSET: Pixels = px(2.0);
pub(super) const CANVAS_EDGE_INSET: Pixels = px(5.0);

pub(super) fn shell_background(look: &Look, active: bool) -> Hsla {
    if active && look.mode() == xgpui_luma::theme::ThemeMode::Light {
        gpui::rgb(0xececed).into()
    } else {
        look.chrome().app_background
    }
}

pub(super) fn canvas_border_color(look: &Look) -> Hsla {
    look.chrome().border
}

/// Repaints the four corners of a rounded canvas over its children.
///
/// GPUI clips `overflow_hidden` to the element's rectangle, not its rounded outline, so a child with
/// square corners (a panel fill, a header strip) shows past the canvas's curved border. Place this
/// as the last child over the canvas's whole border box: it covers what lies outside the outer
/// radius with `outside` and redraws the border's arc in `border_color`.
pub(super) fn rounded_corner_mask(
    radius: Pixels,
    border: Pixels,
    outside: Hsla,
    border_color: Hsla,
) -> impl gpui::IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (r, b) = (f32::from(radius), f32::from(border));
            let (left, top, right, bottom) = (
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.origin.x + bounds.size.width),
                f32::from(bounds.origin.y + bounds.size.height),
            );
            for (x0, y0, sx, sy) in [
                (left, top, 1.0, 1.0),
                (right, top, -1.0, 1.0),
                (left, bottom, 1.0, -1.0),
                (right, bottom, -1.0, -1.0),
            ] {
                // A mirrored corner runs its arcs the other way round.
                let sweep = sx * sy < 0.0;
                let at = |a: f32, c: f32| -> Point<Pixels> { point(px(x0 + sx * a), px(y0 + sy * c)) };
                // The wedge between the corner and the outer arc, overshooting outwards so
                // antialiasing leaves no seam against the surround.
                let mut wedge = PathBuilder::fill();
                wedge.move_to(at(-1.0, -1.0));
                wedge.line_to(at(r, -1.0));
                wedge.line_to(at(r, 0.0));
                wedge.arc_to(point(px(r), px(r)), px(0.0), false, sweep, at(0.0, r));
                wedge.line_to(at(-1.0, r));
                if let Ok(path) = wedge.build() {
                    window.paint_path(path, outside);
                }
                // The border's quarter ring, over anything a child painted into it.
                let mut ring = PathBuilder::fill();
                ring.move_to(at(r, 0.0));
                ring.arc_to(point(px(r), px(r)), px(0.0), false, sweep, at(0.0, r));
                ring.line_to(at(b, r));
                ring.arc_to(point(px(r - b), px(r - b)), px(0.0), false, !sweep, at(r, b));
                if let Ok(path) = ring.build() {
                    window.paint_path(path, border_color);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
