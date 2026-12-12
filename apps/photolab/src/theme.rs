//! The Radix look photolab starts with, and the shell colors resolved from it.
use std::sync::Arc;

use xgpui_luma::theme::{LumaChrome, ThemeMode};
use xgpui_luma_look_radix::{Accent, Gray, Look, ScaleFamily, SemanticRole};

/// Radix orange accent and sand neutral palette, dark mode: the same start as XGPUI Lab.
pub(crate) fn default_look() -> Arc<Look> {
    let look = Look::built_in();
    look.set_palettes(Accent::Orange, Gray::Sand);
    look.set_mode(ThemeMode::Dark);
    Arc::new(look)
}

/// The color controls (the grading wheel) draw their chrome from the look.
pub(crate) fn sync_color_controls(look: &Look) {
    let chrome = look.chrome();
    xgpui_luma_color::style::set_active_color_control_theme(xgpui_luma_color::style::ColorControlTheme::new(
        chrome.border,
        chrome.panel_background,
        matches!(look.mode(), ThemeMode::Dark),
    ));
}

/// Radix neutral state hierarchy.
#[derive(Clone, Copy)]
pub(crate) struct InteractionColors {
    pub hovered: gpui::Hsla,
}

pub(crate) trait PhotolabLookExt {
    fn chrome(&self) -> LumaChrome;
    fn interaction_colors(&self) -> InteractionColors;
}

impl PhotolabLookExt for Look {
    fn chrome(&self) -> LumaChrome {
        let color = |role| self.resolve_role(role).hsla();
        LumaChrome {
            // The light app background stays off-white so native macOS traffic-light effects remain legible.
            app_background: if self.mode() == ThemeMode::Light {
                gpui::rgb(0xf0f0f0).into()
            } else {
                color(SemanticRole::Background)
            },
            content_background: color(SemanticRole::Background),
            panel_background: color(SemanticRole::Surface),
            border: color(SemanticRole::Border),
            title_text: color(SemanticRole::Foreground),
            body_text: color(SemanticRole::Foreground),
            muted_text: color(SemanticRole::MutedForeground),
        }
    }

    fn interaction_colors(&self) -> InteractionColors {
        InteractionColors { hovered: self.resolve_step(ScaleFamily::Gray, 4).hsla() }
    }
}
