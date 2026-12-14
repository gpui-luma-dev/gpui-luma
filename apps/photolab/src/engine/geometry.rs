//! Crop, rotation and flip: which part of the demosaiced image is shown, and which way up.
//!
//! Nothing here moves pixels. A geometry becomes a [`Frame`], an affine map from the pixels of the
//! result to the pixels of the image, which the display and histogram passes read through.
//!
//! Three spaces, applied in this order:
//! - the *image*, as demosaiced;
//! - the *oriented* image: quarter turns and a mirror;
//! - the *result*: the oriented image turned by the straighten angle about its center, then cropped.
//!   The crop never reaches outside the turned image, so the result has no empty corners.

pub const STRAIGHTEN_RANGE: (f32, f32) = (-45.0, 45.0);
/// The smallest crop a drag can make, as a fraction of the frame.
const MIN_CROP: f32 = 0.05;

/// Quarter turns clockwise, then (when `flipped`) a left-right mirror.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Orientation {
    turns: u8,
    flipped: bool,
}

impl Orientation {
    /// The TIFF/EXIF orientation tag. Unknown values leave the image as stored.
    pub fn from_exif(tag: u16) -> Self {
        let (turns, flipped) = match tag {
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (1, true),
            6 => (1, false),
            7 => (3, true),
            8 => (3, false),
            _ => (0, false),
        };
        Self { turns, flipped }
    }

    pub fn rotated_right(self) -> Self {
        // A turn after a mirror is the opposite turn before it.
        let step = if self.flipped { 3 } else { 1 };
        Self { turns: (self.turns + step) % 4, ..self }
    }

    pub fn rotated_left(self) -> Self {
        self.rotated_right().rotated_right().rotated_right()
    }

    pub fn flipped_horizontally(self) -> Self {
        Self { flipped: !self.flipped, ..self }
    }

    pub fn flipped_vertically(self) -> Self {
        // A top-bottom mirror is a left-right mirror and a half turn.
        Self { flipped: !self.flipped, turns: (self.turns + 2) % 4 }
    }

    /// The size of the oriented image.
    pub fn size(self, image: [u32; 2]) -> [u32; 2] {
        if self.turns % 2 == 1 {
            [image[1], image[0]]
        } else {
            image
        }
    }

    /// The image position shown at oriented position `p` (edges at integers).
    fn source(self, image: [u32; 2], p: [f32; 2]) -> [f32; 2] {
        let size = self.size(image);
        let mut p = p;
        let mut size = [size[0] as f32, size[1] as f32];
        if self.flipped {
            p[0] = size[0] - p[0];
        }
        for _ in 0..self.turns {
            // Undo one clockwise turn: what is at (x, y) came from (y, width - x).
            p = [p[1], size[0] - p[0]];
            size = [size[1], size[0]];
        }
        p
    }
}

/// A rectangle as fractions of the oriented image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const FULL: Self = Self { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

    fn lerp(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self { x: mix(self.x, to.x), y: mix(self.y, to.y), w: mix(self.w, to.w), h: mix(self.h, to.h) }
    }
}

/// The part of a crop rectangle being dragged: -1, 0 or 1 per axis for the near edge, neither, or the
/// far edge. Neither on both axes moves the whole rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    pub x: i8,
    pub y: i8,
}

impl Handle {
    pub const MOVE: Self = Self { x: 0, y: 0 };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub orientation: Orientation,
    /// Degrees, clockwise on screen.
    pub straighten: f32,
    /// The crop as asked for. `effective_crop` shrinks it as far as the straighten angle needs, so
    /// turning the angle back restores it.
    pub crop: Rect,
    /// Show the whole frame instead of the crop: set only while drawing the crop editor.
    pub whole_frame: bool,
}

impl Default for Geometry {
    fn default() -> Self {
        Self { orientation: Orientation::default(), straighten: 0.0, crop: Rect::FULL, whole_frame: false }
    }
}

/// The result image: its size in pixels, and the map from its positions to image positions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub size: [u32; 2],
    /// Row major: `image = matrix * p + offset`.
    pub matrix: [f32; 4],
    pub offset: [f32; 2],
}

impl Frame {
    /// The working-image position shown at result position `p`.
    pub fn source(&self, p: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d] = self.matrix;
        [a * p[0] + b * p[1] + self.offset[0], c * p[0] + d * p[1] + self.offset[1]]
    }
}

fn turn(v: [f32; 2], degrees: f32) -> [f32; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [cos * v[0] - sin * v[1], sin * v[0] + cos * v[1]]
}

impl Geometry {
    pub fn rotate_right(&mut self) {
        let Rect { x, y, w, h } = self.crop;
        self.crop = Rect { x: 1.0 - y - h, y: x, w: h, h: w };
        self.orientation = self.orientation.rotated_right();
    }

    pub fn rotate_left(&mut self) {
        let Rect { x, y, w, h } = self.crop;
        self.crop = Rect { x: y, y: 1.0 - x - w, w: h, h: w };
        self.orientation = self.orientation.rotated_left();
    }

    pub fn flip_horizontal(&mut self) {
        self.crop.x = 1.0 - self.crop.x - self.crop.w;
        self.straighten = -self.straighten;
        self.orientation = self.orientation.flipped_horizontally();
    }

    pub fn flip_vertical(&mut self) {
        self.crop.y = 1.0 - self.crop.y - self.crop.h;
        self.straighten = -self.straighten;
        self.orientation = self.orientation.flipped_vertically();
    }

    fn oriented(&self, image: [u32; 2]) -> [f32; 2] {
        let size = self.orientation.size(image);
        [size[0] as f32, size[1] as f32]
    }

    /// Whether every corner of `rect` lies on the turned image.
    fn contains(&self, image: [u32; 2], rect: Rect) -> bool {
        const SLACK: f32 = 0.5;
        let size = self.oriented(image);
        let inside_frame =
            rect.x >= -1e-5 && rect.y >= -1e-5 && rect.x + rect.w <= 1.0 + 1e-5 && rect.y + rect.h <= 1.0 + 1e-5;
        inside_frame
            && [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].into_iter().all(|[i, j]| {
                let corner = [(rect.x + i * rect.w - 0.5) * size[0], (rect.y + j * rect.h - 0.5) * size[1]];
                let at = turn(corner, -self.straighten);
                at[0].abs() <= size[0] / 2.0 + SLACK && at[1].abs() <= size[1] / 2.0 + SLACK
            })
    }

    /// The crop that is shown: the requested one, shrunk only if it cannot fit on the turned image
    /// at its size, and otherwise moved inward.
    pub fn effective_crop(&self, image: [u32; 2]) -> Rect {
        let size = self.oriented(image);
        let rect = self.crop;
        let half = [rect.w * size[0] / 2.0, rect.h * size[1] / 2.0];
        // The crop's half extents along the image's own axes.
        let a = turn(half, -self.straighten);
        let b = turn([half[0], -half[1]], -self.straighten);
        let reach = [a[0].abs().max(b[0].abs()), a[1].abs().max(b[1].abs())];
        let scale = (size[0] / 2.0 / reach[0]).min(size[1] / 2.0 / reach[1]).min(1.0);
        let center = [(rect.x + rect.w / 2.0 - 0.5) * size[0], (rect.y + rect.h / 2.0 - 0.5) * size[1]];
        let at = turn(center, -self.straighten);
        let at = std::array::from_fn(|i| {
            let room = (size[i] / 2.0 - reach[i] * scale).max(0.0);
            at[i].clamp(-room, room)
        });
        let center = turn(at, self.straighten);
        let (w, h) = (rect.w * scale, rect.h * scale);
        Rect { x: center[0] / size[0] + 0.5 - w / 2.0, y: center[1] / size[1] + 0.5 - h / 2.0, w, h }
    }

    pub fn frame(&self, image: [u32; 2]) -> Frame {
        let size = self.oriented(image);
        let crop = if self.whole_frame {
            Rect::FULL
        } else {
            self.effective_crop(image)
        };
        // Whole pixels, so a crop without a straighten angle reads the image's pixels exactly.
        let result = [(crop.w * size[0]).round().max(1.0), (crop.h * size[1]).round().max(1.0)];
        let origin = [(crop.x * size[0]).round(), (crop.y * size[1]).round()];
        let source = |p: [f32; 2]| {
            let from_center = [p[0] + origin[0] - size[0] / 2.0, p[1] + origin[1] - size[1] / 2.0];
            let turned = turn(from_center, -self.straighten);
            self.orientation.source(image, [turned[0] + size[0] / 2.0, turned[1] + size[1] / 2.0])
        };
        // The map is affine, so three points fix it.
        let offset = source([0.0, 0.0]);
        let (x, y) = (source([1000.0, 0.0]), source([0.0, 1000.0]));
        let slope = |to: f32, from: f32| (to - from) / 1000.0;
        Frame {
            size: [result[0] as u32, result[1] as u32],
            matrix: [slope(x[0], offset[0]), slope(y[0], offset[0]), slope(x[1], offset[1]), slope(y[1], offset[1])],
            offset,
        }
    }

    /// Width over height, in pixels, of the crop as shown.
    pub fn crop_ratio(&self, image: [u32; 2]) -> f32 {
        let (crop, size) = (self.effective_crop(image), self.oriented(image));
        crop.w * size[0] / (crop.h * size[1])
    }

    /// The largest crop of `ratio` (width over height in pixels) around the current crop's center.
    pub fn with_ratio(&self, image: [u32; 2], ratio: f32) -> Rect {
        let size = self.oriented(image);
        let current = self.effective_crop(image);
        let (w, h) = if ratio * size[1] > size[0] {
            (1.0, size[0] / ratio / size[1])
        } else {
            (size[1] * ratio / size[0], 1.0)
        };
        let rect = Rect { x: current.x + (current.w - w) / 2.0, y: current.y + (current.h - h) / 2.0, w, h };
        Geometry { crop: rect, ..*self }.effective_crop(image)
    }

    /// The crop after dragging `handle` of `start` by `delta` (fractions of the frame), keeping
    /// `ratio` when one is given. The result stops where it would leave the image.
    pub fn drag(&self, image: [u32; 2], start: Rect, handle: Handle, delta: [f32; 2], ratio: Option<f32>) -> Rect {
        if handle == Handle::MOVE {
            // One axis at a time, so a rectangle pressed against one edge still slides along it.
            let across = self.furthest(image, start, Rect { x: start.x + delta[0], ..start });
            return self.furthest(image, across, Rect { y: across.y + delta[1], ..across });
        }
        let size = self.oriented(image);
        let grow = |side: i8, delta: f32, length: f32| (length + f32::from(side) * delta).max(MIN_CROP);
        let mut w = grow(handle.x, delta[0], start.w);
        let mut h = grow(handle.y, delta[1], start.h);
        if let Some(ratio) = ratio {
            // Height in fractions per width in fractions.
            let per_width = size[0] / (ratio * size[1]);
            match (handle.x, handle.y) {
                (_, 0) => h = w * per_width,
                (0, _) => w = h / per_width,
                _ => {
                    w = w.max(h / per_width);
                    h = w * per_width;
                }
            }
        }
        // The edge or corner opposite the handle stays put; an undragged axis keeps its center.
        let place = |side: i8, from: f32, was: f32, now: f32| match side {
            1 => from,
            -1 => from + was - now,
            _ => from + (was - now) / 2.0,
        };
        let target = Rect { x: place(handle.x, start.x, start.w, w), y: place(handle.y, start.y, start.h, h), w, h };
        self.furthest(image, start, target)
    }

    /// The point nearest `to`, going from `from`, that still lies on the image.
    fn furthest(&self, image: [u32; 2], from: Rect, to: Rect) -> Rect {
        if self.contains(image, to) {
            return to;
        }
        let (mut low, mut high) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if self.contains(image, from.lerp(to, middle)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        from.lerp(to, low)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: [u32; 2] = [600, 400];

    fn close(a: [f32; 2], b: [f32; 2]) {
        assert!((a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05, "{a:?} != {b:?}");
    }

    /// Where the result's top-left and top-right corners come from.
    fn top(geometry: Geometry) -> ([f32; 2], [f32; 2]) {
        let frame = geometry.frame(IMAGE);
        (frame.source([0.0, 0.0]), frame.source([frame.size[0] as f32, 0.0]))
    }

    #[test]
    fn every_exif_orientation_shows_the_right_corners_on_top() {
        let (tl, tr, bl, br) = ([0.0, 0.0], [600.0, 0.0], [0.0, 400.0], [600.0, 400.0]);
        let table = [
            (1, tl, tr),
            (2, tr, tl),
            (3, br, bl),
            (4, bl, br),
            (5, tl, bl),
            (6, bl, tl),
            (7, br, tr),
            (8, tr, br),
        ];
        for (tag, left, right) in table {
            let geometry = Geometry { orientation: Orientation::from_exif(tag), ..Default::default() };
            let (a, b) = top(geometry);
            close(a, left);
            close(b, right);
        }
    }

    #[test]
    fn turns_and_flips_act_on_what_is_on_screen() {
        type Edit = fn(&mut Geometry);
        type Before = fn([f32; 2], [f32; 2]) -> [f32; 2];
        let edits: [(Edit, Before); 4] = [
            // Where each result position was before the edit, given the old result's size.
            (Geometry::rotate_right, |p, old| [p[1], old[1] - p[0]]),
            (Geometry::rotate_left, |p, old| [old[0] - p[1], p[0]]),
            (Geometry::flip_horizontal, |p, old| [old[0] - p[0], p[1]]),
            (Geometry::flip_vertical, |p, old| [p[0], old[1] - p[1]]),
        ];
        for tag in 1..=8 {
            for (edit, before) in edits {
                let mut geometry = Geometry {
                    orientation: Orientation::from_exif(tag),
                    straighten: 7.0,
                    crop: Rect { x: 0.2, y: 0.3, w: 0.4, h: 0.25 },
                    whole_frame: false,
                };
                let old = geometry.frame(IMAGE);
                edit(&mut geometry);
                let new = geometry.frame(IMAGE);
                let old_size = [old.size[0] as f32, old.size[1] as f32];
                for p in [[0.0, 0.0], [30.0, 10.0], [100.0, 90.0]] {
                    let expected = old.source(before(p, old_size));
                    let got = new.source(p);
                    // Rounding to whole pixels can shift a crop by one.
                    assert!(
                        (got[0] - expected[0]).abs() <= 1.5 && (got[1] - expected[1]).abs() <= 1.5,
                        "tag {tag}: {got:?} != {expected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_straightened_crop_stays_on_the_image_and_comes_back() {
        for angle in [-45.0, -10.0, 0.0, 3.0, 45.0] {
            for crop in [Rect::FULL, Rect { x: 0.7, y: 0.0, w: 0.3, h: 0.3 }] {
                let geometry = Geometry { straighten: angle, crop, ..Default::default() };
                let frame = geometry.frame(IMAGE);
                let [w, h] = frame.size.map(|v| v as f32);
                for corner in [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]] {
                    let [x, y] = frame.source(corner);
                    assert!((-1.5..=601.5).contains(&x) && (-1.5..=401.5).contains(&y), "{angle}: {x}, {y}");
                }
                let straight = Geometry { straighten: 0.0, ..geometry };
                assert_eq!(straight.frame(IMAGE).size, [(crop.w * 600.0) as u32, (crop.h * 400.0) as u32]);
            }
        }
    }

    #[test]
    fn dragging_keeps_the_ratio_and_stops_at_the_edges() {
        let geometry = Geometry::default();
        let start = Rect { x: 0.25, y: 0.25, w: 0.5, h: 0.5 };
        let square = geometry.with_ratio(IMAGE, 1.0);
        assert!((square.w * 600.0 - square.h * 400.0).abs() < 0.1 && (square.h - 1.0).abs() < 1e-4, "{square:?}");
        for handle in [Handle { x: -1, y: -1 }, Handle { x: 1, y: 1 }, Handle { x: 1, y: 0 }, Handle { x: 0, y: -1 }] {
            for delta in [[0.1, 0.05], [-0.1, -0.05], [2.0, 2.0], [-2.0, -2.0]] {
                let free = geometry.drag(IMAGE, start, handle, delta, None);
                assert!(geometry.contains(IMAGE, free) && free.w >= MIN_CROP - 1e-4, "{handle:?} {delta:?} {free:?}");
                let locked = geometry.drag(IMAGE, start, handle, delta, Some(1.5));
                assert!((locked.w * 600.0 / (locked.h * 400.0) - 1.5).abs() < 1e-3, "{handle:?} {locked:?}");
                assert!(geometry.contains(IMAGE, locked), "{handle:?} {delta:?} {locked:?}");
            }
        }
        let moved = geometry.drag(IMAGE, start, Handle::MOVE, [1.0, 0.1], None);
        assert!((moved.x - 0.5).abs() < 1e-4 && (moved.y - 0.35).abs() < 1e-4, "{moved:?}");
    }
}
