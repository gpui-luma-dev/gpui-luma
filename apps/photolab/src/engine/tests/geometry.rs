//! Crop, rotation and flip.
use super::*;

#[test]
#[ignore = "requires a GPU, no GUI or window"]
fn a_turned_and_cropped_view_is_the_same_pixels_moved() {
    use crate::engine::geometry::Rect;
    // A gray that rises to the right and, faster, downward, so every corner differs.
    let mut develop = Develop::new().unwrap();
    develop.load(&frame(128, 64, |x, y, _| 0.05 + 0.002 * x as f32 + 0.008 * y as f32)).unwrap();
    let shot = develop.as_shot_white().unwrap();
    let render = |develop: &Develop, edit: &dyn Fn(&mut Adjustments), size: [u32; 2]| {
        let mut adjust = Adjustments::as_shot(Some(shot));
        edit(&mut adjust);
        let center = [size[0] as f32 / 2.0, size[1] as f32 / 2.0];
        draw(develop, &View { viewport: size, center, zoom: 1.0, adjust, overlay: None })
    };
    let plain = render(&develop, &|_| {}, [120, 56]);
    let at = |x: usize, y: usize| plain[y * 120 + x][0];
    let close = |a: f32, b: f32| assert!((a - b).abs() < 2e-3, "{a} != {b}");

    let turned = render(&develop, &|a| a.geometry.rotate_right(), [56, 120]);
    let mirrored = render(&develop, &|a| a.geometry.flip_horizontal(), [120, 56]);
    let upended = render(&develop, &|a| a.geometry.flip_vertical(), [120, 56]);
    let cropped = render(&develop, &|a| a.geometry.crop = Rect { x: 0.25, y: 0.5, w: 0.5, h: 0.5 }, [60, 28]);
    for (x, y) in [(8_usize, 8_usize), (100, 20), (40, 50)] {
        close(turned[x * 56 + (55 - y)][0], at(x, y));
        close(mirrored[y * 120 + (119 - x)][0], at(x, y));
        close(upended[(55 - y) * 120 + x][0], at(x, y));
    }
    close(cropped[0][0], at(30, 28));
    close(cropped[27 * 60 + 59][0], at(89, 55));

    // A straightened view has no empty corners, and its middle is still the middle.
    let mut adjust = Adjustments::as_shot(Some(shot));
    adjust.geometry.straighten = 12.0;
    let size = adjust.geometry.frame([120, 56]).size;
    assert!(size[0] < 120 && size[1] < 56, "{size:?}");
    let straightened = render(&develop, &|a| a.geometry.straighten = 12.0, size);
    for pixel in &straightened {
        assert!(pixel[0] > 0.02, "an empty corner: {pixel:?}");
    }
    let middle = straightened[(size[1] / 2 * size[0] + size[0] / 2) as usize][0];
    assert!((middle - at(60, 28)).abs() < 0.03, "{middle} != {}", at(60, 28));
}
