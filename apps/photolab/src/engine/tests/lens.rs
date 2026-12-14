//! Lens correction.
use super::*;

/// A strong warp with a different radial term per plane (so also lateral chromatic aberration).
fn test_warp() -> WarpRectilinear {
    WarpRectilinear {
        planes: [
            [0.975, 0.020, -0.050, 0.0, 0.0, 0.0],
            [0.980, 0.020, -0.050, 0.0, 0.0, 0.0],
            [0.985, 0.020, -0.050, 0.0, 0.0, 0.0],
        ],
        center: [0.5, 0.5],
    }
}

fn warped_frame() -> RawFrame {
    let mut frame = frame(136, 136, |x, y, color| scene(x, y, color));
    frame.lens = LensCorrection { warp: Some(test_warp()), skipped: Vec::new() };
    frame
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn lens_correction_reads_each_plane_from_its_warped_position() {
    let mut develop = Develop::new().unwrap();
    let frame = warped_frame();
    develop.load(&frame).unwrap();
    assert!(develop.has_lens_correction());
    let (width, height, camera) = readback(&develop);
    let adjust = Adjustments::as_shot(develop.as_shot_white());
    let view = View { viewport: [width, height], center: [64.0, 64.0], zoom: 1.0, adjust, overlay: None };
    let shown = draw(&develop, &view);
    // The CPU statement: warp each plane's position, read that texel, run the same color chain.
    let m = color::mul(
        color::working_to_display(),
        color::camera_to_working(frame.calibration.daylight.matrix, frame.neutral).unwrap(),
    );
    let warp = test_warp();
    let active = [frame.active[2], frame.active[3]];
    let (mut off_by_a_texel, mut changed) = (0, 0);
    for y in 0..height {
        for x in 0..width {
            let mut cam = [0.0; 3];
            for plane in 0..3 {
                let at = [f64::from(x) + 0.5 + 4.0, f64::from(y) + 0.5 + 4.0];
                let source = warp.source(plane, at, active);
                let (sx, sy) = (
                    (source[0] - 4.0).floor().clamp(0.0, 127.0) as u32,
                    (source[1] - 4.0).floor().clamp(0.0, 127.0) as u32,
                );
                cam[plane] = f64::from(camera[(sy * width + sx) as usize][plane]);
            }
            let linear = tone_color(color::mul_vec(m, cam));
            let own = camera[(y * width + x) as usize];
            let unwarped = tone_color(color::mul_vec(m, own.map(f64::from)));
            let actual = shown[(y * width + x) as usize];
            for i in 0..3 {
                let expected = linear[i];
                // A source position within float noise of a texel edge may pick the neighbor.
                if (f64::from(actual[i]) - expected).abs() > 4e-3 {
                    off_by_a_texel += 1;
                    assert!(
                        (f64::from(actual[i]) - expected).abs() < 0.08,
                        "({x},{y}) channel {i}: {} != {expected}",
                        actual[i]
                    );
                }
                if (expected - unwarped[i]).abs() > 4e-3 {
                    changed += 1;
                }
            }
        }
    }
    assert!(off_by_a_texel < 3 * 128 * 128 / 100, "{off_by_a_texel} channel values differ from the CPU warp");
    assert!(changed > 3 * 128 * 128 / 10, "the warp should visibly move content, only {changed} values changed");
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn lens_correction_off_is_the_uncorrected_image() {
    let mut develop = Develop::new().unwrap();
    develop.load(&warped_frame()).unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let view = |adjust| View { viewport: [128, 128], center: [64.0, 64.0], zoom: 1.0, adjust, overlay: None };
    let off = draw(&develop, &view(Adjustments { lens_correction: false, ..shot }));
    let on = draw(&develop, &view(shot));
    // The same file without the opcode, drawn with correction on, is the reference for "off".
    let mut plain = frame(136, 136, |x, y, color| scene(x, y, color));
    plain.lens = LensCorrection::default();
    develop.load(&plain).unwrap();
    assert!(!develop.has_lens_correction());
    let reference = draw(&develop, &view(Adjustments::as_shot(develop.as_shot_white())));
    assert_eq!(off, reference, "correction off must equal an image with no correction at all");
    assert_ne!(on, off, "correction on must change the image");
    // The centre barely moves, the corners move most.
    let moved = |x: usize, y: usize| (on[y * 128 + x][1] - off[y * 128 + x][1]).abs();
    assert!(moved(64, 64) < 4e-3, "{}", moved(64, 64));
}

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn the_histogram_follows_the_lens_correction() {
    let mut develop = Develop::new().unwrap();
    develop.load(&warped_frame()).unwrap();
    let shot = Adjustments::as_shot(develop.as_shot_white());
    let on = histogram(&develop, shot);
    let off = histogram(&develop, Adjustments { lens_correction: false, ..shot });
    assert_eq!(on.total(), off.total());
    assert_ne!(on, off, "the counted pixels change with the correction, as the viewport's do");
}
