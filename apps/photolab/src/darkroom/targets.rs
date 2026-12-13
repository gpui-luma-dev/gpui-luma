//! The Darkroom's color targets: chips that choose what the tone scrubbers edit (the full frame or one
//! target), and the scrubbers of the chosen target's mask. The targets themselves live in the photo's
//! adjustments; see `engine::mask`.
use gpui::{App, Entity, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};
use xgpui_luma::controls::control_group::{
    ControlGroupItemLike, ControlGroupItemRenderModel, ControlGroupItemTemplate, make_control_group_item_template,
};
use xgpui_luma::controls::radio_group::RadioGroupItem;

use super::chrome::Palette;
use super::scrubber::{ScrubSpec, Scrubber};
use crate::engine::mask::{self, ColorTarget, MAX_TARGETS};
use crate::viewport::Viewport;

/// The full frame's chip.
pub(super) const FULL_FRAME: &str = "full";
/// Each slot's chip.
const CHIPS: [&str; MAX_TARGETS] = ["target-0", "target-1", "target-2", "target-3"];

/// The chip of a slot, or of the full frame.
pub(super) fn chip_id(slot: Option<usize>) -> &'static str {
    slot.and_then(|slot| CHIPS.get(slot).copied()).unwrap_or(FULL_FRAME)
}

/// The slot a chip stands for; `None` for the full frame.
pub(super) fn slot_of(id: &str) -> Option<usize> {
    CHIPS.iter().position(|chip| *chip == id)
}

/// The chips for the photo's targets: the full frame, then each slot that holds one.
pub(super) fn chips(targets: &[Option<ColorTarget>; MAX_TARGETS]) -> Vec<RadioGroupItem> {
    let full = RadioGroupItem::new(FULL_FRAME).label("Full Frame");
    let held = targets
        .iter()
        .enumerate()
        .filter_map(|(slot, target)| target.map(|target| RadioGroupItem::new(CHIPS[slot]).label(target.name())));
    std::iter::once(full).chain(held).collect()
}

/// A scrubber of the chosen target's mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gate {
    Tolerance,
    Feather,
}

impl Gate {
    pub(super) const ALL: [Gate; 2] = [Self::Tolerance, Self::Feather];

    pub(super) fn spec(self) -> ScrubSpec {
        match self {
            Self::Tolerance => ScrubSpec {
                id: "photolab-darkroom-tolerance",
                label: "TOL",
                range: mask::TOLERANCE_RANGE,
                step: 1.0,
                default: mask::DEFAULT_TOLERANCE,
                bipolar: false,
                format: |value| format!("±{value:.0}°"),
                scale: 1.0,
                precision: 0,
            },
            Self::Feather => ScrubSpec {
                id: "photolab-darkroom-feather",
                label: "FEATHER",
                range: (0.0, 1.0),
                step: 0.01,
                default: mask::DEFAULT_FEATHER,
                bipolar: false,
                format: |value| format!("{:.0}%", value * 100.0),
                scale: 100.0,
                precision: 0,
            },
        }
    }

    pub(super) fn get(self, target: &ColorTarget) -> f32 {
        match self {
            Self::Tolerance => target.tolerance,
            Self::Feather => target.feather,
        }
    }

    pub(super) fn set(self, target: &mut ColorTarget, value: f32) {
        match self {
            Self::Tolerance => target.tolerance = value,
            Self::Feather => target.feather = value,
        }
    }
}

/// The scrubber of a slot's strength, drawn on its chip.
pub(super) fn strength_spec(slot: usize) -> ScrubSpec {
    const IDS: [&str; MAX_TARGETS] = [
        "photolab-darkroom-strength-0",
        "photolab-darkroom-strength-1",
        "photolab-darkroom-strength-2",
        "photolab-darkroom-strength-3",
    ];
    ScrubSpec {
        id: IDS[slot.min(MAX_TARGETS - 1)],
        label: "",
        range: (0.0, 1.0),
        step: 0.01,
        default: 1.0,
        bipolar: false,
        format: |value| format!("{:.0}%", value * 100.0),
        scale: 100.0,
        precision: 0,
    }
}

/// A chip: the target's swatch and number over its name, then its strength, which scrubs. The full
/// frame's is always at full strength. Outlined in the accent when chosen.
pub(super) fn chip(
    palette: Palette,
    viewport: Entity<Viewport>,
    strengths: [Entity<Scrubber>; MAX_TARGETS],
) -> ControlGroupItemTemplate<RadioGroupItem> {
    make_control_group_item_template(
        move |model: &ControlGroupItemRenderModel<'_, RadioGroupItem>, _: &mut Window, cx: &mut App| {
            let id = model.item.id().clone();
            let slot = slot_of(&id);
            let target = slot.and_then(|slot| viewport.read(cx).adjustments().targets[slot]);
            let (swatch, number) = match (slot, target) {
                (Some(slot), Some(target)) => (palette.scale(target.scale(), 9), format!("#{}", slot + 1)),
                _ => (palette.dim, "Full".to_string()),
            };
            let name = target.map_or("Frame", ColorTarget::name);
            let edge = if model.selected {
                palette.amber
            } else if model.state.hovered {
                palette.wire
            } else {
                palette.hairline
            };
            let strength = match slot {
                Some(slot) => strengths[slot].clone().into_any_element(),
                None => {
                    div().h(px(22.0)).flex().items_center().text_color(palette.dim).child("100%").into_any_element()
                }
            };
            div()
                .debug_selector(move || format!("photolab-darkroom-chip-{id}"))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .p(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(edge)
                .bg(palette.void)
                .text_size(px(9.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(div().flex_none().size(px(6.0)).rounded_full().bg(swatch))
                        .child(div().text_color(palette.text).child(number)),
                )
                .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(palette.text).child(name))
                .child(strength)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_follow_the_held_slots_and_name_each_for_its_hue() {
        let mut targets = [None; MAX_TARGETS];
        targets[0] = Some(ColorTarget::new(29.0));
        targets[2] = Some(ColorTarget::new(264.0));
        let chips = chips(&targets);
        let shown: Vec<_> = chips.iter().map(|chip| (chip.id().to_string(), chip.label().to_string())).collect();
        assert_eq!(
            shown,
            [
                ("full".into(), "Full Frame".into()),
                ("target-0".into(), "Red".into()),
                ("target-2".into(), "Blue".into())
            ]
        );
        for slot in [None, Some(0), Some(3)] {
            assert_eq!(slot_of(chip_id(slot)), slot, "{slot:?} round-trips through its chip");
        }
    }
}
