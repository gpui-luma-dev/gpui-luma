//! The Parley text field lives in the SDK (`xgpui_luma::controls::parley_text`); the lab keeps its Radix and Shadcn
//! builders (`looks`) and the page that shows it.

pub use xgpui_luma::controls::parley_text::*;

#[allow(dead_code)] // Mirrors the look crates (they take these builders over); the lab page uses one look.
pub mod looks;
pub(crate) mod page;
