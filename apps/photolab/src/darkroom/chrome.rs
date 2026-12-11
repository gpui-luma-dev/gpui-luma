//! The Darkroom's look and its local controls.
//!
//! The look is Radix sky on neutral gray, dark, with the wireframes' monospace type, so every Radix
//! control in the studio draws in it. The wireframes' other hues (amber, green, red, purple) are Radix
//! scales too: [`hue_look`] gives a control one of them as its accent, and [`Palette`] reads them for
//! painted marks.
//!
//! The local controls dress Radix ones after the wireframes rather than redraw them: [`tag`] is a
//! [`Badge`], [`glass`] and [`photo_frame`] are [`Card`]s, [`dot_toggle`] is a toggle that names its
//! state, and [`numbered_item`] and [`grid_template`] are templates for a radio group.
use std::sync::Arc;

use gpui::{App, Bounds, Div, Entity, Hsla, IntoElement, Pixels, Window, canvas, div, fill, point, prelude::*, px, size};
use xgpui_luma::controls::button::ButtonContentContext;
use xgpui_luma::controls::control_group::{
    ControlGroupItemHandlerExt, ControlGroupItemLike, ControlGroupItemRenderModel, ControlGroupItemTemplate,
    ControlGroupTemplate, make_control_group_item_template,
};
use xgpui_luma::controls::toggle::ToggleData;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma::theme::{FontFamilyToken, ThemeMode};
use xgpui_luma_look_radix::{self as radix, Accent, Badge, BadgeSize, ButtonSize, Card, CardSize, Gray, Look, ScaleFamily};

use crate::viewport::Viewport;

/// The wireframes' type: monospace for the chrome and readouts, sans for titles and labels.
pub(super) const MONO: &str = "Menlo";
pub(super) const SANS: &str = "System UI";

/// The Darkroom's own look: Radix sky on neutral gray, dark, in the wireframes' monospace.
pub(crate) fn darkroom_look() -> Arc<Look> {
    Arc::new(hue_look(Accent::Sky))
}

/// The Darkroom's look with another Radix accent, for a control in one of the wireframes' fixed hues.
pub(super) fn hue_look(accent: Accent) -> Look {
    let look = Look::built_in();
    look.set_palettes(accent, Gray::Gray);
    look.set_mode(ThemeMode::Dark);
    let mut fonts = look.typography().font;
    fonts.sans = FontFamilyToken { family: MONO.into() };
    look.set_fonts(fonts);
    look
}

/// The wireframes' colors, all from Radix scales: the look's gray and accent, and the fixed hues.
#[derive(Clone, Copy)]
pub(super) struct Palette {
    /// Deepest: the workspace and the glass over the photo.
    pub void: Hsla,
    /// Docked panels.
    pub panel: Hsla,
    /// Readout pills and tiles.
    pub surface: Hsla,
    pub hairline: Hsla,
    /// Pad outlines.
    pub wire: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub dim: Hsla,
    pub accent: Hsla,
    /// The key light and the color vector.
    pub amber: Hsla,
    /// A ready file, the right-click hint, an active node.
    pub green: Hsla,
    /// A bypassed node.
    pub red: Hsla,
    mode: ThemeMode,
}

impl Palette {
    pub fn new(look: &Look) -> Self {
        let gray = |step| look.resolve_step(ScaleFamily::Gray, step).hsla();
        let mode = look.mode();
        Self {
            void: gray(1),
            panel: gray(2),
            surface: gray(3),
            hairline: gray(4),
            wire: gray(6),
            text: gray(12),
            muted: gray(11),
            dim: gray(9),
            accent: look.resolve_step(ScaleFamily::Color, 11).hsla(),
            amber: scale(mode, "amber", 11),
            green: scale(mode, "green", 11),
            red: scale(mode, "red", 11),
            mode,
        }
    }

    /// Step `step` (1 to 12) of the named Radix scale, in the look's mode.
    pub fn scale(&self, family: &str, step: usize) -> Hsla {
        scale(self.mode, family, step)
    }
}

fn scale(mode: ThemeMode, family: &str, step: usize) -> Hsla {
    radix::color_families(mode)
        .iter()
        .find(|scale| scale.family == family)
        .and_then(|scale| scale.steps.get(step.wrapping_sub(1)))
        .map_or_else(gpui::transparent_black, |value| radix::parse_color(value))
}

/// A static tag: a Radix badge at the wireframes' 10 px.
pub(super) fn tag(badge: Badge) -> Div {
    badge.size(BadgeSize::One).into_element().text_size(px(10.0)).line_height(px(14.0))
}

/// The wireframes' floating glass: a Radix card, its own edge over a mostly opaque void. The caller
/// pads the content, which is often wider than tall.
pub(super) fn glass(look: &Look, radius: f32) -> Card {
    let fill = Palette::new(look).void.opacity(0.85);
    Card::new(look).size(CardSize::One).style_override(move |style| {
        style.background = Some(fill);
        style.radius = radius;
        style.padding = 0.0;
    })
}

/// The photo in its frame, a Radix card ready for overlays; the caller places it. The 1 px padding
/// keeps the card's inset edge clear of the photo.
pub(super) fn photo_frame(look: &Look, viewport: &Entity<Viewport>, blueprint: bool) -> Div {
    let accent = Palette::new(look).accent;
    let frame = Card::new(look)
        .size(CardSize::Three)
        .style_override(|style| {
            style.background = Some(gpui::black());
            style.padding = 1.0;
        })
        .child(viewport.clone())
        .into_element()
        .debug_selector(|| "photolab-darkroom-frame".into())
        .size_full()
        .overflow_hidden();
    outlined(frame, blueprint, accent)
}

/// A Radix toggle that names its state with a colored dot and a word for each state. Add the callbacks
/// and spawn it.
pub(super) fn dot_toggle(
    id: &'static str,
    look: &Look,
    on: (&'static str, Hsla),
    off: (&'static str, Hsla),
) -> radix::Toggle {
    radix::Toggle::new(id).look(look).size(ButtonSize::One).content(
        move |content: &ButtonContentContext<ToggleData>, _| {
            let (text, color) = if content.data.selected { on } else { off };
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_none().size(px(6.0)).rounded_full().bg(color))
                .child(text)
        },
    )
}

/// A radio group's item as a number in the accent before its label, in the wireframes' 11 px mono:
/// the concept switcher's segments. The chosen label is in the text color, the others in gray.
pub(super) fn numbered_item<T: ControlGroupItemLike + 'static>(palette: Palette) -> ControlGroupItemTemplate<T> {
    make_control_group_item_template(move |model: &ControlGroupItemRenderModel<'_, T>, _: &mut Window, _: &mut App| {
        div()
            .flex()
            .gap(px(6.0))
            .font_family(MONO)
            .text_size(px(11.0))
            .line_height(px(16.0))
            .child(div().text_color(palette.accent).child(format!("{:02}", model.index + 1)))
            .child(
                div()
                    .text_color(if model.selected { palette.text } else { palette.dim })
                    .child(model.item.label().clone()),
            )
    })
}

/// A radio group laid out `columns` across, each item drawn whole by the group's item template.
pub(super) fn grid_template<T: ControlGroupItemLike + 'static>(columns: u16) -> ControlGroupTemplate<T> {
    Arc::new(move |model, handlers, window, cx| {
        let items = model.items.iter().zip(handlers.into_item_handlers()).map(|(item, handlers)| {
            div()
                .id(format!("{}-{}", model.id, item.item.id()))
                .when(item.enabled, |item| item.cursor_pointer())
                .children(model.item_template.map(|template| template(item, window, cx)))
                .control_group_item_handlers(handlers)
        });
        div().id(model.id.clone()).grid().grid_cols(columns).gap(px(6.0)).children(items)
    })
}

/// A region's outline while the blueprint annotations are on.
pub(super) fn outlined(region: Div, blueprint: bool, accent: Hsla) -> Div {
    if blueprint {
        region.border_1().border_dashed().border_color(accent.opacity(0.55))
    } else {
        region
    }
}

/// The blueprint grid behind the workspace: a fine 20 px grid, and a tinted 100 px one over it.
pub(super) fn blueprint_grid(fine: Hsla, coarse: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            for (step, color) in [(20.0, fine), (100.0, coarse)] {
                let mut x = 0.0;
                while px(x) < bounds.size.width {
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.origin.x + px(x), bounds.origin.y), size(px(1.0), bounds.size.height)),
                        color,
                    ));
                    x += step;
                }
                let mut y = 0.0;
                while px(y) < bounds.size.height {
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.origin.x, bounds.origin.y + px(y)), size(bounds.size.width, px(1.0))),
                        color,
                    ));
                    y += step;
                }
            }
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_and_its_hues_draw_in_the_wireframes_type_and_radix_colors() {
        let look = darkroom_look();
        assert_eq!(look.mode(), ThemeMode::Dark);
        assert_eq!(look.typography().font.sans.family, MONO, "Radix controls draw in the mono font");
        let palette = Palette::new(&look);
        assert_eq!(palette.accent, scale(ThemeMode::Dark, "sky", 11), "the accent is Radix sky");
        let amber = hue_look(Accent::Amber);
        assert_eq!(Palette::new(&amber).accent, palette.amber, "a hue look's accent is the palette's hue");
        for color in [palette.amber, palette.green, palette.red, palette.scale("slate", 9)] {
            assert!(color.a > 0.0, "every named scale resolves: {color:?}");
        }
        assert_eq!(palette.scale("no-such-scale", 9), gpui::transparent_black());
        assert_eq!(palette.scale("amber", 0), gpui::transparent_black(), "steps count from 1");
    }
}
