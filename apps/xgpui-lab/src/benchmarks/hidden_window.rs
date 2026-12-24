//! Keep isolated readbacks at the requested size, including on high-DPI Windows displays.
use anyhow::{Result, ensure};
use gpui::{AnyWindowHandle, AsyncApp, DevicePixels, Pixels, Size, Window};
use std::time::Duration;

pub(crate) struct HiddenWindow {
    handle: AnyWindowHandle,
    cx: AsyncApp,
    expected: Size<DevicePixels>,
    pub scale: f32,
}

impl HiddenWindow {
    pub async fn ready(handle: AnyWindowHandle, requested: Size<Pixels>, cx: &mut AsyncApp) -> Result<Self> {
        // Own the window before the first await so cancelling the task also closes it.
        let scale = handle.update(cx, |_, window, _| window.scale_factor())?;
        let stage = Self { handle, cx: cx.clone(), expected: requested.to_device_pixels(scale), scale };
        // Windows defers the requested bounds of a hidden window until it is shown.
        // resize posts SetWindowPos asynchronously. Wait for the actual viewport.
        if !handle.update(cx, |_, window, _| stage.matches(window))? {
            handle.update(cx, |_, window, _| window.resize(requested))?;
            for _ in 0..25 {
                cx.background_executor().timer(Duration::from_millis(20)).await;
                if handle.update(cx, |_, window, _| stage.matches(window))? {
                    return Ok(stage);
                }
            }
        }
        handle.update(cx, |_, window, _| stage.check_viewport(window))??;
        Ok(stage)
    }

    fn matches(&self, window: &Window) -> bool {
        window.scale_factor() == self.scale && window.viewport_size().to_device_pixels(self.scale) == self.expected
    }

    pub fn check_viewport(&self, window: &Window) -> Result<()> {
        let actual = window.viewport_size().to_device_pixels(window.scale_factor());
        ensure!(
            self.matches(window),
            "Benchmark viewport changed or did not settle, expected {:?} at {}×, got {actual:?} at {}×",
            self.expected,
            self.scale,
            window.scale_factor()
        );
        Ok(())
    }

    pub fn check_readback(&self, width: u32, height: u32) -> Result<()> {
        check_size(self.expected, width, height)
    }
}

fn check_size(expected: Size<DevicePixels>, width: u32, height: u32) -> Result<()> {
    ensure!(
        (width, height) == (expected.width.0 as u32, expected.height.0 as u32),
        "Unexpected benchmark readback, expected {} × {}, got {width} × {height}",
        expected.width.0,
        expected.height.0
    );
    Ok(())
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        let handle = self.handle;
        // Cancellation may drop the task while the app is borrowed by a control.
        if handle.update(&mut self.cx, |_, window, _| window.remove_window()).is_err() {
            self.cx
                .spawn(async move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                })
                .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size};

    #[test]
    fn readback_must_match_the_physical_stage_on_both_axes() {
        for (scale, width, height, valid) in [
            (1., 192, 192, true),
            (2., 384, 384, true),
            (2.5, 480, 480, true),
            (2.5, 4576, 2440, false),
            (2.5, 480, 479, false),
            (2.5, 481, 480, false),
        ] {
            let expected = size(px(192.), px(192.)).to_device_pixels(scale);
            assert_eq!(check_size(expected, width, height).is_ok(), valid);
        }
    }
}
