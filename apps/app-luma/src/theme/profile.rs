//! Density profiles: how large the text is and how much room controls take.
//!
//! The *Shell* (title bar, rail, navigation, page headers) reads a little larger. The *Studio* (the
//! workspace screens) keeps small text but condenses controls and spacing. One table per profile
//! feeds both the Rust readers (`Look::typography`, `Look::metrics`) and the SDK stylesheet layer
//! (`Profile::lss`), so every SDK control follows without per-control edits.

use gpui::FontWeight;
use xgpui_luma::theme::{ControlMetricTokens, LumaTextStyle, LumaTypography, MetricTokens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Profile {
    #[default]
    Shell,
    Studio,
}

/// Size, line height and weight.
type T = (f32, f32, f32);

struct Spec {
    body: T,
    label: T,
    caption: T,
    code: T,
    h1: T,
    h2: T,
    h3: T,
    h4: T,
    /// Control height, padding x, padding y, gap, radius, icon size.
    control: (f32, f32, f32, f32, f32, f32),
}

const SHELL: Spec = Spec {
    body: (15.0, 22.0, 400.0),
    label: (14.0, 20.0, 500.0),
    caption: (12.0, 16.0, 500.0),
    code: (13.0, 18.0, 400.0),
    h1: (44.0, 52.0, 700.0),
    h2: (30.0, 36.0, 500.0),
    h3: (18.0, 26.0, 600.0),
    h4: (16.0, 22.0, 500.0),
    control: (32.0, 12.0, 6.0, 8.0, 6.0, 18.0),
};

const STUDIO: Spec = Spec {
    body: (12.5, 17.0, 400.0),
    label: (12.0, 16.0, 500.0),
    caption: (10.5, 14.0, 500.0),
    code: (11.0, 15.0, 400.0),
    h1: (26.0, 32.0, 700.0),
    h2: (18.0, 24.0, 600.0),
    h3: (13.0, 18.0, 600.0),
    h4: (12.5, 17.0, 500.0),
    control: (24.0, 8.0, 3.0, 4.0, 4.0, 14.0),
};

/// The text-and-layout size the user picked: a multiplier on every profile's type and density.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scale {
    S90,
    #[default]
    S100,
    S115,
    S130,
}

impl Scale {
    pub(crate) const ALL: [Self; 4] = [Self::S90, Self::S100, Self::S115, Self::S130];

    pub(crate) fn factor(self) -> f32 {
        match self {
            Self::S90 => 0.9,
            Self::S100 => 1.0,
            Self::S115 => 1.15,
            Self::S130 => 1.3,
        }
    }

    pub(crate) fn percent(self) -> u32 {
        (self.factor() * 100.0).round() as u32
    }

    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|scale| *scale == self).unwrap_or(1)
    }
}

/// Round to half a pixel so scaled sizes stay crisp.
fn half(value: f32) -> f32 {
    (value * 2.0).round() / 2.0
}

fn style((size, line_height, weight): T, scale: f32) -> LumaTextStyle {
    LumaTextStyle { size: half(size * scale), line_height: half(line_height * scale), weight: FontWeight(weight) }
}

impl Profile {
    fn spec(self) -> &'static Spec {
        match self {
            Self::Shell => &SHELL,
            Self::Studio => &STUDIO,
        }
    }

    /// The SDK typography with this profile's text sizes.
    pub(crate) fn typography(self, base: &LumaTypography, scale: Scale) -> LumaTypography {
        let k = scale.factor();
        let spec = self.spec();
        let mut typography = base.clone();
        let text = &mut typography.text;
        text.body = style(spec.body, k);
        text.label = style(spec.label, k);
        text.caption = style(spec.caption, k);
        text.code = style(spec.code, k);
        text.title = style(spec.h3, k);
        text.role.h1 = style(spec.h1, k);
        text.role.h2 = style(spec.h2, k);
        text.role.h3 = style(spec.h3, k);
        text.role.h4 = style(spec.h4, k);
        text.role.p = style(spec.body, k);
        typography
    }

    /// The SDK metrics with this profile's control scale.
    pub(crate) fn metrics(self, base: MetricTokens, scale: Scale) -> MetricTokens {
        let (height, padding_x, padding_y, gap, radius, icon_size) = self.scaled_control(scale);
        MetricTokens {
            control: ControlMetricTokens {
                radius,
                height,
                control_height: height,
                padding_x,
                padding_y,
                gap,
                icon_size,
            },
            ..base
        }
    }

    /// The control scale at `scale`: height, padding, gap, radius and icon size.
    fn scaled_control(self, scale: Scale) -> (f32, f32, f32, f32, f32, f32) {
        let k = scale.factor();
        let (height, padding_x, padding_y, gap, radius, icon_size) = self.spec().control;
        (
            half(height * k),
            half(padding_x * k),
            half(padding_y * k),
            half(gap * k),
            half(radius * k),
            half(icon_size * k),
        )
    }

    /// A literal layout length scaled for this profile and `scale`.
    pub(crate) fn space(self, value: f32, scale: Scale) -> f32 {
        let factor = match self {
            Self::Shell => 0.8,
            Self::Studio => 0.55,
        };
        half(value * factor * scale.factor())
    }

    /// The profile as a stylesheet layer over the SDK's `tokens.lss`.
    pub(crate) fn lss(self, scale: Scale) -> String {
        let spec = self.spec();
        let k = scale.factor();
        let text =
            |(size, line_height, weight): T| format!("text({}, {}, {weight})", half(size * k), half(line_height * k));
        let (height, padding_x, padding_y, gap, radius, icon_size) = self.scaled_control(scale);
        format!(
            "tokens {{
  metrics {{
    control {{
      height         = {height}
      control_height = {height}
      padding_x      = {padding_x}
      padding_y      = {padding_y}
      gap            = {gap}
      radius         = {radius}
      icon_size      = {icon_size}
    }}
  }}
  typography {{
    text {{
      body    = {body}
      label   = {label}
      caption = {caption}
      title   = {h3}
      code    = {code}
      role {{
        h1 = {h1}
        h2 = {h2}
        h3 = {h3}
        h4 = {h4}
        p  = {body}
      }}
    }}
  }}
}}
",
            body = text(spec.body),
            label = text(spec.label),
            caption = text(spec.caption),
            code = text(spec.code),
            h1 = text(spec.h1),
            h2 = text(spec.h2),
            h3 = text(spec.h3),
            h4 = text(spec.h4),
        )
    }
}
