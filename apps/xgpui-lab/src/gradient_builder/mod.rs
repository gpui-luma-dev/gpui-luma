//! Gradient Builder demo (Gradients / Mesh / Freeform tabs).
//!
//! # Layout
//!
//! - `builder.rs` + `builder/`: the `GradientBuilder` view: state, editing,
//!   inspector UI and preview selection. Its module doc has the per-tab map.
//! - `paint/`: CPU rasterizers and geometry for each tab, taking encoded
//!   colors (`PaintPoint`, `(f32, Hsla)` stops).
//! - `color_field/`: the Freeform GPU field model and its Metal shader.
//! - `encode.rs`: the only place source colors become paint inputs.
//! - `color.rs`: color formatting and interpolation helpers.
//!
//! # Color flow
//!
//! ```text
//! source ColorValue (stop_colors, points, background; unclipped)
//!   → image adjustments (GradientBuilder::render_points / render_background)
//!   → encode.rs (encode / encode_points / encode_stops, per OutputSpace)
//!   → CPU raster or GPU shader in the selected output space (sRGB or Display P3)
//! ```
//!
//! Freeform code: `builder/freeform/` (start at its `mod.rs`),
//! `paint/freeform.rs`, `color_field/`.

mod builder;
mod color_field;
mod color;
mod encode;
pub(crate) mod fit_texture;
mod paint;
pub(crate) mod preview;
pub(crate) mod toolbar;

pub(crate) use builder::{APP, MeshOutput};
pub(crate) use encode::{OutputSpace, encode_rgba};
pub(crate) use paint::ImageAdjustments;
