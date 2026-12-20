//! Non-interactive, look-owned Radix Avatar: image with a short-text or icon fallback.
//! Geometry follows the [Radix Avatar reference](https://www.radix-ui.com/themes/docs/components/avatar).

use std::sync::Arc;
#[cfg(test)]
use gpui::{FontWeight, Hsla};
use gpui::{ElementId, ImageSource, IntoElement, RenderOnce};
pub use xgpui_luma::controls::avatar::AvatarStyle;
use xgpui_luma::controls::avatar::{Avatar as SdkAvatar, StyledAvatar};
use xgpui_luma::infra::label::UiText;
use xgpui_luma::controls::button::ControlIcon;
use crate::{Look, Radius, Tone};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarVariant {
    Solid,
    #[default]
    Soft,
}
impl AvatarVariant {
    pub const ALL: [Self; 2] = [Self::Solid, Self::Soft];
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Soft => "Soft",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarSize {
    One,
    Two,
    #[default]
    Three,
    Four,
    Five,
    Six,
    Seven,
    Eight,
    Nine,
}
impl AvatarSize {
    pub const ALL: [Self; 9] = [
        Self::One,
        Self::Two,
        Self::Three,
        Self::Four,
        Self::Five,
        Self::Six,
        Self::Seven,
        Self::Eight,
        Self::Nine,
    ];
    pub fn as_str(self) -> &'static str {
        ["1", "2", "3", "4", "5", "6", "7", "8", "9"][self as usize]
    }
    pub fn label(self) -> &'static str {
        ["Size 1", "Size 2", "Size 3", "Size 4", "Size 5", "Size 6", "Size 7", "Size 8", "Size 9"][self as usize]
    }
    /// The avatar's diameter, from `avatar.lss`.
    pub fn diameter(self) -> f32 {
        crate::style::lss_number("avatar", &[("size", self.as_str())], "height")
    }
    /// The avatar's corner radius, from `avatar.lss`; a full radius is a circle (half the diameter).
    pub fn corner_radius(self, radius: Radius) -> f32 {
        if radius == Radius::Full {
            self.diameter() / 2.0
        } else {
            crate::style::lss_number("avatar", &[("size", self.as_str()), ("radius", radius.as_str())], "radius")
        }
    }
}

type StyleOverride = Arc<dyn Fn(&mut AvatarStyle) + Send + Sync>;

/// A display element, not a button. Rebuild it with the owning view when the look changes.
#[derive(Clone, IntoElement)]
pub struct Avatar {
    look: Look,
    avatar: SdkAvatar,
    variant: AvatarVariant,
    tone: Tone,
    high_contrast: bool,
    size: AvatarSize,
    radius: Radius,
    style_override: Option<StyleOverride>,
}
impl Avatar {
    /// Literal or localized initials are uppercased and limited to two graphemes.
    #[track_caller]
    pub fn new(look: &Look, text: impl Into<UiText>) -> Self {
        Self {
            look: look.clone(),
            avatar: SdkAvatar::new(text),
            variant: AvatarVariant::Soft,
            tone: Tone::Accent,
            high_contrast: false,
            size: AvatarSize::Three,
            radius: Radius::Medium,
            style_override: None,
        }
    }
    /// Override the call-site ID for siblings built in a loop.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.avatar = self.avatar.id(id);
        self
    }
    /// Give the image and all fallback states the same accessible name.
    pub fn aria_label(mut self, name: impl Into<UiText>) -> Self {
        self.avatar = self.avatar.aria_label(name);
        self
    }
    /// Image is cropped to cover the avatar. Text/icon remains its loading/error fallback.
    pub fn image(mut self, image: impl Into<ImageSource>) -> Self {
        self.avatar = self.avatar.image(image);
        self
    }
    pub fn icon(mut self, icon: impl Into<ControlIcon>) -> Self {
        self.avatar = self.avatar.icon(icon);
        self
    }
    pub fn variant(mut self, variant: AvatarVariant) -> Self {
        self.variant = variant;
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn high_contrast(mut self, high_contrast: bool) -> Self {
        self.high_contrast = high_contrast;
        self
    }
    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }
    pub fn radius(mut self, radius: Radius) -> Self {
        self.radius = radius;
        self
    }

    /// Adjust resolved appearance locally, preserving palette updates for untouched colors.
    /// Later calls replace the previous override.
    /// ```
    /// use xgpui_luma_look_radix::{Avatar, Look};
    /// let avatar = Avatar::new(&Look::built_in(), "BG").style_override(|style| {
    ///     style.icon_size = 20.0;
    ///     style.font_size = 15.0;
    ///     style.line_height = 18.0;
    /// });
    /// ```
    pub fn style_override(mut self, customize: impl Fn(&mut AvatarStyle) + Send + Sync + 'static) -> Self {
        self.style_override = Some(Arc::new(customize));
        self
    }

    /// The `.lss` avatar (`style/avatar.lss`) for this variant, tone, contrast, size and radius.
    fn styled(&self) -> StyledAvatar {
        let binding = xgpui_luma::style::StyleBinding::new("avatar", crate::textfield::live_source(&self.look));
        let binding = match self.variant {
            AvatarVariant::Soft => binding,
            AvatarVariant::Solid => binding.variant("solid"),
        };
        let binding = if self.size != AvatarSize::Two {
            binding.attr("size", self.size.as_str())
        } else {
            binding
        };
        let binding = if self.tone == Tone::Gray {
            binding.attr("tone", "gray")
        } else {
            binding
        };
        // Medium is the base radius.
        let binding = if self.radius != Radius::Medium {
            binding.attr("radius", self.radius.as_str())
        } else {
            binding
        };
        let binding = binding.state("high_contrast", self.high_contrast);
        StyledAvatar::new(binding)
    }

    /// Inspect the style. Localized initials use the single-letter size until render.
    pub fn resolve_style(&self) -> AvatarStyle {
        let mut style = self.avatar.preview_style(&self.styled());
        refine(&mut style, self.radius, self.style_override.as_ref());
        style
    }

    #[cfg(test)]
    fn colors(&self) -> (Hsla, Hsla) {
        let style = self.resolve_style();
        (style.background, style.foreground)
    }
}

fn refine(style: &mut AvatarStyle, radius: Radius, customize: Option<&StyleOverride>) {
    if radius == Radius::Full {
        style.radius = style.diameter / 2.;
    }
    if let Some(customize) = customize {
        customize(style);
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let styled = self.styled();
        self.avatar
            .styled(styled)
            .render_with_style(cx, |style| refine(style, self.radius, self.style_override.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_override_preserves_live_palette_and_does_not_change_siblings() {
        let look = Look::built_in();
        let custom = Avatar::new(&look, "BG").style_override(|style| {
            style.icon_size = 20.0;
            style.font_weight = FontWeight::BOLD;
            style.diameter = 48.0;
        });
        let normal = Avatar::new(&look, "BG");
        let before = custom.resolve_style().background;
        look.set_mode(xgpui_luma::theme::ThemeMode::Dark);
        let style = custom.resolve_style();
        assert_ne!(style.background, before);
        crate::control_group::assert_close(style.background, normal.resolve_style().background);
        assert_eq!(style.icon_size, 20.0);
        assert_eq!(style.diameter, 48.0);
        assert_eq!(style.font_weight, FontWeight::BOLD);
        assert_eq!(normal.resolve_style().diameter, 40.0);
        assert_eq!(normal.resolve_style().font_weight, FontWeight::MEDIUM);
    }

    #[test]
    fn sizes_and_radius_match_radix() {
        for (size, diameter) in
            AvatarSize::ALL.into_iter().zip([24.0, 32.0, 40.0, 48.0, 64.0, 80.0, 96.0, 128.0, 160.0])
        {
            assert_eq!(size.diameter(), diameter);
            assert_eq!(size.corner_radius(Radius::None), 0.0);
            assert_eq!(size.corner_radius(Radius::Full), diameter / 2.0);
            assert!(size.corner_radius(Radius::Small) < size.corner_radius(Radius::Medium));
            assert!(size.corner_radius(Radius::Medium) < size.corner_radius(Radius::Large));
        }
        let look = Look::built_in();
        assert_eq!(Avatar::new(&look, "e\u{301}").resolve_style().font_size, 18.);
        assert_eq!(Avatar::new(&look, "مُح").resolve_style().font_size, 16.);
    }
    #[test]
    fn colors_follow_mode_tone_and_contrast() {
        let look = Look::built_in();
        for mode in [xgpui_luma::theme::ThemeMode::Light, xgpui_luma::theme::ThemeMode::Dark] {
            look.set_mode(mode);
            for tone in [Tone::Accent, Tone::Gray] {
                for variant in AvatarVariant::ALL {
                    let normal = Avatar::new(&look, "V").tone(tone).variant(variant).colors();
                    let high = Avatar::new(&look, "BG").tone(tone).variant(variant).high_contrast(true).colors();
                    crate::control_group::assert_close(
                        normal.0,
                        tone.step(&look, if variant == AvatarVariant::Solid { 9 } else { 3 }),
                    );
                    crate::control_group::assert_close(
                        high.1,
                        tone.step(&look, if variant == AvatarVariant::Solid { 1 } else { 12 }),
                    );
                }
            }
        }
    }
}
