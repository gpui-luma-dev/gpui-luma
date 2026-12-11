//! The develop engine: RAW decode, color math and the GPU pipeline.
//!
//! Boundary: nothing here depends on `xgpui-luma` or on GPUI types except `present`, the one adapter
//! onto `xgpui-gpu-interop`. The rest takes plain data in and renders into a `wgpu::Texture`, so the
//! module can become its own crate (`xgpui-imaging`) without touching the app.
//!
//! Spike limits, each marked where it lives: single DNG calibration (D65 matrix), Malvar-He-Cutler
//! demosaic (bilinear stays selectable for comparison), box-filtered mips with plain trilinear
//! minification, per-channel contrast, an extended-Reinhard display transform.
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
pub mod noise;
pub mod present;

#[cfg(test)]
mod tests;
