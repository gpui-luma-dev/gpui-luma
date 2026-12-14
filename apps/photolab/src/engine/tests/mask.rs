//! Color targets on the GPU: a target picked by probing one patch edits that patch alone, its overlay
//! dims the rest, and its strength scales its edits.
use super::{NEUTRAL, draw, frame};
use crate::engine::{
    adjust::Adjustments,
    gpu::{Develop, Overlay, View},
    grading::Tint,
    mask::{ColorTarget, KeyLight, hue_distance},
};

/// Camera RGB: a red patch on the left, a blue one on the right.
const RED: [f32; 3] = [0.25, 0.08, 0.04];
const BLUE: [f32; 3] = [0.03, 0.12, 0.2];
/// Where each patch is shown in the 48x16 view, and where it is in the result.
const RED_PIXEL: usize = 8 * 48 + 8;
const BLUE_PIXEL: usize = 8 * 48 + 40;
const RED_POSITION: [f32; 2] = [12.0, 12.0];
const BLUE_POSITION: [f32; 2] = [44.0, 12.0];

fn luma(rgb: [f32; 3]) -> f32 {
    0.229 * rgb[0] + 0.692 * rgb[1] + 0.079 * rgb[2]
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn a_probed_target_edits_its_patch_alone_and_its_overlay_dims_the_rest() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(64, 32, |x, _, color| if x < 32 { RED } else { BLUE }[color as usize])).unwrap();
    let base = Adjustments::as_shot(develop.as_shot_white());
    let probe = |position| develop.start_probe(base, position, 1.0).unwrap().wait().unwrap();
    let (red, blue) = (probe(RED_POSITION), probe(BLUE_POSITION));
    assert!(hue_distance(red.hue, blue.hue) > 90.0, "the patches are far apart in hue: {red:?}, {blue:?}");
    assert!(red.chroma > 0.05 && (0.0..1.0).contains(&red.lightness), "{red:?}");

    let shown = |targets, overlay: Option<Overlay>| {
        let adjust = Adjustments { targets, ..base };
        draw(&develop, &View { viewport: [48, 16], center: [28.0, 12.0], zoom: 1.0, adjust, overlay })
    };
    let before = shown([None; 4], None);
    let brighter = ColorTarget { exposure: 1.0, ..ColorTarget::new(red.hue) };
    let after = shown([Some(brighter), None, None, None], None);
    assert!(
        luma(after[RED_PIXEL]) > 1.3 * luma(before[RED_PIXEL]),
        "{:?} -> {:?}",
        before[RED_PIXEL],
        after[RED_PIXEL]
    );
    assert_eq!(after[BLUE_PIXEL], before[BLUE_PIXEL], "the blue patch is outside the target");

    // So are its dehaze and its colour grade: a blue tint on the red patch alone.
    let tinted = shown(
        [
            Some(ColorTarget {
                grade: Tint { hue: 240.0, saturation: 1.0, luminance: 0.0 },
                ..ColorTarget::new(red.hue)
            }),
            None,
            None,
            None,
        ],
        None,
    );
    assert!(
        tinted[RED_PIXEL][2] > before[RED_PIXEL][2] + 0.05,
        "{:?} -> {:?}",
        before[RED_PIXEL],
        tinted[RED_PIXEL]
    );
    assert_eq!(tinted[BLUE_PIXEL], before[BLUE_PIXEL]);
    let hazier = shown([Some(ColorTarget { dehaze: -1.0, ..ColorTarget::new(red.hue) }), None, None, None], None);
    assert_ne!(hazier[RED_PIXEL], before[RED_PIXEL]);
    assert_eq!(hazier[BLUE_PIXEL], before[BLUE_PIXEL]);

    // Its white balance is its own: warmer on the red patch alone.
    let warmer =
        shown([Some(ColorTarget { temperature: 2500.0, ..ColorTarget::new(red.hue) }), None, None, None], None);
    // The red is clipped, so warming shows as a turn toward orange.
    assert!(
        warmer[RED_PIXEL][1] > 1.2 * before[RED_PIXEL][1],
        "{:?} -> {:?}",
        before[RED_PIXEL],
        warmer[RED_PIXEL]
    );
    assert_eq!(warmer[BLUE_PIXEL], before[BLUE_PIXEL]);

    let none = shown([Some(ColorTarget { strength: 0.0, ..brighter }), None, None, None], None);
    assert_eq!(none[RED_PIXEL], before[RED_PIXEL], "at no strength a target changes nothing");

    // The outline marks the mask's edge, where the patches meet, and leaves the rest as drawn.
    let picked = [Some(ColorTarget::new(red.hue)), None, None, None];
    let outlined = shown(picked, Some(Overlay { slot: 0, xray: false }));
    assert_eq!((outlined[RED_PIXEL], outlined[BLUE_PIXEL]), (before[RED_PIXEL], before[BLUE_PIXEL]));
    let edge = (20..28).map(|x| 8 * 48 + x).filter(|&i| outlined[i] != before[i]).count();
    assert!(edge >= 1, "the edge between the patches is outlined");

    // The X-ray also dims what lies outside the mask to gray.
    let overlaid = shown(picked, Some(Overlay { slot: 0, xray: true }));
    assert_eq!(overlaid[RED_PIXEL], before[RED_PIXEL]);
    let [r, g, b] = overlaid[BLUE_PIXEL];
    assert!((r - g).abs() < 1e-3 && (g - b).abs() < 1e-3, "outside is gray: {:?}", overlaid[BLUE_PIXEL]);
    assert!(g < 0.3 * luma(before[BLUE_PIXEL]) + 1e-3, "and dim: {:?}", overlaid[BLUE_PIXEL]);
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_key_light_edits_within_its_circle_and_its_vignette_moves_the_rest() {
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(96, 64, |_, _, color| NEUTRAL[color as usize] * 0.2)).unwrap();
    // Over the developed frame's left half; sample inside it.
    let shown = |key_light: KeyLight| {
        let adjust = Adjustments { key_light, ..Adjustments::as_shot(develop.as_shot_white()) };
        let view = View { viewport: [96, 64], center: [48.0, 32.0], zoom: 1.0, adjust, overlay: None };
        let pixels = draw(&develop, &view);
        let green = |x: usize, y: usize| pixels[y * 96 + x][1];
        (green(22, 30), green(80, 30))
    };
    let left = KeyLight { center: [0.25, 0.5], radius: 0.3, ..KeyLight::default() };
    let (inside, outside) = shown(left);
    assert!((inside - outside).abs() < 0.01, "a neutral key light changes nothing: {inside} {outside}");
    let (lit, unlit) = shown(KeyLight { exposure: 1.0, ..left });
    assert!(lit > inside * 1.3, "within the circle it is brighter: {lit} vs {inside}");
    assert_eq!(unlit, outside, "outside it, nothing changes");
    let (kept, darker) = shown(KeyLight { vignette: -1.0, ..left });
    assert_eq!(kept, inside, "the vignette leaves the circle's middle");
    assert!(darker < outside * 0.5, "and darkens what lies outside: {darker} vs {outside}");
}
