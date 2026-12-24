use gpui::{Div, IntoElement};
use xgpui_luma::controls::badge::Badge as SdkBadge;
pub use xgpui_luma::controls::badge::BadgeIconPlacement;
use xgpui_luma::infra::{icon::IconSource, label::UiText};

use crate::look::ShadcnLook;
use crate::size::ShadcnSize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BadgeVariant {
    #[default]
    Default,
    Secondary,
    Outline,
    Ghost,
}

impl BadgeVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Secondary => "secondary",
            Self::Outline => "outline",
            Self::Ghost => "ghost",
        }
    }
}

#[derive(Clone)]
pub struct Badge {
    look: ShadcnLook,
    label: UiText,
    variant: BadgeVariant,
    size: ShadcnSize,
    icon: Option<IconSource>,
    icon_placement: BadgeIconPlacement,
}

impl Badge {
    pub fn new(look: ShadcnLook, label: impl Into<UiText>) -> Self {
        Self {
            look,
            label: label.into(),
            variant: BadgeVariant::Default,
            size: ShadcnSize::Md,
            icon: None,
            icon_placement: BadgeIconPlacement::Start,
        }
    }

    pub fn label(mut self, label: impl Into<UiText>) -> Self {
        self.label = label.into();
        self
    }

    pub fn variant(mut self, variant: BadgeVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ShadcnSize) -> Self {
        self.size = size;
        self
    }

    pub fn icon(mut self, icon: impl Into<IconSource>, placement: BadgeIconPlacement) -> Self {
        self.icon = Some(icon.into());
        self.icon_placement = placement;
        self
    }

    pub fn start_icon(self, icon: impl Into<IconSource>) -> Self {
        self.icon(icon, BadgeIconPlacement::Start)
    }

    pub fn end_icon(self, icon: impl Into<IconSource>) -> Self {
        self.icon(icon, BadgeIconPlacement::End)
    }
}

/// The badge's `.lss` (`style/badge.lss`) for `variant` at `size` (#433): the badge draws from its resolved root.
pub fn badge_style(
    theme: &ShadcnLook,
    variant: BadgeVariant,
    size: ShadcnSize,
) -> xgpui_luma::controls::badge::StyledBadge {
    let look = theme.clone();
    let binding = xgpui_luma::style::StyleBinding::new(
        "badge",
        xgpui_luma::style::ThemeSource::Live(std::sync::Arc::new(move || look.style_theme())),
    );
    let binding = if size != ShadcnSize::Md {
        binding.attr("size", size.key())
    } else {
        binding
    };
    let binding = if variant != BadgeVariant::Default {
        binding.variant(variant.as_str())
    } else {
        binding
    };
    xgpui_luma::controls::badge::StyledBadge::new(binding)
}

impl IntoElement for Badge {
    type Element = Div;

    fn into_element(self) -> Self::Element {
        let badge = SdkBadge::new(self.label).styled(badge_style(&self.look, self.variant, self.size));
        match self.icon {
            Some(icon) => badge.icon(icon).icon_placement(self.icon_placement),
            None => badge,
        }
        .into_element()
    }
}

impl ShadcnLook {
    pub fn badge(&self, label: impl Into<UiText>) -> Badge {
        Badge::new(self.clone(), label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xgpui_luma::style::PartRead;
    use crate::tokens::ShadcnToken;

    fn sample_look() -> ShadcnLook {
        crate::test_support::fallback_look()
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn start_and_end_icons_follow_the_language_of_a_retained_label() {
        use gpui::{App, Context, ParentElement, Render, TestAppContext, Window};
        use xgpui_luma::infra::{label::ReadingDirection, popup_placement::LayoutDirection};

        struct Host(Badge);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                gpui::div().child(self.0.clone())
            }
        }

        let mut app = TestAppContext::single();
        let label = UiText::localized(|cx: &App| match ReadingDirection::of(cx) {
            LayoutDirection::LeftToRight => "A long label".into(),
            LayoutDirection::RightToLeft => "تم".into(),
        });
        let badge = sample_look().badge(label);
        let icon = lucide_svg_static::Icon::Check;
        let (host, cx) = app.add_window_view(|_, _| Host(badge.clone().start_icon(icon)));
        cx.run_until_parked();
        let bounds = |cx: &mut gpui::VisualTestContext| {
            let label = cx.debug_bounds("badge-label").unwrap();
            let icon = cx.debug_bounds("badge-icon").unwrap();
            (icon.left() < label.left(), label.size.width)
        };
        let (left, english) = bounds(cx);
        assert!(left);
        cx.update(|_, cx| {
            cx.set_global(LayoutDirection::RightToLeft);
            cx.refresh_windows();
        });
        cx.run_until_parked();
        let (left, arabic) = bounds(cx);
        assert!(!left && arabic < english);
        host.update(cx, |host, cx| {
            host.0 = badge.end_icon(icon);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(bounds(cx).0);
    }

    #[test]
    fn default_badge_uses_primary_tokens() {
        let shadcn = sample_look();
        let resolved = badge_style(&shadcn, BadgeVariant::Default, ShadcnSize::Md).resolve();
        let look = resolved.root();

        crate::assert_close(look.color("background"), shadcn.color(ShadcnToken::Primary));
        crate::assert_close(look.color("foreground"), shadcn.color(ShadcnToken::PrimaryForeground));
    }

    #[test]
    fn outline_badge_uses_border_in_dark_mode() {
        let shadcn = sample_look();
        shadcn.set_mode(xgpui_luma::theme::ThemeMode::Dark);
        let resolved = badge_style(&shadcn, BadgeVariant::Outline, ShadcnSize::Md).resolve();
        let look = resolved.root();

        crate::assert_close(look.color("foreground"), shadcn.color(ShadcnToken::Foreground));
        crate::assert_close(
            look.painted("border").expect("outline border"),
            shadcn.token_color("input").expect("input"),
        );
    }

    #[test]
    fn ghost_badge_is_transparent() {
        let shadcn = sample_look();
        let resolved = badge_style(&shadcn, BadgeVariant::Ghost, ShadcnSize::Md).resolve();
        let look = resolved.root();

        assert_eq!(look.color("background").a, 0.0);
        assert!(look.painted("border").is_none());
    }

    #[test]
    fn badge_size_resolves_button_typography() {
        let shadcn = sample_look();
        let small = badge_style(&shadcn, BadgeVariant::Secondary, ShadcnSize::Sm).resolve();
        let small = small.root();
        let medium = badge_style(&shadcn, BadgeVariant::Secondary, ShadcnSize::Md).resolve();
        let medium = medium.root();
        let large = badge_style(&shadcn, BadgeVariant::Secondary, ShadcnSize::Lg).resolve();
        let large = large.root();

        let size = |badge: xgpui_luma::style::lss::PartView<'_>| badge.typography(12.0, 16.0).size;
        assert!(size(small) < size(medium));
        assert!(size(medium) < size(large));
        assert_eq!(small.number("icon_size"), size(small));
        assert_eq!(large.number("icon_size"), size(large));
    }
}
