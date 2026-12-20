mod control;
mod model;
mod state;
mod template;
pub(crate) mod theme;
mod values;

pub use control::{TextArea, TextAreaDrag, TextAreaEvent};
pub use model::{TextAreaBuilder, TextAreaLineMetric, TextAreaModel, TextAreaRenderModel, Validator};
pub use state::TextAreaState;
pub use template::{
    TextAreaClickHandler, TextAreaHoverHandler, TextAreaKeyDownHandler, TextAreaMouseDownHandler,
    TextAreaMouseMoveHandler, TextAreaMouseUpHandler, TextAreaDragMoveHandler, TextAreaTemplate, TextAreaContent,
    TextAreaTemplateHandlers, ThemedTextAreaTemplate, default_textarea_template,
};
pub use theme::{TextAreaPalette, TextAreaTheme, default_textarea_theme};

/// Start a multiline text area.
pub fn new(id: impl Into<gpui::SharedString>) -> TextAreaBuilder {
    TextAreaBuilder::new(id)
}

mod callback;
pub use callback::TextAreaEventExt;
