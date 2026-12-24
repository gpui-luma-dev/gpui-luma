//! Synthetic native sources share one moving fixture and a bounded latest-frame mailbox.
#[cfg(target_os = "linux")]
pub(super) mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
mod pattern;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[cfg(any(target_os = "linux", test))]
/// Missing platform capabilities are distinct from rendering and validation failures.
#[derive(Debug)]
pub(super) struct Unavailable(pub(super) String);

#[cfg(any(target_os = "linux", test))]
impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
#[cfg(any(target_os = "linux", test))]
impl std::error::Error for Unavailable {}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use anyhow::Result;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceFormat {
    #[default]
    Bgra,
    #[cfg(target_os = "macos")]
    Full601,
    #[cfg(target_os = "macos")]
    Video601,
    #[cfg(target_os = "macos")]
    Full709,
    #[cfg(target_os = "macos")]
    Video709,
}
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl SourceFormat {
    pub(super) const ALL: &'static [Self] = &[
        Self::Bgra,
        #[cfg(target_os = "macos")]
        Self::Full601,
        #[cfg(target_os = "macos")]
        Self::Video601,
        #[cfg(target_os = "macos")]
        Self::Full709,
        #[cfg(target_os = "macos")]
        Self::Video709,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Bgra => "BGRA8",
            #[cfg(target_os = "macos")]
            Self::Full601 => "NV12 opaque · full · BT.601",
            #[cfg(target_os = "macos")]
            Self::Video601 => "NV12 opaque · video · BT.601",
            #[cfg(target_os = "macos")]
            Self::Full709 => "NV12 opaque · full · BT.709",
            #[cfg(target_os = "macos")]
            Self::Video709 => "NV12 opaque · video · BT.709",
        }
    }
    #[cfg(target_os = "macos")]
    pub(super) fn frame(self, index: u64) -> Result<xgpui_media::CoreVideoFrame> {
        macos::frame(self, index)
    }
    #[cfg(not(target_os = "linux"))]
    fn video_frame(self, index: u64) -> Result<xgpui_media::VideoFrame> {
        let timestamp = std::time::Duration::from_micros(index * 33_333);
        #[cfg(target_os = "macos")]
        {
            Ok(xgpui_media::VideoFrame::core_video(self.frame(index)?, timestamp))
        }
        #[cfg(target_os = "windows")]
        {
            windows::Snapshot::new(index).video_frame(timestamp)
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod native {
    use super::*;
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::{Duration, Instant},
    };
    use xgpui_media::VideoStream;
    pub struct Demo {
        pub stream: VideoStream,
        stop: Arc<AtomicBool>,
        burst: mpsc::SyncSender<()>,
        error: Arc<Mutex<Option<String>>>,
        worker: Option<std::thread::JoinHandle<()>>,
    }
    impl Demo {
        pub fn new(format: SourceFormat) -> Result<Self> {
            let (sender, stream) = VideoStream::channel();
            let error = Arc::new(Mutex::new(None));
            #[cfg(target_os = "linux")]
            let source = match format {
                SourceFormat::Bgra => linux::Source::new(error.clone()),
            };
            #[cfg(not(target_os = "linux"))]
            let source = format;
            sender.publish(source.video_frame(0)?)?;
            let stop = Arc::new(AtomicBool::new(false));
            let done = stop.clone();
            let report = error.clone();
            let (burst, requests) = mpsc::sync_channel(1);
            let worker = std::thread::Builder::new().name("media-lab-video".into()).spawn(move || {
                let mut index = 1;
                while !done.load(Ordering::Relaxed) {
                    let start = Instant::now();
                    let count = if requests.try_recv().is_ok() { 120 } else { 1 };
                    for _ in 0..count {
                        if done.load(Ordering::Relaxed) {
                            break;
                        }
                        let result = source.video_frame(index).and_then(|f| sender.publish(f));
                        if let Err(e) = result {
                            *report.lock().unwrap() = Some(format!("Video source error · {e:#}"));
                            return;
                        }
                        index += 1;
                    }
                    std::thread::park_timeout(Duration::from_millis(33).saturating_sub(start.elapsed()));
                }
            })?;
            Ok(Self { stream, stop, burst, error, worker: Some(worker) })
        }
    }
    impl Drop for Demo {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(worker) = self.worker.take() {
                worker.thread().unpark();
                if worker.join().is_err() {
                    eprintln!("video source worker panicked during shutdown");
                }
            }
        }
    }
    impl Demo {
        pub fn stop(&self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(worker) = &self.worker {
                worker.thread().unpark();
            }
        }
        pub fn burst(&self) {
            let _ = self.burst.try_send(());
        }
        pub fn error(&self) -> Option<String> {
            self.error.lock().ok().and_then(|error| error.clone())
        }
    }
    #[cfg(test)]
    mod lifecycle_tests {
        use super::*;

        #[::core::prelude::v1::test]
        fn source_shutdown_retains_last_frame_and_restart_is_independent() -> Result<()> {
            let demo = Demo::new(SourceFormat::Bgra)?;
            let stream = demo.stream.clone();
            let shown = stream.snapshot().expect("synchronous initial frame");
            stream.set_playing(false);
            drop(demo); // Joins the worker; no delayed producer survives a restart.
            anyhow::ensure!(stream.stats().closed, "source shutdown must close the producer");
            anyhow::ensure!(
                stream.snapshot().unwrap().timestamp() == shown.timestamp(),
                "closed paused stream retains its displayed frame"
            );
            let restarted = Demo::new(SourceFormat::Bgra)?;
            anyhow::ensure!(!restarted.stream.stats().closed, "new source must be live");
            anyhow::ensure!(restarted.stream.snapshot().is_some(), "restart has an initial frame");
            anyhow::ensure!(stream.stats().closed, "restart cannot revive the old stream");
            Ok(())
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use native::Demo;
