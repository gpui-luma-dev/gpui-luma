//! A passive image with a localized initials or icon fallback.

use crate::controls::button::ControlIcon;
use crate::infra::label::UiText;
use crate::style::{PartRead, StyleBinding};
use gpui::{
    App, Div, ElementId, FontWeight, Hsla, ImageSource, IntoElement, RenderOnce, SharedString, Stateful, div,
    prelude::*, px,
};
use unicode_segmentation::UnicodeSegmentation;

/// The avatar's `.lss` values for one binding (the `avatar` control, with the look's variant and size).
#[derive(Clone)]
pub struct StyledAvatar {
    binding: StyleBinding,
}

impl StyledAvatar {
    pub fn new(binding: StyleBinding) -> Self {
        Self { binding }
    }

    /// The SDK alone.
    pub fn sdk() -> Self {
        Self::new(StyleBinding::sdk("avatar"))
    }

    /// The avatar's style for the binding's attributes and states (#433): the avatar draws from its root.
    pub fn resolve(&self) -> std::sync::Arc<crate::style::lss::Resolved> {
        self.binding.resolve(&[], 1.0)
    }
}

/// Resolved Avatar geometry, typography, and colors in logical pixels.
#[derive(Clone, Debug)]
pub struct AvatarStyle {
    pub diameter: f32,
    pub radius: f32,
    pub icon_size: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: FontWeight,
    pub font_family: SharedString,
    pub background: Hsla,
    pub foreground: Hsla,
}

impl AvatarStyle {
    fn from_lss(styled: &StyledAvatar, two_letters: bool) -> Self {
        let resolved = styled.resolve();
        let root = resolved.root();
        let diameter = root.number("height");
        let font_size = if two_letters {
            root.number("two_letter_font_size")
        } else {
            root.typography(16., 16.).size
        };
        Self {
            diameter,
            radius: root.number("radius").min(diameter / 2.),
            icon_size: root.number("icon_size"),
            font_size,
            line_height: font_size,
            font_weight: root.font_weight(),
            font_family: root.font_family_name(),
            background: root.color("background"),
            foreground: root.color("foreground"),
        }
    }
}

#[derive(Clone)]
enum Fallback<T> {
    Text(T),
    Icon(ControlIcon),
}

fn initials(text: &str) -> SharedString {
    text.trim().to_uppercase().graphemes(true).take(2).collect::<String>().into()
}

fn two_letters(text: &str) -> bool {
    text.graphemes(true).nth(1).is_some()
}

/// A centered image or fallback. Without an accessible name the avatar is decorative.
#[derive(Clone, IntoElement)]
pub struct Avatar {
    id: ElementId,
    image: Option<ImageSource>,
    fallback: Fallback<UiText>,
    aria_label: Option<UiText>,
    styled: StyledAvatar,
}

impl Avatar {
    /// Supply literal or localized initials. The first two graphemes after uppercasing are shown.
    #[track_caller]
    pub fn new(text: impl Into<UiText>) -> Self {
        Self {
            id: std::panic::Location::caller().into(),
            image: None,
            fallback: Fallback::Text(text.into()),
            aria_label: None,
            styled: StyledAvatar::sdk(),
        }
    }

    /// Override the call-site ID for siblings built in a loop.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// Name the image for assistive technology, including while showing a fallback.
    pub fn aria_label(mut self, name: impl Into<UiText>) -> Self {
        self.aria_label = Some(name.into());
        self
    }

    /// Crop the image to cover the avatar. Its fallback is shown during loading and on failure.
    pub fn image(mut self, image: impl Into<ImageSource>) -> Self {
        self.image = Some(image.into());
        self
    }

    /// Use an icon in place of initials.
    pub fn icon(mut self, icon: impl Into<ControlIcon>) -> Self {
        self.fallback = Fallback::Icon(icon.into());
        self
    }

    /// Draw from a look's binding, variant or size.
    pub fn styled(mut self, styled: StyledAvatar) -> Self {
        self.styled = styled;
        self
    }

    /// Inspect a look's style outside rendering. Localized text uses the single-letter
    /// size until it resolves against the app.
    pub fn preview_style(&self, styled: &StyledAvatar) -> AvatarStyle {
        let pair = matches!(&self.fallback, Fallback::Text(text) if text.literal().is_some_and(|text| two_letters(&initials(text))));
        AvatarStyle::from_lss(styled, pair)
    }

    /// Render with look-specific refinements applied after the localized font size is known.
    pub fn render_with_style(self, cx: &App, customize: impl FnOnce(&mut AvatarStyle)) -> Stateful<Div> {
        let fallback = match self.fallback {
            Fallback::Text(text) => Fallback::Text(initials(&text.resolve(cx))),
            Fallback::Icon(icon) => Fallback::Icon(icon),
        };
        let pair = matches!(&fallback, Fallback::Text(text) if two_letters(text));
        let mut style = AvatarStyle::from_lss(&self.styled, pair);
        customize(&mut style);
        let name = self.aria_label.map(|name| name.resolve(cx)).filter(|name| !name.trim().is_empty());
        let frame = div()
            .id(self.id)
            .size(px(style.diameter))
            .flex_none()
            .rounded(px(style.radius))
            .overflow_hidden()
            .when_some(name, |frame, name| frame.role(gpui::Role::Image).aria_label(name));
        let Some(source) = self.image else {
            return frame.child(fallback.element(&style));
        };
        // GPUI needs a stateful image to track its loading delay.
        let loading = fallback.clone();
        let loading_style = style.clone();
        frame.child(
            gpui::img(source)
                .id("avatar-image")
                .size_full()
                .rounded(px(style.radius))
                .object_fit(gpui::ObjectFit::Cover)
                .with_loading(move || {
                    loading.element(&loading_style).debug_selector(|| "avatar-image-loading".into()).into_any_element()
                })
                .with_fallback(move || {
                    fallback.element(&style).debug_selector(|| "avatar-image-unavailable".into()).into_any_element()
                }),
        )
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut gpui::Window, cx: &mut App) -> impl IntoElement {
        self.render_with_style(cx, |_| {})
    }
}

impl Fallback<SharedString> {
    fn element(&self, style: &AvatarStyle) -> Div {
        let foreground = style.foreground;
        let content = match self {
            Fallback::Text(text) => div().child(text.clone()).into_any_element(),
            Fallback::Icon(ControlIcon::SvgPath(path)) => {
                gpui::svg().path(path.clone()).size(px(style.icon_size)).text_color(foreground).into_any_element()
            }
            Fallback::Icon(ControlIcon::Lucide(icon)) => {
                crate::infra::icon::lucide_icon(*icon, foreground, style.icon_size)
            }
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(style.background)
            .rounded(px(style.radius))
            .text_color(foreground)
            .when(!style.font_family.is_empty(), |element| element.font_family(style.font_family.clone()))
            .font_weight(style.font_weight)
            .text_size(px(style.font_size))
            .line_height(px(style.line_height))
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_and_their_font_size() {
        let styled = StyledAvatar::sdk();
        let look = styled.resolve();
        for (source, expected, pair) in [
            ("  jg  ", "JG", true),
            ("quinn", "QU", true),
            ("éø", "ÉØ", true),
            ("q", "Q", false),
            ("  ", "", false),
            ("ßa", "SS", true),
            ("e\u{301}", "E\u{301}", false),
            ("مُحمد", "مُح", true),
            ("👩🏽‍💻", "👩🏽‍💻", false),
            ("🇨🇦ab", "🇨🇦A", true),
        ] {
            let text = initials(source);
            assert_eq!(text, expected);
            assert_eq!(two_letters(&text), pair);
            let size = if pair {
                look.root().number("two_letter_font_size")
            } else {
                look.root().typography(16., 16.).size
            };
            assert_eq!(Avatar::new(source).preview_style(&styled).font_size, size);
        }
    }

    #[test]
    fn sdk_avatar_is_a_filled_circle() {
        let look = StyledAvatar::sdk().resolve();
        assert!(
            look.root().number("height") > 0.0 && look.root().number("radius") >= look.root().number("height") / 2.0
        );
        assert!(look.root().color("background").a > 0.0 && look.root().typography(16.0, 16.0).size > 0.0);
        // An icon fallback reads as the same size as the letters, not larger (#397).
        assert!(
            look.root().number("icon_size") > look.root().typography(16.0, 16.0).size
                && look.root().number("icon_size") <= look.root().typography(16.0, 16.0).size * 1.5,
            "{look:?}"
        );
    }
}

#[cfg(all(test, feature = "test-support"))]
mod element_tests {
    use gpui::{Context, Render, TestAppContext, Window, div};

    use super::*;

    struct Harness(Avatar);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .items_start()
                .child(div().flex_none().debug_selector(|| "avatar".into()).child(self.0.clone()))
        }
    }

    #[test]
    fn accessible_name_follows_the_locale_across_image_and_fallback_states() {
        use gpui::{Element, Role, accesskit::Node};
        struct Arabic(bool);
        impl gpui::Global for Arabic {}
        let app = TestAppContext::single();
        let avatar = Avatar::new(UiText::localized(|cx| if cx.global::<Arabic>().0 { "مُح" } else { "MH" }.into()))
            .aria_label(UiText::localized(|cx| {
                if cx.global::<Arabic>().0 {
                    "محمد حسن"
                } else {
                    "Mohamed Hassan"
                }
                .into()
            }));
        app.update(|cx| {
            for (arabic, expected) in [(false, "Mohamed Hassan"), (true, "محمد حسن")] {
                cx.set_global(Arabic(arabic));
                for item in [
                    avatar.clone(),
                    avatar.clone().image("profile.jpg"),
                    avatar.clone().icon(lucide_svg_static::Icon::User),
                ] {
                    let root = item.render_with_style(cx, |_| {});
                    assert_eq!(Element::id(&root), Some(avatar.id.clone()));
                    assert_eq!(root.a11y_role(), Some(Role::Image));
                    let mut node = Node::new(Role::Image);
                    root.write_a11y_info(&mut node);
                    assert_eq!(node.label(), Some(expected));
                }
            }
            for decorative in [Avatar::new("MH"), Avatar::new("MH").aria_label(" ")] {
                assert_eq!(decorative.render_with_style(cx, |_| {}).a11y_role(), None);
            }
        });
    }

    /// The SDK avatar draws a circle the `.lss` diameter wide, filled with its background (#397).
    #[test]
    fn draws_a_filled_circle_of_its_diameter() {
        let look = StyledAvatar::sdk().resolve();
        let mut app = TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| Harness(Avatar::new("JG")));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("avatar").expect("the avatar is drawn");
        assert_eq!(
            (bounds.size.width, bounds.size.height),
            (gpui::px(look.root().number("height")), gpui::px(look.root().number("height")))
        );
        let radius = look.root().number("radius").min(look.root().number("height") / 2.);
        let round_fill = cx.update(|window, _| {
            let scale = window.scale_factor();
            window.painted_quads().iter().any(|quad| {
                quad.background == gpui::Background::from(look.root().color("background"))
                    && (quad.corner_radii.top_left.0 - radius * scale).abs() < 0.5
                    && (quad.corner_radii.bottom_right.0 - radius * scale).abs() < 0.5
            })
        });
        assert!(round_fill, "its fill is painted round, not clipped to a square");
    }
}
