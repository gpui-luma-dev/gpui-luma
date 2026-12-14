//! The camera: a window onto the image, in physical pixels.

const MAX_ZOOM: f32 = 16.0;

/// A window onto the image: where it is centered (image pixels) and how large it is drawn
/// (physical pixels per image pixel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Camera {
    pub center: [f32; 2],
    pub zoom: f32,
}

impl Camera {
    /// The whole image, centered, as large as fits.
    pub fn fit(extent: [u32; 2], image: [u32; 2]) -> Self {
        let zoom = (extent[0] as f32 / image[0] as f32).min(extent[1] as f32 / image[1] as f32);
        Self { center: [image[0] as f32 / 2.0, image[1] as f32 / 2.0], zoom: zoom.max(f32::MIN_POSITIVE) }
    }

    /// Pan by a screen delta in physical pixels.
    pub fn pan(&mut self, delta: [f32; 2]) {
        self.center = [self.center[0] - delta[0] / self.zoom, self.center[1] - delta[1] / self.zoom];
    }

    /// Zoom by `factor`, keeping the image point under `offset` (physical pixels from the viewport
    /// center) fixed.
    pub fn zoom_at(&mut self, offset: [f32; 2], factor: f32, min_zoom: f32) {
        let zoom = (self.zoom * factor).clamp(min_zoom, MAX_ZOOM.max(min_zoom));
        let under = [self.center[0] + offset[0] / self.zoom, self.center[1] + offset[1] / self.zoom];
        self.center = [under[0] - offset[0] / zoom, under[1] - offset[1] / zoom];
        self.zoom = zoom;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} != {b}");
    }

    #[test]
    fn fit_centers_and_contains_the_whole_image() {
        let camera = Camera::fit([1400, 900], [9520, 6336]);
        close(camera.center[0], 4760.0);
        close(camera.center[1], 3168.0);
        // The height limits a wide window: 900 / 6336.
        close(camera.zoom, 900.0 / 6336.0);
        let camera = Camera::fit([900, 1400], [9520, 6336]);
        close(camera.zoom, 900.0 / 9520.0);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_fixed() {
        let mut camera = Camera { center: [4760.0, 3168.0], zoom: 0.2 };
        let offset = [120.0, -80.0];
        let before = [camera.center[0] + offset[0] / camera.zoom, camera.center[1] + offset[1] / camera.zoom];
        camera.zoom_at(offset, 3.0, 0.05);
        close(camera.zoom, 0.6);
        let after = [camera.center[0] + offset[0] / camera.zoom, camera.center[1] + offset[1] / camera.zoom];
        close(before[0], after[0]);
        close(before[1], after[1]);
    }

    #[test]
    fn zoom_is_clamped_and_pan_moves_with_the_cursor() {
        let mut camera = Camera { center: [100.0, 100.0], zoom: 1.0 };
        camera.zoom_at([0.0; 2], 1e6, 0.05);
        close(camera.zoom, MAX_ZOOM);
        camera.zoom_at([0.0; 2], 1e-9, 0.05);
        close(camera.zoom, 0.05);
        let mut camera = Camera { center: [100.0, 100.0], zoom: 2.0 };
        camera.pan([20.0, -10.0]);
        // Dragging the image right and up moves the center left and down, in image pixels.
        close(camera.center[0], 90.0);
        close(camera.center[1], 105.0);
    }
}
