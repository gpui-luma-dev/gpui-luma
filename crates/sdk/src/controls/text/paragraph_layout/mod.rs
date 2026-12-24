//! Paragraph layout for the text controls: wrapping, hit testing, carets, visual movement and
//! selection over GPUI's flat line shaping.
//!
//! Lines follow logical order and each paragraph's base direction sets its start edge. There is no
//! paragraph-level bidirectional reordering beyond what the platform does within a shaped line.
// Adapted from xgpui 9.0.1 (`src/text_system/paragraph.rs`), Apache-2.0.
use std::{collections::HashMap, sync::Arc};

use anyhow::Result;
use gpui::{Bounds, FontId, FontRun, Pixels, Point, ShapedRun, SharedString, Size, TextRun, Window, px};

mod fallback;

pub(super) use fallback::Shape;

/// Base direction of a paragraph: its start edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// Use the first strong directional character, or left-to-right if there is none.
    #[default]
    Auto,
    /// Left-to-right base direction.
    LeftToRight,
    /// Right-to-left base direction.
    RightToLeft,
}

/// Side of a logical boundary at a wrap or direction transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextAffinity {
    /// Position associated with the preceding logical cluster.
    Upstream,
    /// Position associated with the following logical cluster.
    Downstream,
}

/// Paragraph-relative UTF-8 position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParagraphPosition {
    pub byte_index: usize,
    pub affinity: TextAffinity,
}

/// Physical horizontal movement, independent of logical text direction.
#[derive(Clone, Copy, Debug)]
pub(crate) enum VisualDirection {
    Left,
    Right,
}

/// Immutable paragraph paint and interaction data, all in paragraph-local pixels.
pub(crate) trait ParagraphLayout: Send + Sync {
    fn source(&self) -> &str;
    fn font_size(&self) -> Pixels;
    /// Includes the allocated wrapping width.
    fn size(&self) -> Size<Pixels>;
    /// Glyphs in visual paint order; indices are logical UTF-8 offsets.
    fn runs(&self) -> &[ShapedRun];
    fn hit_test(&self, point: Point<Pixels>) -> Result<ParagraphPosition>;
    /// A one-pixel caret; invalid positions return an error.
    fn caret_bounds(&self, position: ParagraphPosition) -> Result<Bounds<Pixels>>;
    fn move_visual(&self, position: ParagraphPosition, direction: VisualDirection) -> Result<ParagraphPosition>;
    /// Possibly discontiguous selection rectangles.
    fn selection_bounds(&self, anchor: ParagraphPosition, focus: ParagraphPosition) -> Result<Vec<Bounds<Pixels>>>;
}

/// Shape one paragraph in one font.
pub(super) fn shape(
    text: &str,
    font_id: FontId,
    font_size: Pixels,
    direction: TextDirection,
    window: &Window,
) -> Result<Shape> {
    let system = window.text_system();
    let runs = if text.is_empty() {
        Vec::new()
    } else {
        vec![FontRun { len: text.len(), font_id }]
    };
    fallback::shape_paragraph(text, font_size, &runs, direction, |text, size, runs| {
        let runs: Vec<TextRun> = runs
            .iter()
            .filter_map(|run| {
                let font = system.get_font_for_id(run.font_id)?;
                Some(TextRun { len: run.len, font, ..Default::default() })
            })
            .collect();
        system.layout_line(text, size, &runs, None)
    })
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    text: SharedString,
    font_id: FontId,
    font_size: u32,
    direction: TextDirection,
}

struct Entry {
    shape: Shape,
    /// The last reflow, by width.
    layout: Option<(Pixels, Arc<dyn ParagraphLayout>)>,
}

/// One control's shaped paragraphs, so an edit reshapes only the lines that changed.
#[derive(Default)]
pub(super) struct LayoutCache {
    previous: HashMap<Key, Entry>,
    current: HashMap<Key, Entry>,
}

impl LayoutCache {
    /// Start a pass: entries the pass does not use are dropped by the next one.
    pub(super) fn begin(&mut self) {
        self.previous = std::mem::take(&mut self.current);
    }

    fn entry(
        &mut self,
        text: &str,
        font_id: FontId,
        font_size: Pixels,
        direction: TextDirection,
        window: &Window,
    ) -> Result<&mut Entry> {
        let key = Key { text: text.to_owned().into(), font_id, font_size: f32::from(font_size).to_bits(), direction };
        if !self.current.contains_key(&key) {
            let entry = match self.previous.remove(&key) {
                Some(entry) => entry,
                None => Entry { shape: shape(text, font_id, font_size, direction, window)?, layout: None },
            };
            self.current.insert(key.clone(), entry);
        }
        self.current.get_mut(&key).ok_or_else(|| anyhow::anyhow!("paragraph was not cached"))
    }

    /// The width of the widest hard line.
    pub(super) fn content_width(
        &mut self,
        text: &str,
        font_id: FontId,
        font_size: Pixels,
        direction: TextDirection,
        window: &Window,
    ) -> Result<Pixels> {
        Ok(self.entry(text, font_id, font_size, direction, window)?.shape.content_widths()?.1)
    }

    pub(super) fn layout(
        &mut self,
        text: &str,
        font_id: FontId,
        font_size: Pixels,
        direction: TextDirection,
        width: Pixels,
        window: &Window,
    ) -> Result<Arc<dyn ParagraphLayout>> {
        let width = width.max(px(0.));
        let entry = self.entry(text, font_id, font_size, direction, window)?;
        if let Some((cached, layout)) = &entry.layout
            && *cached == width
        {
            return Ok(layout.clone());
        }
        let layout = entry.shape.layout(width)?;
        entry.layout = Some((width, layout.clone()));
        Ok(layout)
    }
}
