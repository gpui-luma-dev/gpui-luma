//! A text field and text area edited through GPUI's paragraph API.
//!
//! Chrome and colors come from Luma's text field look (`TextFieldTheme`), as the
//! SDK `TextField` resolves them; text layout, hit testing, carets, selection and
//! visual movement come from the application's paragraph backend. The
//! control also supports the native paragraph fallback.
//!
//! Positions are byte offsets with an affinity, so carets sit on cluster
//! boundaries and keep their side at direction changes. Deletion removes whole
//! grapheme clusters. Left/Right move visually.
//!
//! One line (the default) scrolls sideways and Enter submits. With
//! [`rows(n)`](ParleyTextFieldBuilder::rows) it is a text area: Parley wraps lines at the
//! control width, Enter inserts a line break (stored and reported as `\n`),
//! Up/Down keep the caret's horizontal
//! position, Home/End go to the visual line's ends and the content scrolls
//! vertically.
use crate::infra::label::UiText;
use std::{cell::Cell, ops::Range, sync::Arc, time::Duration};

use anyhow::Result;

use gpui::{
    Div, DragMoveEvent, Entity, Role, Subscription, Stateful, AnyElement, App, Bounds, ClipboardItem, Context,
    ElementInputHandler, EntityInputHandler, EventEmitter, DispatchPhase, FocusHandle, Focusable, Font, FontId,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParagraphPosition, Pixels,
    PlatformParagraphLayout, Point, Render, SharedString, ScrollEvent, Task, TextAffinity, TextDirection,
    UTF16Selection, VisualDirection, Window, canvas, div, point, prelude::*, px,
};

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    controls::{
        button::ControlIcon,
        scrollbar::{Scrollbar, ScrollbarEvent, ScrollbarOrientation},
        text::DEFAULT_MAX_CLIPBOARD_PASTE_BYTES,
        textfield::{TextFieldState, TextFieldTheme, Validator},
    },
    infra::attachments::{AttachmentHost, AttachmentTarget},
    interaction::{PointerFocusPolicy, ScrollBoundaryPolicy, ScrollInteraction, WheelFocusScope, WheelScrollPolicy},
    style::lss::{Overrides, PartId, Prop, Resolved},
    theme::InteractionState,
};

const CARET_BLINK: Duration = Duration::from_millis(500);

const CARET_PAUSE: Duration = Duration::from_millis(300);

/// Drag autoscroll interval and fastest speed in lines per tick, as the SDK text area.
const AUTOSCROLL_TICK: Duration = Duration::from_millis(33);

const AUTOSCROLL_MAX_LINES: f32 = 6.0;

/// Semantic events, named as the SDK's `TextFieldEvent` and `TextAreaEvent`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParleyTextFieldEvent {
    /// The text changed; line breaks are `\n`.
    ValueChanged {
        value: String,
    },
    /// Focus left and the user had changed the value since it gained focus (or since the last `Submit`). Enter in a
    /// one-line field reports `Submit` instead; leaving after that without further edits reports nothing.
    Commit {
        value: String,
    },
    /// Enter in a one-line field.
    Submit {
        value: String,
    },
    FocusChanged {
        focused: bool,
    },
    /// The pointer entered or left the field (never while it is disabled).
    HoverChanged {
        hovered: bool,
    },
}

/// Builder options with the SDK `TextFieldBuilder`'s meanings.
#[derive(Clone)]
pub(super) struct Options {
    pub prefix_icon: Option<ControlIcon>,
    pub tab_stop: bool,
    pub compact: bool,
    pub full_width: bool,
    pub clean_on_escape: bool,
    pub select_all_on_tab_focus: bool,
    pub propagate_home_end_to_parent: bool,
    pub max_clipboard_paste_bytes: Option<usize>,
    pub allow_tab_character: bool,
    /// Testing aid: the text and background swapped, for contrast.
    pub invert_colors: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prefix_icon: None,
            tab_stop: true,
            compact: false,
            full_width: false,
            clean_on_escape: false,
            select_all_on_tab_focus: false,
            propagate_home_end_to_parent: false,
            max_clipboard_paste_bytes: Some(DEFAULT_MAX_CLIPBOARD_PASTE_BYTES),
            allow_tab_character: false,
            invert_colors: false,
        }
    }
}

pub struct ParleyTextField {
    id: SharedString,
    theme: Arc<dyn TextFieldTheme>,
    /// Draws the chrome (a one-line field's, or a text area's) around the text.
    template: Arc<dyn ParleyFieldTemplate>,
    font: Font,
    /// Visible lines of a text area; `None` for a one-line field. A drag on the resize handle changes it.
    rows: Option<usize>,
    /// A resize drag in progress: where the pointer started (window y) and the rows then.
    resize: Option<(f32, usize)>,
    /// A text area's vertical scrollbar; `None` for a one-line field. It shows while the text overflows.
    scrollbar: Option<Entity<Scrollbar>>,
    /// Whether the text overflows its viewport, as of the last layout: the scrollbar and its gutter show.
    scrollable: bool,
    /// The furthest the text scrolls, as of the last layout, so the wheel knows whether it moved the text.
    max_scroll: Pixels,
    /// What the scrollbar was last told, so it is updated only when it changes: (content, visible, scroll, enabled).
    scrollbar_sync: Option<(Pixels, Pixels, Pixels, bool)>,
    /// Wheel settings, as the SDK text area's: eligibility, boundary and which focus counts.
    scroll_interaction: ScrollInteraction,
    /// Whether a pointer press in a text area takes keyboard focus. A one-line field always does.
    pointer_focus: PointerFocusPolicy,
    _scrollbar_subscription: Option<Subscription>,
    /// Base direction of every line; `Auto` takes each line's first strong character.
    direction: TextDirection,
    /// The text system honors `direction` (any paragraph layout: the native
    /// fallback uses it for each line's start edge); set when laid out.
    honors_direction: bool,
    enabled: bool,
    options: Options,
    invalid: bool,
    /// Role, tooltip and description storage, as the SDK text field's.
    attachments: AttachmentHost,
    /// The value when the field gained focus or last submitted, while focused; `Commit` compares against it.
    value_to_commit: Option<String>,
    change_count: usize,
    submit_count: usize,
    focus_count: usize,
    blur_count: usize,
    validator: Option<Validator>,
    aria_label: Option<UiText>,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    /// The edit group the last edit belongs to, while it can still grow.
    group: Option<EditGroup>,
    /// Source text; a text area stores line breaks as [`LINE_SEPARATOR`].
    value: String,
    /// Bumped on every text change; keys the one-line width cache.
    revision: u64,
    /// One-line content width for (revision, font, font size), measured once per
    /// text change rather than on every frame.
    measured: Cell<Option<(u64, FontId, Pixels, Pixels)>>,
    placeholder: UiText,
    /// Horizontal caret position kept across Up/Down, in layout coordinates.
    preferred_x: Option<Pixels>,
    anchor: ParagraphPosition,
    caret: ParagraphPosition,
    marked: Option<Range<usize>>,
    focus: FocusHandle,
    focused: bool,
    hovered: bool,
    dragging: bool,
    /// Last pointer position of a drag, for autoscroll while it is held past an edge.
    drag_position: Option<Point<Pixels>>,
    autoscroll_epoch: usize,
    autoscroll_task: Task<()>,
    overrides: Overrides,
    scroll: Pixels,
    reveal_caret: bool,
    caret_visible: bool,
    caret_epoch: usize,
    caret_task: Task<()>,
    geometry: Option<Geometry>,
    layout_error: Option<String>,
}

impl EventEmitter<ParleyTextFieldEvent> for ParleyTextField {}

impl AttachmentTarget for ParleyTextField {
    fn attachments(&self) -> &AttachmentHost {
        &self.attachments
    }

    fn attachments_mut(&mut self) -> &mut AttachmentHost {
        &mut self.attachments
    }
}

mod builder;
mod callback;
mod control;
mod editing;
mod ime;
mod input;
mod layout;
mod render;
mod text;

mod template;

use super::stacked::{StackedLayout, normalize as multi_line};
use editing::{EditGroup, Snapshot};
use text::*;
use super::paragraph::{
    at, previous_grapheme, next_grapheme, previous_word, next_word, word_at, home_end_spans_text, key_units, Geometry,
};

pub use builder::ParleyTextFieldBuilder;
pub use callback::ParleyTextFieldEventExt;

pub use template::{
    AreaChrome, AreaHandlers, AreaResizeDrag, FieldChrome, FieldHandlers, ParleyFieldTemplate,
    ThemedParleyFieldTemplate, static_content,
};

#[cfg(all(test, feature = "test-support"))]
pub(in crate::controls) mod test_backend;

#[cfg(all(test, feature = "test-support"))]
mod tests;

#[cfg(all(test, feature = "test-support"))]
mod sdk_parity_tests;

/// What the Parley field reads of its resolved style (#433).
#[derive(Clone)]
pub(super) struct Face {
    pub(super) opacity: f32,
    pub(super) background: gpui::Hsla,
    pub(super) paint: crate::controls::text::paragraph::TextPaint,
    pub(super) border: gpui::Hsla,
    pub(super) focus_border: gpui::Hsla,
    pub(super) placeholder: gpui::Hsla,
    pub(super) shadow: Option<Vec<gpui::BoxShadow>>,
    pub(super) typography: crate::theme::LumaTextStyle,
    pub(super) font_family: SharedString,
    pub(super) min_height: f32,
    pub(super) padding_x: f32,
    pub(super) padding_y: f32,
    pub(super) radius: f32,
    pub(super) border_width: f32,
}

impl Face {
    fn read(resolved: &Resolved) -> Self {
        use crate::style::PartRead;
        let root = resolved.root();
        Self {
            opacity: root.opacity(),
            background: root.color("background"),
            paint: crate::controls::text::paragraph::TextPaint::read(resolved),
            border: root.color("border"),
            focus_border: root.color("focus_border"),
            placeholder: root.color("placeholder"),
            shadow: root.box_shadow_opt(),
            typography: crate::controls::text::input_typography(root),
            font_family: root.font_family_name(),
            min_height: root.height().unwrap_or(0.0),
            padding_x: root.number("padding_x"),
            padding_y: root.number("padding_y"),
            radius: root.radius().unwrap_or(0.0),
            border_width: root.number("border_width"),
        }
    }
}
