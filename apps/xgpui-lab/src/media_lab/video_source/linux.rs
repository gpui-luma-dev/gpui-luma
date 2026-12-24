//! Synthetic immutable BGRA snapshots exported from a dedicated Vulkan device.
//! CPU pixels are staged once per displayed snapshot; rendering imports the real
//! DMA-BUF. This is not a decoder, pooled video surface, or zero-copy producer.
mod producer;
mod checks;

use super::Unavailable;
use super::pattern::{self, HEIGHT, WIDTH};
use producer::{Producer, export_frame};
pub(in crate::media_lab) use checks::capture;
use anyhow::{Context as _, Result, ensure};
use gpui::*;
use gpui_wgpu::{custom_draw::WgpuCustomContext, wgpu};
use std::{
    any::Any,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use xgpui_media::{DmaBufFrame, VideoFrame};

type Errors = Arc<Mutex<Option<String>>>;

#[derive(Clone)]
pub(super) struct Source {
    producer: Arc<Mutex<Option<Arc<Producer>>>>,
    error: Errors,
}
impl Source {
    pub(super) fn new(error: Errors) -> Self {
        Self { producer: Arc::new(Mutex::new(None)), error }
    }
    fn snapshot(&self, index: u64) -> Arc<Snapshot> {
        Arc::new(Snapshot {
            source: self.clone(),
            pixels: pattern::pixels(index),
            imported: Mutex::new(None),
            initializations: AtomicUsize::new(0),
        })
    }
    pub(super) fn video_frame(&self, index: u64) -> Result<VideoFrame> {
        self.snapshot(index).video_frame(Duration::from_micros(index.saturating_mul(33_333)))
    }
    fn producer(&self, context: &WgpuCustomContext) -> Result<Arc<Producer>> {
        ensure!(
            DmaBufFrame::supported_by(context),
            Unavailable("This renderer lacks Vulkan DMA-BUF import support".into())
        );
        let mut cached = self.producer.lock().map_err(|_| anyhow::anyhow!("video producer cache poisoned"))?;
        if let Some(producer) = cached.as_ref().filter(|p| Arc::ptr_eq(&p.host, &context.device)) {
            return Ok(producer.clone());
        }
        let producer = Arc::new(Producer::new(context.device.clone())?);
        *cached = Some(producer.clone());
        Ok(producer)
    }
    fn report(&self, error: &anyhow::Error) {
        if let Ok(mut current) = self.error.lock() {
            let label = if error.is::<Unavailable>() {
                "Vulkan DMA-BUF unavailable"
            } else {
                "Video source error"
            };
            *current = Some(format!("{label} · {error:#}"));
        }
    }
}
struct Imported {
    host: Arc<wgpu::Device>,
    queue_key: usize,
    frame: DmaBufFrame,
}
struct Snapshot {
    source: Source,
    pixels: Vec<u8>,
    imported: Mutex<Option<Imported>>,
    initializations: AtomicUsize,
}
impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxVideoSnapshot")
            .field("bytes", &self.pixels.len())
            .field("initializations", &self.initializations.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}
fn extent() -> Size<DevicePixels> {
    size(DevicePixels(WIDTH as i32), DevicePixels(HEIGHT as i32))
}
impl Snapshot {
    fn video_frame(self: &Arc<Self>, timestamp: Duration) -> Result<VideoFrame> {
        VideoFrame::new(extent(), timestamp, self.clone())
    }
}
impl CustomContent for Snapshot {
    fn image_source_size(&self) -> Option<Size<DevicePixels>> {
        Some(extent())
    }
    fn prepare(&self, backend: &dyn Any, size: Size<DevicePixels>) -> Result<Box<dyn Any>> {
        let result = (|| {
            let context = backend
                .downcast_ref::<WgpuCustomContext>()
                .context(Unavailable("Linux video needs the wgpu Vulkan renderer".into()))?;
            let mut cache = self.imported.lock().map_err(|_| anyhow::anyhow!("video import cache poisoned"))?;
            if let Some(entry) = cache
                .as_ref()
                .filter(|entry| Arc::ptr_eq(&entry.host, &context.device) && entry.queue_key == context.cache_key())
            {
                return entry.frame.prepare(context, size);
            }
            let producer = self.source.producer(context)?;
            let frame = export_frame(&producer, &self.pixels)?;
            self.initializations.fetch_add(1, Ordering::Relaxed);
            let entry = cache.insert(Imported { host: context.device.clone(), queue_key: context.cache_key(), frame });
            entry.frame.prepare(context, size)
        })();
        if let Err(error) = &result {
            self.source.report(error);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xgpui_media::VideoStream;

    #[::core::prelude::v1::test]
    fn snapshots_are_lazy_and_survive_pause_burst_and_shutdown() -> Result<()> {
        let errors = Arc::new(Mutex::new(None));
        let source = Source::new(errors.clone());
        let (sender, stream) = VideoStream::channel();
        let first = source.snapshot(0);
        let weak = Arc::downgrade(&first);
        sender.publish(first.video_frame(Duration::ZERO)?)?;
        drop(first);
        let shown = stream.snapshot().context("initial frame")?;
        stream.set_playing(false);
        for index in 1..=120 {
            sender.publish(source.video_frame(index)?)?;
        }
        ensure!(stream.snapshot().unwrap().timestamp() == Duration::ZERO, "pause retains displayed frame");
        ensure!(stream.stats().replaced == 119 && stream.stats().pending, "burst keeps one pending frame");
        ensure!(source.producer.lock().unwrap().is_none(), "unpresented frames must not allocate Vulkan resources");
        stream.set_playing(true);
        ensure!(
            stream.snapshot().unwrap().timestamp() == Duration::from_micros(120 * 33_333),
            "resume uses newest frame"
        );
        ensure!(weak.upgrade().is_some(), "external snapshot retains old pixels");
        drop(shown);
        ensure!(weak.upgrade().is_none(), "old pixels retire with the last snapshot");
        drop(sender);
        ensure!(stream.stats().closed && stream.snapshot().is_some(), "shutdown retains last frame");
        ensure!(errors.lock().unwrap().is_none(), "CPU lifecycle needs no graphics device");
        Ok(())
    }

    #[::core::prelude::v1::test]
    fn invalid_backend_reports_a_recoverable_source_error() -> Result<()> {
        let error = Arc::new(Mutex::new(None));
        let source = Source::new(error.clone());
        let frame = source.snapshot(0);
        ensure!(
            frame.prepare(&(), extent()).unwrap_err().is::<Unavailable>(),
            "non-Vulkan backends must be rejected"
        );
        ensure!(error.lock().unwrap().is_some(), "UI must be notified of a preparation failure");
        ensure!(source.producer.lock().unwrap().is_none(), "failure must not initialize a producer");
        let restarted_error = Arc::new(Mutex::new(None));
        let restarted = Source::new(restarted_error.clone());
        ensure!(
            restarted.video_frame(0).is_ok() && restarted_error.lock().unwrap().is_none(),
            "retry starts with independent state"
        );
        Ok(())
    }

    #[::core::prelude::v1::test]
    #[ignore = "requires Linux Vulkan BGRA DMA-BUF export/import"]
    fn dma_buf_video_capture_pixels_and_lifetimes() -> Result<()> {
        let output = tempfile::tempdir()?;
        capture(&output.path().join("capture.png"), || Ok(()))
    }
}
