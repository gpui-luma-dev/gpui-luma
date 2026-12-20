//! The badge read from `.lss` (issue #285): `badge.lss`.

use crate::infra::icon::{IconSource, render_icon_source};
use crate::infra::label::{ReadingDirection, UiText};
use crate::infra::popup_placement::LayoutDirection;
use crate::style::{
    PartRead, StyleBinding,
    lss::{InlinePosition, Prop},
};
use gpui::{Div, IntoElement, RenderOnce, div, prelude::*, px};

/// The badge's `.lss` values for one binding (the `badge` control, with the look's variant and size).
#[derive(Clone)]
pub struct StyledBadge {
    binding: StyleBinding,
}

impl StyledBadge {
    pub fn new(binding: StyleBinding) -> Self {
        Self { binding }
    }

    /// The SDK alone.
    pub fn sdk() -> Self {
        Self::new(StyleBinding::sdk("badge"))
    }

    /// The badge's style for the binding's attributes and states (#433): the badge draws from its root.
    pub fn resolve(&self) -> std::sync::Arc<crate::style::lss::Resolved> {
        self.binding.resolve(&[], 1.0)
    }
}

/// A passive label with an optional decorative icon. Text resolves in the current language at render time.
pub struct Badge {
    label: UiText,
    icon: Option<IconSource>,
    placement: Option<BadgeIconPlacement>,
    styled: StyledBadge,
}

/// Explicit icon placement in reading order. Without an override, LSS chooses the side.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BadgeIconPlacement {
    #[default]
    Start,
    End,
}

impl Badge {
    /// A badge from the SDK's LSS with a literal or localized label.
    pub fn new(label: impl Into<UiText>) -> Self {
        Self { label: label.into(), icon: None, placement: None, styled: StyledBadge::sdk() }
    }

    /// Show a decorative icon on the side specified by `icon_position`.
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Override the stylesheet for a look that specifies start or end explicitly.
    pub fn icon_placement(mut self, placement: BadgeIconPlacement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Render just the label and optional icon inside a look's own frame.
    pub fn into_content(self) -> impl IntoElement {
        BadgeContent(self)
    }

    /// Draw from `styled` (a look's binding, variant or size) instead of the SDK alone.
    pub fn styled(mut self, styled: StyledBadge) -> Self {
        self.styled = styled;
        self
    }
}

impl IntoElement for Badge {
    type Element = Div;

    fn into_element(self) -> Div {
        let resolved = self.styled.resolve();
        let root = resolved.root();
        let (typography, font_family, border) =
            (root.typography(12.0, 16.0), root.font_family_name(), root.painted("border"));
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(root.number("min_height")))
            .px(px(root.number("padding_x")))
            .py(px(root.number("padding_y")))
            .rounded(px(root.number("radius")))
            .bg(root.color("background"))
            .text_color(root.color("foreground"))
            .when(!font_family.is_empty(), |badge| badge.font_family(font_family))
            .font_weight(typography.weight)
            .text_size(px(typography.size))
            .line_height(px(typography.line_height))
            .when_some(border, |badge, border| badge.border(px(root.number("border_width"))).border_color(border))
            .child(self.into_content())
    }
}

// Keeping the outer Div lets callers refine the frame and inherited typography.
#[derive(IntoElement)]
struct BadgeContent(Badge);

impl RenderOnce for BadgeContent {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let Badge { label, icon, placement, styled } = self.0;
        let label = super::display_text(label.resolve(cx), window, cx);
        let Some(icon) = icon else {
            return label.into_any_element();
        };
        let direction = ReadingDirection::of(cx);
        let resolved = styled.binding.reading_direction(direction).resolve(&[], 1.);
        let root = resolved.root();
        let right = match placement {
            None => root.get(Prop::new("icon_position")) == Some(InlinePosition::Right),
            Some(BadgeIconPlacement::Start) => direction == LayoutDirection::RightToLeft,
            Some(BadgeIconPlacement::End) => direction == LayoutDirection::LeftToRight,
        };
        div()
            .flex()
            .items_center()
            .gap(px(root.number("gap")))
            .when(right, |row| row.flex_row_reverse())
            .child(div().debug_selector(|| "badge-icon".into()).child(render_icon_source(
                &icon,
                root.color("foreground"),
                root.number("icon_size"),
            )))
            .child(div().debug_selector(|| "badge-label".into()).child(label))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_badge_is_an_outlined_pill_with_label_text() {
        let resolved = StyledBadge::sdk().resolve();
        let look = resolved.root();
        assert_eq!(look.number("radius"), 999.0);
        assert!(
            look.painted("border").is_some_and(|border| border.a > 0.0),
            "an edge sets it apart from a subtle surface"
        );
        assert_eq!(look.number("min_height"), look.typography(12.0, 16.0).line_height + 2.0 * look.number("padding_y"));
        assert!(look.color("background").a > 0.0 && look.color("foreground").a > 0.0);
    }
}
