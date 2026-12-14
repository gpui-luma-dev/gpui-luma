//! The develop engine: RAW decode, color math and the GPU pipeline.
//!
//! Boundary: nothing here depends on `xgpui-luma` or on GPUI types except `present`, the one adapter
//! onto `xgpui-gpu-interop`. The rest takes plain data in and renders into a `wgpu::Texture`, so the
//! module can become its own crate (`xgpui-imaging`) without touching the app.
//!
//! Pipeline, in order: `decode` (rawler) reads the sensor mosaic; `denoise` cleans it with the file's
//! `noise` model; `gpu` demosaics it (Malvar-He-Cutler, bilinear for comparison) into a camera-RGB
//! working texture with mips; the display pass (`gpu/display`, shaders in `shaders/`) applies lens
//! correction (`lens`), the crop and rotation (`geometry`), white balance and the grade
//! (`adjust`, `grading`, `color`), and the base curve, into a linear Display P3 target. The
//! `histogram` counts that same image.
//!
//! Known limits: DNG color matrices only (dual illuminant), 2x2 Bayer sensors, the lens correction is
//! the DNG `WarpRectilinear` opcode only, and orientation is read from DNG files alone.
pub mod adjust;
pub mod capture;
pub mod color;
pub mod decode;
pub mod denoise;
pub mod dehaze;
pub mod geometry;
pub mod gpu;
pub mod grading;
pub mod histogram;
pub mod lens;
pub mod mask;
pub mod noise;
pub mod present;

#[cfg(test)]
mod tests;
