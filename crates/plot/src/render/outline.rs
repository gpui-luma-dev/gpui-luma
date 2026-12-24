//! Fill outlines, kept separate from GPUI's opaque `Path` so tests can check their geometry.

use gpui::{PathBuilder, Pixels, Point};

/// Receives the segments of a fill outline.
pub(super) trait OutlineSink {
    fn move_to(&mut self, to: Point<Pixels>);
    fn line_to(&mut self, to: Point<Pixels>);
    fn cubic_bezier_to(&mut self, to: Point<Pixels>, control_a: Point<Pixels>, control_b: Point<Pixels>);
    fn close(&mut self);
}

impl OutlineSink for PathBuilder {
    fn move_to(&mut self, to: Point<Pixels>) {
        PathBuilder::move_to(self, to);
    }
    fn line_to(&mut self, to: Point<Pixels>) {
        PathBuilder::line_to(self, to);
    }
    fn cubic_bezier_to(&mut self, to: Point<Pixels>, control_a: Point<Pixels>, control_b: Point<Pixels>) {
        PathBuilder::cubic_bezier_to(self, to, control_a, control_b);
    }
    fn close(&mut self) {
        PathBuilder::close(self);
    }
}

/// Records an outline as flattened contours.
#[cfg(test)]
#[derive(Default)]
pub(super) struct RecordedOutline {
    contours: Vec<Vec<(f32, f32)>>,
}

#[cfg(test)]
impl RecordedOutline {
    pub fn points(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.contours.iter().flatten().copied()
    }

    pub fn is_finite(&self) -> bool {
        self.points().count() > 0 && self.points().all(|(x, y)| x.is_finite() && y.is_finite())
    }

    /// How many times the outline winds around `p`: 0 is outside, and 1 or -1 is covered once.
    pub fn winding(&self, p: Point<Pixels>) -> i32 {
        let (px, py) = (f32::from(p.x), f32::from(p.y));
        let mut winding = 0;
        for contour in &self.contours {
            for (i, &(ax, ay)) in contour.iter().enumerate() {
                let (bx, by) = contour[(i + 1) % contour.len()];
                let side = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
                if ay <= py && by > py && side > 0.0 {
                    winding += 1;
                } else if ay > py && by <= py && side < 0.0 {
                    winding -= 1;
                }
            }
        }
        winding
    }
}

#[cfg(test)]
impl OutlineSink for RecordedOutline {
    fn move_to(&mut self, to: Point<Pixels>) {
        self.contours.push(vec![(to.x.into(), to.y.into())]);
    }
    fn line_to(&mut self, to: Point<Pixels>) {
        self.contours.last_mut().expect("contour started").push((to.x.into(), to.y.into()));
    }
    fn cubic_bezier_to(&mut self, to: Point<Pixels>, control_a: Point<Pixels>, control_b: Point<Pixels>) {
        const STEPS: usize = 32;
        let contour = self.contours.last_mut().expect("contour started");
        let from = *contour.last().expect("contour has a point");
        let [a, b, to] = [control_a, control_b, to].map(|p| (f32::from(p.x), f32::from(p.y)));
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let u = 1.0 - t;
            let at = |p0: f32, p1: f32, p2: f32, p3: f32| {
                u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
            };
            contour.push((at(from.0, a.0, b.0, to.0), at(from.1, a.1, b.1, to.1)));
        }
    }
    fn close(&mut self) {}
}
