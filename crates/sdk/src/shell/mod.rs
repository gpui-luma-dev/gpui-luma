pub mod title_bar;

#[cfg(any(test, feature = "test-support"))]
pub use title_bar::assert_faces_centered_in_title_bar;
pub use title_bar::{TITLE_BAR_HEIGHT, TITLE_BAR_LEFT_PADDING, TitleBar, is_left_mouse_down};
