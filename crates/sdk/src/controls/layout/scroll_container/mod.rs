//! Styled viewport plus scrollbar host.

mod control;
mod model;
mod template;
pub(crate) use template::AUTO_HIDE_TIMEOUT;

pub use control::ScrollContainer;
pub use model::{ScrollbarAutoHideActivate, ScrollbarPlacement, ScrollbarSide, ScrollbarVisibility};

mod motion;
pub(crate) use motion::ScrollMotion;

pub use model::ScrollContainerMotion;
