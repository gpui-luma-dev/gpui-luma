mod control_group;
mod custom;
mod look;
mod profile;

use std::sync::Arc;

use gpui::{Styled, px};
use xgpui_luma::theme::{LumaChrome, LumaTextStyle, LumaTypography, ThemeMode};

pub(crate) use custom::hex;
pub(crate) use look::{Look, ScaleFamily};
pub(crate) use profile::{Profile, Scale};

/// Monospace family bundled with the lab (`assets/fonts/ibm-plex-mono`, OFL).
/// Bundled so values render the same on every platform.
pub(crate) const MONO_FAMILY: &str = "IBM Plex Mono";
const IBM_PLEX_MONO: &[u8] = include_bytes!("../assets/fonts/ibm-plex-mono/IBMPlexMono-IBMPlexMonoRegular.ttf");

/// Register the lab's bundled fonts with GPUI. Call once at startup, before any window opens.
pub(crate) fn register_fonts(cx: &mut gpui::App) -> anyhow::Result<()> {
    cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(IBM_PLEX_MONO)])
}

/// The SDK default theme (light/dark tokens and stylesheet), starting in dark mode.
/// The mode the app opens in, and the one "Reset to default" returns to.
pub(crate) const DEFAULT_MODE: ThemeMode = ThemeMode::Dark;

pub(crate) fn default_look() -> Arc<Look> {
    let look = Look::sdk_default();
    look.set_mode(DEFAULT_MODE);
    Arc::new(look)
}

/// Typography and shell colors for this application, resolved from the SDK palette.
pub(crate) trait ColorVizLookExt {
    fn chrome(&self) -> LumaChrome;
    fn interaction_colors(&self) -> InteractionColors;
    fn typography_scale(&self, size: TextSize) -> LumaTextStyle;
    fn scrollbar_template(&self) -> Arc<dyn xgpui_luma::controls::scrollbar::ScrollbarTemplate>;
}

/// Neutral state hierarchy, resolved from the shared custom palette.
#[derive(Clone, Copy)]
pub(crate) struct InteractionColors {
    pub selected: gpui::Hsla,
    pub hovered: gpui::Hsla,
    pub pressed: gpui::Hsla,
}
impl InteractionColors {
    pub fn background(self, selected: bool, state: xgpui_luma::theme::InteractionState) -> Option<gpui::Hsla> {
        if state.disabled {
            None
        } else if state.pressed {
            Some(self.pressed)
        } else if state.hovered || state.focused {
            Some(self.hovered)
        } else if selected {
            Some(self.selected)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum TextSize {
    Xs,
    Sm,
    Base,
}

impl ColorVizLookExt for Look {
    fn chrome(&self) -> LumaChrome {
        let colors = self.colors();
        LumaChrome {
            app_background: if self.mode() == ThemeMode::Light && self.customization().background.is_none() {
                gpui::rgb(0xf0f0f0).into()
            } else {
                colors.background
            },
            content_background: colors.background,
            panel_background: colors.panel,
            border: colors.border,
            title_text: colors.foreground,
            body_text: colors.foreground,
            muted_text: colors.muted,
        }
    }

    fn interaction_colors(&self) -> InteractionColors {
        let gray = |step| self.resolve_step(ScaleFamily::Gray, step).hsla();
        InteractionColors { selected: gray(3), hovered: gray(4), pressed: gray(5) }
    }

    /// The lab's text sizes in pixels; the SDK has no text size scale.
    fn typography_scale(&self, size: TextSize) -> LumaTextStyle {
        let text = LumaTypography::default().text;
        match size {
            TextSize::Xs => text.caption,
            TextSize::Sm => LumaTextStyle { weight: text.body.weight, ..text.label },
            TextSize::Base => text.body,
        }
    }

    fn scrollbar_template(&self) -> Arc<dyn xgpui_luma::controls::scrollbar::ScrollbarTemplate> {
        Arc::new(xgpui_luma::controls::scrollbar::ThemedScrollbarTemplate::new(Arc::new(ColorVizScrollbarTheme(
            self.clone(),
        ))))
    }
}

pub(crate) trait TypographyExt: Styled + Sized {
    fn typography_style(self, style: LumaTextStyle) -> Self {
        self.text_size(px(style.size)).line_height(px(style.line_height)).font_weight(style.weight)
    }
}
impl<T: Styled> TypographyExt for T {}

pub(crate) fn icon_button(
    look: &Look,
    id: impl Into<gpui::SharedString>,
    icon: lucide_svg_static::Icon,
) -> xgpui_luma::controls::button::ButtonBuilder {
    look.button(id).role(xgpui_luma::controls::button_family::ButtonFamilyRole::Icon).icon(icon)
}

struct ColorVizScrollbarTheme(Look);
impl xgpui_luma::controls::scrollbar::ScrollbarTheme for ColorVizScrollbarTheme {
    /// The SDK scrollbar with a clear track and a gray thumb that darkens on hover and press (#433).
    fn state_style(&self, state: xgpui_luma::theme::InteractionState) -> xgpui_luma::style::StyleBinding {
        use xgpui_luma::style::lss::{Overrides, PartId, Prop};
        use xgpui_luma::style::lss_color;
        let thumb = self
            .0
            .resolve_step(
                ScaleFamily::Gray,
                if state.pressed {
                    10
                } else if state.hovered {
                    9
                } else {
                    7
                },
            )
            .hsla();
        let root = PartId::ROOT;
        xgpui_luma::style::StyleBinding::sdk("scrollbar").overrides(
            Overrides::new().set(root, Prop::new("background"), lss_color(gpui::transparent_black())).set(
                root,
                Prop::new("thumb"),
                lss_color(thumb),
            ),
        )
    }
    fn metrics(&self) -> xgpui_luma::theme::MetricTokens {
        self.0.metrics()
    }
}
