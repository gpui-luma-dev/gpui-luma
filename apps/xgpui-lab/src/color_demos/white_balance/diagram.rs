//! CIE 1931 plots adapted from xgpui color-lab/src/white_balance.rs.
use gpui::*;
use std::sync::LazyLock;
use xgpui_color::{
    ACES_AP0, ACES_AP1, WhitePoint,
    cct::{Cct, daylight_xy},
};
use super::super::chromaticity_model;

pub(super) const PLANCK: u32 = 0xffd166;
pub(super) const DAYLIGHT: u32 = 0x7dd3fc;
pub(super) const AP0: u32 = 0xf472b6;
pub(super) const AP1: u32 = 0xa78bfa;
pub(super) const SRGB: u32 = 0xa5b4c8;
const TICKS: [f64; 8] = [1500., 2000., 2500., 3200., 4000., 5500., 8500., 16000.];
/// The two views: the whole diagram, and a close-up of the loci.
pub(super) const OVERVIEW: View = View { x: (-0.02, 0.78), y: (-0.1, 1.025) };
pub(super) const CLOSE_UP: View = View { x: (0.225, 0.665), y: (0.195, 0.505) };

#[derive(Clone, Copy)]
pub(super) struct View {
    x: (f64, f64),
    y: (f64, f64),
}

pub(super) const BACKGROUND: u32 = 0x0b1220;
static SPECTRUM: LazyLock<Vec<[f64; 2]>> = LazyLock::new(chromaticity_model::locus);
static LOCI: LazyLock<[Vec<[f64; 2]>; 5]> =
    LazyLock::new(|| [0., -0.02, -0.01, 0.01, 0.02].map(|duv| planckian(duv).collect()));

impl View {
    fn transform(self, bounds: Bounds<Pixels>) -> (f64, f64, f64) {
        let (w, h) = (self.x.1 - self.x.0, self.y.1 - self.y.0);
        let bw = f64::from(f32::from(bounds.size.width));
        let bh = f64::from(f32::from(bounds.size.height));
        let scale = (bw / w).min(bh / h);
        let left = f64::from(f32::from(bounds.left())) + (bw - w * scale) / 2.;
        let top = f64::from(f32::from(bounds.top())) + (bh - h * scale) / 2.;
        (left, top, scale)
    }

    /// Uniform xy-to-pixel mapping centred in `bounds`.
    pub(super) fn map(self, bounds: Bounds<Pixels>) -> impl Fn([f64; 2]) -> Point<Pixels> + Copy {
        let (left, top, scale) = self.transform(bounds);
        move |[x, y]| point(px((left + (x - self.x.0) * scale) as f32), px((top + (self.y.1 - y) * scale) as f32))
    }
    pub(super) fn unmap(self, bounds: Bounds<Pixels>, p: Point<Pixels>) -> [f64; 2] {
        let (left, top, scale) = self.transform(bounds);
        [
            self.x.0 + (f64::from(f32::from(p.x)) - left) / scale,
            self.y.1 - (f64::from(f32::from(p.y)) - top) / scale,
        ]
    }
}

pub(super) fn temperature(t: f64) -> f64 {
    // Interpolate reciprocal megakelvin (mired) for a perceptually even warm-to-cool slider.
    1e6 / (1000. - 960. * t)
}

fn polyline(
    window: &mut Window,
    points: impl IntoIterator<Item = Point<Pixels>>,
    close: bool,
    width: f32,
    color: Rgba,
) {
    let mut path = PathBuilder::stroke(px(width));
    for (i, p) in points.into_iter().enumerate() {
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if close {
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn marker(window: &mut Window, p: Point<Pixels>, radius: f32, color: Rgba) {
    let r = px(radius);
    window.paint_quad(
        fill(Bounds::centered_at(p, size(r * 2. + px(3.), r * 2. + px(3.))), rgb(BACKGROUND)).corner_radii(r + px(1.5)),
    );
    window.paint_quad(fill(Bounds::centered_at(p, size(r * 2., r * 2.)), color).corner_radii(r));
}

/// Planckian locus sampled evenly in mired.
fn planckian(duv: f64) -> impl Iterator<Item = [f64; 2]> {
    (0..=240).map(move |i| Cct::new(temperature(i as f64 / 240.), duv).unwrap().to_xy())
}

pub(super) fn paint(
    view: View,
    close: bool,
    white: [f64; 2],
    daylight: bool,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    window.paint_quad(fill(bounds, rgb(BACKGROUND)));
    let pos = view.map(bounds);
    // Clip to the plotted range, not the whole canvas.
    let plot = Bounds::from_corners(pos([view.x.0, view.y.1]), pos([view.x.1, view.y.0]));
    window.with_content_mask(Some(ContentMask { bounds: plot }), |window| {
        // Grid every 0.1 (overview) or 0.02 (close-up).
        let step = if close { 0.02 } else { 0.1 };
        let mut g = (view.x.0 / step).ceil() * step;
        while g <= view.x.1 {
            polyline(window, [pos([g, view.y.0]), pos([g, view.y.1])], false, 1., rgb(0x1e293b));
            g += step;
        }
        let mut g = (view.y.0 / step).ceil() * step;
        while g <= view.y.1 {
            polyline(window, [pos([view.x.0, g]), pos([view.x.1, g])], false, 1., rgb(0x1e293b));
            g += step;
        }
        polyline(window, SPECTRUM.iter().copied().map(pos), true, 1.5, rgb(0x8b97aa));
        let srgb = [[0.64, 0.33], [0.3, 0.6], [0.15, 0.06]];
        for (primaries, color, width) in [(srgb, SRGB, 1.5), (ACES_AP1, AP1, 2.), (ACES_AP0, AP0, 2.)] {
            polyline(window, primaries.map(pos), true, width, rgb(color));
        }
        // Lines of constant Duv either side of the locus.
        if close {
            for line in &LOCI[1..] {
                polyline(window, line.iter().copied().map(pos), false, 1., rgba(0xffd16650));
            }
        }
        polyline(window, LOCI[0].iter().copied().map(pos), false, 2., rgb(PLANCK));
        let daylight_locus = (0..=120).map(|i| {
            let mired = 1e6 / 25000. + (1e6 / 4000. - 1e6 / 25000.) * i as f64 / 120.;
            pos(daylight_xy(1e6 / mired).unwrap())
        });
        polyline(window, daylight_locus, false, 2., rgb(DAYLIGHT));
        if close {
            // Isotemperature ticks across the locus, labelled below it.
            let mut previous = None;
            for kelvin in TICKS {
                let ends = [-0.012, 0.012].map(|duv| pos(Cct::new(kelvin, duv).unwrap().to_xy()));
                polyline(window, ends, false, 1.5, rgba(0xffd166b0));
                let at = pos(Cct::new(kelvin, -0.015).unwrap().to_xy());
                if at.x > plot.left() + px(24.)
                    && at.x < plot.right() - px(24.)
                    && previous.is_none_or(|p: Point<Pixels>| p.x - at.x > px(49.) || (p.y - at.y).abs() > px(16.))
                {
                    label(window, cx, format!("{kelvin:.0} K"), at, PLANCK);
                    previous = Some(at);
                }
            }
        }
        for (reference, name, color, dx, dy) in [
            (WhitePoint::D65, "D65", 0xffffff, -44., 46.),
            (WhitePoint::ACES, "ACES", AP0, -22., 73.),
            (WhitePoint::D50, "D50", 0xcbd5e1, -3., 75.),
        ] {
            let p = pos(reference.xy());
            if close && plot.size.width > px(290.) {
                let at = p + point(px(dx), -px(dy));
                polyline(window, [p, at], false, 1., rgb(color));
                label(window, cx, name.into(), at, color);
            }
            marker(window, p, 3., rgb(color));
        }
        let p = pos(white);
        let r = px(if close { 9. } else { 6. });
        polyline(window, [p - point(r, px(0.)), p + point(r, px(0.))], false, 2., rgb(0xffffff));
        polyline(window, [p - point(px(0.), r), p + point(px(0.), r)], false, 2., rgb(0xffffff));
        marker(window, p, 3.5, rgb(if daylight { DAYLIGHT } else { PLANCK }));
    });
}

/// Small text centred on `at`, on a dark plate.
fn label(window: &mut Window, cx: &mut App, text: String, at: Point<Pixels>, color: u32) {
    let mut style = window.text_style();
    style.color = rgb(color).into();
    let run = style.to_run(text.len());
    let line = window.text_system().shape_line(text.into(), px(11.), &[run], None);
    let origin = at - point(line.width / 2., px(7.));
    window.paint_quad(
        fill(Bounds::new(origin - point(px(2.), px(0.)), size(line.width + px(4.), px(14.))), rgba(0x0b1220d0))
            .corner_radii(px(2.)),
    );
    let _ = line.paint(origin, px(14.), TextAlign::Left, None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::{ACES_AP0, ACES_AP1, OVERVIEW};
    use gpui::{Bounds, point, size, px};

    #[test]
    fn full_aces_boundaries_fit_and_map_back_after_resizing() {
        for width in [210., 500.] {
            let bounds = Bounds::new(point(px(33.), px(71.)), size(px(width), px(322.)));
            for xy in ACES_AP0.into_iter().chain(ACES_AP1) {
                let p = OVERVIEW.map(bounds)(xy);
                assert!(bounds.contains(&p));
                for (a, b) in OVERVIEW.unmap(bounds, p).into_iter().zip(xy) {
                    assert!((a - b).abs() < 1e-6);
                }
            }
        }
    }
}
