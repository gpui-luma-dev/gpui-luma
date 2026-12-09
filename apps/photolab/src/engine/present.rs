//! The one adapter onto `xgpui-gpu-interop`: render the display pass into a shared surface slot.
use anyhow::{Context as _, Result};
use xgpui_gpu_interop::{AcquireError, EngineSurface, SurfaceDesc, SurfaceFormat, WgpuSurfaceTarget};

use super::gpu::{Develop, View};

/// The surface format: linear Display P3 with associated alpha. The window must be in a wide-gamut
/// color mode for values outside sRGB to show; otherwise the compositor previews them as sRGB.
pub const FORMAT: SurfaceFormat = SurfaceFormat::Rgba16FloatLinearP3;

#[derive(Default)]
pub struct Presenter {
    target: Option<WgpuSurfaceTarget>,
}

impl Presenter {
    /// Render `view` into a free slot. `None` means every slot is in flight: keep the last frame and
    /// try again later. The surface is recreated whenever the size changes; the spike does not
    /// debounce, so a live resize flickers.
    pub fn render(&mut self, develop: &Develop, view: &View) -> Result<Option<EngineSurface>> {
        let desc = SurfaceDesc { width: view.viewport[0], height: view.viewport[1], slots: 3, format: FORMAT };
        desc.validate()?;
        if self.target.as_ref().is_none_or(|target| target.surface().desc() != desc) {
            self.target = Some(WgpuSurfaceTarget::new(desc, develop.device(), develop.queue())?);
        }
        let target = self.target.as_mut().context("surface target unavailable")?;
        if let Some(unsupported) = target.surface().unsupported() {
            anyhow::bail!("{unsupported}");
        }
        let slot = match target.surface().acquire() {
            Ok(slot) => slot,
            Err(AcquireError::WouldBlock) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let texture = target.texture(&slot)?;
        let command = develop.encode(&texture, view)?;
        target.present(slot, [command])?;
        Ok(Some(target.surface().clone()))
    }
}
