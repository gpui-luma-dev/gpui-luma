//! Shared paragraph layout, visual cursor movement and painting.
use gpui::{
    Bounds, FontId, FontRun, Hsla, ParagraphPosition, ParagraphShapeOptions, Pixels, PlatformParagraphLayout, Point,
    SharedString, TextAffinity, TextDirection, VisualDirection, Window, ContentMask, fill, point, px, size,
};
use std::{ops::Range, sync::Arc};
use anyhow::Result;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn visual_target(
    layout: &dyn PlatformParagraphLayout,
    anchor: ParagraphPosition,
    caret: ParagraphPosition,
    direction: VisualDirection,
    extend: bool,
) -> Option<ParagraphPosition> {
    if anchor.byte_index != caret.byte_index && !extend {
        let a = layout.caret_bounds(anchor).ok()?;
        let b = layout.caret_bounds(caret).ok()?;
        return Some(if (a.left() <= b.left()) == matches!(direction, VisualDirection::Left) {
            anchor
        } else {
            caret
        });
    }
    layout.move_visual(caret, direction).ok()
}

pub(super) fn single_line_layout(
    window: &Window,
    text: SharedString,
    font_id: FontId,
    font_size: Pixels,
    direction: TextDirection,
    viewport: Pixels,
    measured: &mut Option<Pixels>,
) -> Result<Arc<dyn PlatformParagraphLayout>> {
    let system = window.text_system();
    let runs = if text.is_empty() {
        Vec::new()
    } else {
        vec![FontRun { len: text.len(), font_id }]
    };
    let options = ParagraphShapeOptions::default().with_direction(direction);
    let width = viewport.max(px(1.));
    let content = match *measured {
        Some(width) => width,
        None => {
            let width = system.paragraph_content_widths_with_options(text.clone(), font_size, &runs, &options)?.1;
            *measured = Some(width);
            width
        }
    };
    let layout_width = if content <= width {
        width
    } else {
        (content + px(1.)).ceil()
    };
    system.layout_paragraph_with_options(text, font_size, &runs, &options, layout_width)
}

pub(super) fn at(byte_index: usize) -> ParagraphPosition {
    ParagraphPosition { byte_index, affinity: TextAffinity::Downstream }
}

/// Whether an arrow or delete key acts on a word, and whether it acts on the whole line.
/// Command is the line key on macOS; elsewhere Control is a word key.
pub(super) fn key_units(modifiers: gpui::Modifiers, mac: bool) -> (bool, bool) {
    (modifiers.alt || (!mac && modifiers.control), mac && modifiers.platform)
}

/// Whether Home and End go to the ends of the whole text instead of the line: with Control, except on
/// macOS, where Command-Up and Command-Down do.
pub(super) fn home_end_spans_text(modifiers: gpui::Modifiers, mac: bool) -> bool {
    !mac && modifiers.control
}

pub(super) fn previous_grapheme(text: &str, index: usize) -> usize {
    text.grapheme_indices(true).rev().find(|(start, _)| *start < index).map_or(0, |(start, _)| start)
}

pub(super) fn next_grapheme(text: &str, index: usize) -> usize {
    text.grapheme_indices(true).find(|(start, _)| *start > index).map_or(text.len(), |(start, _)| start)
}

fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// Start of the word before `index` (skipping separators), as on macOS Option-Left.
pub(super) fn previous_word(text: &str, index: usize) -> usize {
    text.split_word_bound_indices()
        .rev()
        .find(|(start, segment)| *start < index && is_word(segment))
        .map_or(0, |(start, _)| start)
}

/// End of the word after `index` (skipping separators), as on macOS Option-Right.
pub(super) fn next_word(text: &str, index: usize) -> usize {
    text.split_word_bound_indices()
        .find(|(start, segment)| start + segment.len() > index && is_word(segment))
        .map_or(text.len(), |(start, segment)| start + segment.len())
}

/// The word (or separator run) containing `index`, for double-click.
pub(super) fn word_at(text: &str, index: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .find(|(start, segment)| index < start + segment.len())
        .or_else(|| text.split_word_bound_indices().next_back())
        .map_or(0..0, |(start, segment)| start..start + segment.len())
}

#[derive(Clone)]
pub(super) struct Geometry {
    /// Visible text area inside the padding.
    pub(super) viewport: Bounds<Pixels>,
    /// Window position of the layout's local origin (scroll applied).
    pub(super) origin: Point<Pixels>,
    pub(super) layout: Arc<dyn PlatformParagraphLayout>,
    /// Unit of drag autoscroll.
    pub(super) line_height: Pixels,
}

impl Geometry {
    /// Logical ends of the visual line holding the caret.
    ///
    /// A row is a contiguous logical range, but with mixed directions its visual
    /// edges need not be its logical ends (in `abc אבג` the right edge is inside
    /// the text), so the ends are found by binary search over the character
    /// boundaries for the first and last caret on the row.
    pub(super) fn line_bounds(&self, caret: ParagraphPosition) -> Option<Range<usize>> {
        let layout = &self.layout;
        let text = layout.source();
        let row = layout.caret_bounds(caret).ok()?.center().y;
        let boundaries: Vec<usize> = text.char_indices().map(|(index, _)| index).chain([text.len()]).collect();
        let row_of = |byte_index: usize, affinity| {
            layout
                .caret_bounds(ParagraphPosition { byte_index, affinity })
                .map_or(px(f32::MAX), |caret| caret.center().y)
        };
        // Rows hold increasing logical ranges, so a caret's row rises with its index.
        let first = boundaries.partition_point(|index| row_of(*index, TextAffinity::Downstream) < row - px(0.5));
        let after = boundaries.partition_point(|index| row_of(*index, TextAffinity::Upstream) <= row + px(0.5));
        let last = boundaries.len() - 1;
        let start = first.min(last);
        Some(boundaries[start]..boundaries[after.saturating_sub(1).clamp(start, last)])
    }

    /// Move by one displayed row without losing the desired x on shorter rows.
    pub(super) fn vertical_target(
        &self,
        caret: ParagraphPosition,
        preferred: Option<Pixels>,
        down: bool,
    ) -> Option<(ParagraphPosition, Pixels)> {
        let rect = self.layout.caret_bounds(caret).ok()?;
        let x = preferred.unwrap_or(rect.left());
        let y = if down {
            rect.bottom() + px(1.)
        } else {
            rect.top() - px(1.)
        };
        let position = if y < px(0.) {
            at(0)
        } else if y >= self.layout.size().height {
            at(self.layout.source().len())
        } else {
            self.layout.hit_test(point(x, y)).ok()?
        };
        Some((position, x))
    }

    /// Keep the caret in view on the scroll axis, using the same origin for paint, IME and pointer hits.
    pub(super) fn prepare(
        layout: Arc<dyn PlatformParagraphLayout>,
        viewport: Bounds<Pixels>,
        line_height: Pixels,
        scroll: &mut Pixels,
        reveal: Option<ParagraphPosition>,
        multiline: bool,
    ) -> (Self, Pixels) {
        let (content, visible) = if multiline {
            (layout.size().height, viewport.size.height)
        } else {
            (layout.size().width, viewport.size.width)
        };
        let max_scroll = (content - visible).max(px(0.0));
        *scroll = (*scroll).clamp(px(0.0), max_scroll);
        if let Some(position) = reveal
            && let Ok(caret) = layout.caret_bounds(position)
        {
            let padding = if multiline {
                px(0.0)
            } else {
                px(24.0).min(visible / 2.0)
            };
            let (near, far) = if multiline {
                (caret.top(), caret.bottom())
            } else {
                (caret.left(), caret.right())
            };
            let (near, far) = (near - *scroll, far - *scroll);
            if near < padding {
                *scroll -= padding - near;
            } else if far > visible - padding {
                *scroll += far - (visible - padding);
            }
            *scroll = (*scroll).clamp(px(0.0), max_scroll);
        }
        let origin = if multiline {
            point(viewport.left(), viewport.top() - *scroll)
        } else {
            point(viewport.left() - *scroll, viewport.top() + (viewport.size.height - layout.size().height) / 2.0)
        };
        let geometry = Geometry { viewport, origin, layout, line_height };
        (geometry, max_scroll)
    }

    pub(super) fn bounds_for_range(&self, range: Range<usize>, caret: ParagraphPosition) -> Option<Bounds<Pixels>> {
        let start = if range.start == caret.byte_index {
            caret
        } else {
            at(range.start)
        };
        let caret = self.layout.caret_bounds(start).ok()?;
        let rect = if range.is_empty() {
            caret
        } else {
            self.layout.selection_bounds(start, at(range.end)).ok()?.first().copied().unwrap_or(caret)
        };
        Some(Bounds::new(self.origin + rect.origin, rect.size))
    }
}

/// Paint the glyphs near `visible`, skipping the rest of a long text. As
/// `gpui::paint_paragraph`, which paints every glyph.
fn paint_visible(
    layout: &dyn PlatformParagraphLayout,
    origin: Point<Pixels>,
    visible: Bounds<Pixels>,
    color_for_index: impl Fn(usize) -> Hsla,
    window: &mut Window,
) -> Result<()> {
    let font_size = layout.font_size();
    let margin = font_size * 2.0;
    let (left, right) = (visible.left() - margin, visible.right() + margin);
    let (top, bottom) = (visible.top() - margin, visible.bottom() + margin);
    for run in layout.runs() {
        for glyph in &run.glyphs {
            let position = origin + glyph.position;
            if position.x < left || position.x > right || position.y < top || position.y > bottom {
                continue;
            }
            if glyph.is_emoji {
                window.paint_emoji(position, run.font_id, glyph.id, font_size)?;
            } else {
                window.paint_glyph(position, run.font_id, glyph.id, font_size, color_for_index(glyph.index))?;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct TextPaint {
    selection_background: Hsla,
    selection_foreground: Hsla,
    pub(super) foreground: Hsla,
    caret: Hsla,
    caret_width: f32,
    composition_underline_width: f32,
}

impl TextPaint {
    pub(super) fn read(resolved: &crate::style::lss::Resolved) -> Self {
        use crate::style::PartRead;
        let root = resolved.root();
        Self {
            foreground: root.color("foreground"),
            selection_background: root.color("selection_background"),
            selection_foreground: root.color("selection_foreground"),
            caret: root.color("caret"),
            caret_width: root.number("caret_width"),
            composition_underline_width: crate::theme::stylesheet::SharedGeometry::sdk().composition_underline_width,
        }
    }

    pub(super) fn draw(
        &self,
        geometry: &Geometry,
        anchor: ParagraphPosition,
        caret: ParagraphPosition,
        marked: Option<Range<usize>>,
        caret_visible: bool,
        window: &mut Window,
    ) {
        let selected = anchor.byte_index.min(caret.byte_index)..anchor.byte_index.max(caret.byte_index);
        let layout = geometry.layout.as_ref();
        let origin = geometry.origin;
        window.with_content_mask(Some(ContentMask { bounds: geometry.viewport }), |window| {
            if let Ok(rects) = layout.selection_bounds(anchor, caret) {
                for rect in rects {
                    window.paint_quad(fill(Bounds::new(origin + rect.origin, rect.size), self.selection_background));
                }
            }
            let color = |index: usize| -> Hsla {
                if selected.contains(&index) {
                    self.selection_foreground
                } else {
                    self.foreground
                }
            };
            if let Err(error) = paint_visible(layout, origin, geometry.viewport, color, window) {
                eprintln!("Text field paint: {error:#}");
            }
            if let Some(marked) = &marked {
                let thickness = px(self.composition_underline_width.max(1.0));
                // A composition can span a selection boundary, rows and different scripts.
                let mut start = marked.start;
                for end in [selected.start, selected.end, marked.end] {
                    let end = end.min(marked.end);
                    if end <= start {
                        continue;
                    }
                    if let Ok(rects) = layout.selection_bounds(at(start), at(end)) {
                        let underline = gpui::UnderlineStyle { thickness, color: Some(color(start)), wavy: false };
                        for rect in rects {
                            if rect.bottom() + origin.y > geometry.viewport.top()
                                && rect.top() + origin.y < geometry.viewport.bottom()
                            {
                                window.paint_underline(
                                    origin + point(rect.left(), rect.bottom() - thickness),
                                    rect.size.width,
                                    &underline,
                                );
                            }
                        }
                    }
                    start = end;
                }
            }
            if caret_visible
                && selected.is_empty()
                && let Ok(rect) = layout.caret_bounds(caret)
            {
                window.paint_quad(fill(
                    Bounds::new(
                        point(
                            (origin.x + rect.left()).min(geometry.viewport.right() - px(self.caret_width)),
                            origin.y + rect.top(),
                        ),
                        size(px(self.caret_width), rect.size.height),
                    ),
                    self.caret,
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::key_units;
    use gpui::Modifiers;

    #[test]
    fn control_is_a_word_key_off_macos_and_command_a_line_key_on_it() {
        let control = Modifiers { control: true, ..Default::default() };
        let platform = Modifiers { platform: true, ..Default::default() };
        let alt = Modifiers { alt: true, ..Default::default() };
        for (modifiers, mac, expected) in [
            (control, false, (true, false)),
            (control, true, (false, false)),
            (platform, false, (false, false)),
            (platform, true, (false, true)),
            (alt, false, (true, false)),
            (alt, true, (true, false)),
        ] {
            assert_eq!(key_units(modifiers, mac), expected, "{modifiers:?} mac={mac}");
        }
    }
}
