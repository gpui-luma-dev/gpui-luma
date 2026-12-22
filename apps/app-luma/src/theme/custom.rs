//! User theme customization: an accent, background and foreground color per mode, and a font. A full
//! palette is derived from the three colors and handed to every SDK control as a stylesheet layer, so
//! chosen colors reach controls, not just the app's own chrome.

use gpui::{Hsla, Rgba};
use xgpui_luma::theme::ThemeTokens;

/// The colors the user chose for one mode; `None` keeps the SDK's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Customization {
    pub accent: Option<Hsla>,
    pub background: Option<Hsla>,
    pub foreground: Option<Hsla>,
}

impl Customization {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The palette derived from a background, a foreground and an accent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Colors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub panel: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    subtle_bg: Hsla,
    subtle_fg: Hsla,
    hover: Hsla,
    pressed: Hsla,
    disabled_bg: Hsla,
    disabled_fg: Hsla,
    input_border: Hsla,
    placeholder: Hsla,
    strong_border: Hsla,
    nav_selected: Hsla,
}

pub(crate) fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: lerp(a.r, b.r), g: lerp(a.g, b.g), b: lerp(a.b, b.b), a: lerp(a.a, b.a) }.into()
}

fn luminance(color: Hsla) -> f32 {
    let c = color.to_rgb();
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// `#rrggbb`.
pub(crate) fn hex(color: Hsla) -> String {
    let c = color.to_rgb();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
}

impl Colors {
    /// The colors for one mode: the SDK's own, or derived from whatever the user chose.
    pub(crate) fn of(tokens: &ThemeTokens, custom: Customization) -> Self {
        let p = &tokens.palette;
        let accent = custom.accent.unwrap_or(p.data.accent_3);
        let background = custom.background.unwrap_or(p.app.background);
        let foreground = custom.foreground.unwrap_or(p.app.foreground);
        let on_accent = if luminance(accent) > 0.6 {
            gpui::rgb(0x111113).into()
        } else {
            gpui::white()
        };
        let mut colors = Self::derive(background, foreground, accent, on_accent);
        if custom.is_default() {
            // The SDK's own values, untouched.
            colors.muted = p.app.muted_foreground;
            colors.panel = p.surface.panel.background;
            colors.border = p.border.default;
        }
        colors
    }

    fn derive(background: Hsla, foreground: Hsla, accent: Hsla, on_accent: Hsla) -> Self {
        let dark = luminance(background) < 0.5;
        let panel = if dark {
            mix(background, foreground, 0.04)
        } else {
            mix(background, gpui::white(), 0.6)
        };
        Self {
            background,
            foreground,
            muted: mix(background, foreground, 0.62),
            panel,
            border: mix(background, accent, 0.28),
            accent,
            on_accent,
            subtle_bg: mix(background, accent, 0.1),
            subtle_fg: mix(accent, foreground, 0.4),
            hover: mix(background, accent, 0.16),
            pressed: mix(background, accent, 0.24),
            disabled_bg: mix(background, foreground, 0.06),
            disabled_fg: mix(background, foreground, 0.4),
            input_border: mix(background, accent, 0.4),
            placeholder: mix(background, foreground, 0.45),
            strong_border: mix(background, foreground, 0.4),
            nav_selected: mix(background, accent, 0.24),
        }
    }

    /// A stylesheet layer with these colors as the SDK's palette tokens. In dark mode the tokens sit in
    /// `mode dark`, so they outrank the SDK's own dark block.
    pub(crate) fn lss(&self, dark: bool) -> String {
        let h = hex;
        let body = format!(
            "palette {{
  app {{ background = {bg}  foreground = {fg}  muted_foreground = {muted} }}
  surface {{
    panel    {{ background = {panel}  foreground = {fg}  border = {border} }}
    floating {{ background = {panel}  foreground = {fg}  border = {border} }}
    subtle   {{ background = {subtle_bg}  foreground = {subtle_fg} }}
  }}
  state {{
    hover    {{ background = {hover}  foreground = {fg} }}
    pressed  {{ background = {pressed} }}
    selected {{ background = {accent}  foreground = {on_accent} }}
    disabled {{ background = {disabled_bg}  foreground = {disabled_fg} }}
  }}
  form {{ input {{ background = {panel}  foreground = {fg}  border = {input_border}  placeholder = {placeholder} }} }}
  focus {{ ring = {accent} }}
  border {{ default = {border}  strong = {strong} }}
  navigation {{
    background = {panel}  foreground = {fg}  muted_foreground = {muted}
    hover_background = {hover}  selected_background = {nav_selected}  selected_foreground = {fg}  border = {border}
  }}
  data {{
    accent_1 = {accent1}  accent_2 = {subtle_fg}  accent_3 = {accent}
    accent_4 = {accent4}  accent_5 = {accent5}
  }}
}}",
            bg = h(self.background),
            fg = h(self.foreground),
            muted = h(self.muted),
            panel = h(self.panel),
            border = h(self.border),
            subtle_bg = h(self.subtle_bg),
            subtle_fg = h(self.subtle_fg),
            hover = h(self.hover),
            pressed = h(self.pressed),
            accent = h(self.accent),
            on_accent = h(self.on_accent),
            disabled_bg = h(self.disabled_bg),
            disabled_fg = h(self.disabled_fg),
            input_border = h(self.input_border),
            placeholder = h(self.placeholder),
            strong = h(self.strong_border),
            nav_selected = h(self.nav_selected),
            accent1 = h(mix(self.accent, self.foreground, 0.7)),
            accent4 = h(mix(self.background, self.accent, 0.7)),
            accent5 = h(mix(self.background, self.accent, 0.5)),
        );
        if dark {
            format!("tokens {{ mode dark {{ {body} }} }}")
        } else {
            format!("tokens {{ {body} }}")
        }
    }
}
