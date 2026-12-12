//! Shell geometry from `apps/shells/shell-2026`, resolved from the Radix look.
use gpui::{Hsla, Pixels, px};
use xgpui_luma::theme::ThemeMode;
use xgpui_luma_look_radix::Look;

use crate::theme::PhotolabLookExt;

pub(crate) const RAIL_WIDTH: Pixels = px(52.0);
pub(crate) const CANVAS_BORDER: Pixels = px(1.0);
pub(crate) const CANVAS_RADIUS: Pixels = px(10.0);
pub(crate) const INITIAL_SIDEBAR_WIDTH: Pixels = px(260.0);
pub(crate) const MIN_SIDEBAR_WIDTH: Pixels = px(200.0);
pub(crate) const MAX_SIDEBAR_WIDTH: Pixels = px(480.0);
pub(crate) const MIN_WORKSPACE_WIDTH: Pixels = px(380.0);
pub(crate) const CANVAS_TOP_INSET: Pixels = px(2.0);
pub(crate) const CANVAS_EDGE_INSET: Pixels = px(5.0);

pub(crate) fn shell_background(look: &Look, active: bool) -> Hsla {
    if active && look.mode() == ThemeMode::Light {
        gpui::rgb(0xececed).into()
    } else {
        look.chrome().app_background
    }
}

pub(crate) fn canvas_border_color(look: &Look) -> Hsla {
    look.chrome().border
}
