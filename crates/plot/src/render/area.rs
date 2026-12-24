use gpui::{PathBuilder, Pixels, Point, Window, point};
use crate::{plots::Interpolation, presentation::AreaPresentation};
use super::{
    geometry::AreaGeometry,
    line::{append_boundary, paint_line},
    outline::OutlineSink,
};

pub(super) fn paint_area(
    area: &AreaGeometry,
    style: AreaPresentation,
    hovered: Option<Point<Pixels>>,
    window: &mut Window,
) {
    for run in &area.boundary.runs {
        if let Some(path) = filled_path(run, area.baseline, area.boundary.interpolation) {
            window.paint_path(path, style.fill);
        }
    }
    if let Some(outline) = style.outline {
        paint_line(&area.boundary.runs, outline, area.boundary.interpolation, hovered, window);
    }
}

fn filled_path(run: &[Point<Pixels>], baseline: Pixels, interpolation: Interpolation) -> Option<gpui::Path> {
    let mut path = PathBuilder::fill();
    area_outline(&mut path, run, baseline, interpolation)?;
    path.build().ok()
}

fn area_outline(
    path: &mut impl OutlineSink,
    run: &[Point<Pixels>],
    baseline: Pixels,
    interpolation: Interpolation,
) -> Option<()> {
    let [first, .., last] = run else { return None };
    append_boundary(path, run, interpolation);
    path.line_to(point(last.x, baseline));
    path.line_to(point(first.x, baseline));
    path.close();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::outline::RecordedOutline;
    use gpui::px;

    #[test]
    fn positive_negative_and_curved_regions_close_at_the_baseline() {
        for interpolation in [Interpolation::Linear, Interpolation::Monotone] {
            for y in [-10.0, 10.0] {
                let run = [point(px(0.0), px(y)), point(px(10.0), px(y * 0.5)), point(px(30.0), px(y))];
                assert!(filled_path(&run, px(0.0), interpolation).is_some());
                let mut outline = RecordedOutline::default();
                area_outline(&mut outline, &run, px(0.0), interpolation).expect("filled area");
                for corner in [(0.0, y), (30.0, y), (30.0, 0.0), (0.0, 0.0)] {
                    assert!(outline.points().any(|p| p == corner), "missing corner {corner:?}");
                }
                assert_eq!(outline.winding(point(px(15.0), px(y * 0.25))).abs(), 1);
                assert_eq!(outline.winding(point(px(15.0), px(y * -0.25))), 0);
            }
        }
        assert!(filled_path(&[], px(0.0), Interpolation::Linear).is_none());
        assert!(filled_path(&[point(px(0.0), px(2.0))], px(0.0), Interpolation::Linear).is_none());
    }
}
