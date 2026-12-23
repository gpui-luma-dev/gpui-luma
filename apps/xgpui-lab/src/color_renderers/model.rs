//! The same field and domain combinations as the color controls in the Workshop.
use super::{Hsv, Space, p3};
use std::sync::Arc;
use xgpui_luma_color::color_field::{
    CircleDomain, ColorFieldModel2D, FieldDomain2D, GammaCorrectedHsvWheelModel, HsAtValueModel, HslWheelModel,
    HueSaturationLightnessModel, HueSaturationWheelModel, HvAtSaturationModel, OklchWheelModel, RectDomain,
    SvAtHueModel, TriangleDomain, WhiteMixHueWheelModel,
};

/// Discriminants match the model cases in field.wgsl.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Model {
    HueValue = 0,
    SaturationValue = 1,
    HueSaturation = 2,
    Hsl = 3,
    Triangle = 4,
    HsvWheel = 5,
    WhiteMix = 6,
    HslWheel = 7,
    Gamma = 8,
    Oklch = 9,
}

impl Model {
    pub const ALL: [Self; 10] = [
        Self::HueValue,
        Self::SaturationValue,
        Self::HueSaturation,
        Self::Hsl,
        Self::Triangle,
        Self::HsvWheel,
        Self::WhiteMix,
        Self::HslWheel,
        Self::Gamma,
        Self::Oklch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::HueValue => "Hue & Value",
            Self::SaturationValue => "Saturation & Value",
            Self::HueSaturation => "Hue & Saturation",
            Self::Hsl => "Hue & Lightness",
            Self::Triangle => "Saturation & Value Triangle",
            Self::HsvWheel => "HSV Wheel",
            Self::WhiteMix => "White Mix Wheel",
            Self::HslWheel => "HSL Wheel",
            Self::Gamma => "Gamma-corrected HSV Wheel",
            Self::Oklch => "OKLCH Wheel",
        }
    }

    pub fn sdk(self) -> Arc<dyn ColorFieldModel2D + Send + Sync> {
        match self {
            Self::HueValue => Arc::new(HvAtSaturationModel),
            Self::SaturationValue | Self::Triangle => Arc::new(SvAtHueModel),
            Self::HueSaturation => Arc::new(HsAtValueModel),
            Self::Hsl => Arc::new(HueSaturationLightnessModel),
            Self::HsvWheel => Arc::new(HueSaturationWheelModel),
            Self::WhiteMix => Arc::new(WhiteMixHueWheelModel),
            Self::HslWheel => Arc::new(HslWheelModel),
            Self::Gamma => Arc::new(GammaCorrectedHsvWheelModel),
            Self::Oklch => Arc::new(OklchWheelModel),
        }
    }

    pub fn is_wheel(self) -> bool {
        matches!(self, Self::HsvWheel | Self::WhiteMix | Self::HslWheel | Self::Gamma | Self::Oklch)
    }

    pub fn domain(self) -> Arc<dyn FieldDomain2D + Send + Sync> {
        match self {
            Self::Triangle => Arc::new(TriangleDomain::up()),
            Self::HueValue | Self::SaturationValue | Self::HueSaturation | Self::Hsl => Arc::new(RectDomain),
            _ => Arc::new(CircleDomain),
        }
    }

    pub fn axes(self) -> [&'static str; 2] {
        match self {
            Self::HueValue => ["Hue", "Value"],
            Self::SaturationValue | Self::Triangle => ["Saturation", "Value"],
            Self::Hsl => ["Hue", "Lightness"],
            Self::WhiteMix | Self::Gamma | Self::Oklch => ["Hue", "Radius"],
            _ => ["Hue", "Saturation"],
        }
    }

    pub fn fixed_channel(self, hsv: Hsv) -> f32 {
        match self {
            Model::HueValue => hsv.s,
            Model::SaturationValue | Model::Triangle => hsv.h,
            Model::HueSaturation | Model::HsvWheel | Model::HslWheel | Model::Oklch => hsv.v,
            Model::Hsl | Model::WhiteMix | Model::Gamma => 0.,
        }
    }

    pub fn initial(self) -> Hsv {
        let base = Hsv { h: 212., s: 0.7, v: 0.75, a: 1. };
        match self {
            Self::HueValue | Self::Hsl => Hsv { s: 1., v: 0.82, ..base },
            Self::SaturationValue => Hsv { h: 210., ..base },
            Self::Triangle => Hsv { h: 210., s: 0.55, v: 0.6, ..base },
            Self::HslWheel | Self::Oklch => Hsv { v: 0.5, ..base },
            _ => base,
        }
    }

    /// Presets for models with a fixed-channel selector. OKLCH has a slider instead.
    pub fn presets(self) -> Option<(&'static str, &'static [&'static str])> {
        let levels: &[&str] = &["0%", "25%", "50%", "75%", "100%"];
        match self {
            Self::HueValue => Some(("Saturation", levels)),
            Self::SaturationValue | Self::Triangle => Some((
                "Hue",
                &["0°", "30°", "60°", "90°", "120°", "150°", "180°", "210°", "240°", "270°", "300°", "330°"],
            )),
            Self::HueSaturation | Self::HsvWheel => Some(("Value", levels)),
            Self::HslWheel => Some(("Lightness", levels)),
            Self::Hsl | Self::WhiteMix | Self::Gamma | Self::Oklch => None,
        }
    }

    pub fn fixed_index(self, hsv: Hsv) -> usize {
        match self {
            Self::HueValue => (hsv.s * 4.).round() as usize,
            Self::SaturationValue | Self::Triangle => (hsv.h / 30.).round() as usize,
            _ => (hsv.v * 4.).round() as usize,
        }
    }

    pub fn with_fixed(self, hsv: Hsv, index: usize) -> Hsv {
        match self {
            Self::HueValue => Hsv { s: index as f32 / 4., ..hsv },
            Self::SaturationValue | Self::Triangle => Hsv { h: index as f32 * 30., ..hsv },
            _ => Hsv { v: index as f32 / 4., ..hsv },
        }
    }

    pub fn caption(self, sdk: &dyn ColorFieldModel2D, hsv: Hsv, space: Space) -> String {
        let hue = format!("Hue {:.0}°", hsv.h);
        let selection = match self {
            Self::Hsl => format!("{hue} · Lightness {:.0}%", (1. - sdk.uv_from_hsv(&hsv).1) * 100.),
            Self::HslWheel => format!("{hue} · Saturation {:.0}% · Lightness {:.0}%", hsv.s * 100., hsv.v * 100.),
            Self::WhiteMix | Self::Gamma | Self::Oklch => format!("{hue} · Radius {:.0}%", hsv.s * 100.),
            _ => format!("{hue} · Saturation {:.0}% · Value {:.0}%", hsv.s * 100., hsv.v * 100.),
        };
        if space == Space::P3 {
            return match p3::selection(self, hsv).and_then(|rgb| Ok(rgb.encode()?.components())) {
                Ok([r, g, b]) => format!("{selection} · color(display-p3 {r:.3} {g:.3} {b:.3})"),
                Err(error) => format!("{selection} · {error}"),
            };
        }
        let rgb = sdk.thumb_color(&hsv).to_rgb();
        let [r, g, b] = [rgb.r, rgb.g, rgb.b].map(|channel| (channel * 255.).round() as u8);
        format!("{selection} · sRGB #{r:02X}{g:02X}{b:02X}")
    }
}
