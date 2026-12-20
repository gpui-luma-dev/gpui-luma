//! The editors use character or byte offsets. AccessKit addresses graphemes
//! within a text run, and GPUI's existing editing operations take UTF-16.
use super::paragraph::{Geometry, at};
use crate::infra::{ElementExt, label::ReadingDirection, popup_placement::LayoutDirection};
use gpui::accesskit::{Rect, TextDirection};
use gpui::{Context, Div, EntityInputHandler, SharedString, Stateful, Window, prelude::*};
use gpui::accesskit::{Action, ActionData, Node, NodeId, TextPosition, TextSelection};
use std::{cell::OnceCell, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

/// The rows a key press on the focused resize grip asks for.
fn resize_key(event: &gpui::KeyDownEvent, rows: usize) -> Option<usize> {
    if event.keystroke.modifiers.modified() {
        return None;
    }
    match event.keystroke.key.as_str() {
        "up" => Some(rows.saturating_sub(1).max(1)),
        "down" => Some(rows.saturating_add(1).min(40)),
        _ => None,
    }
}

pub(super) fn resize_handle<T: 'static>(
    rows: usize,
    label: Option<SharedString>,
    cx: &Context<T>,
    resize: fn(&mut T, usize, &mut Context<T>),
) -> impl FnOnce(Stateful<Div>) -> Stateful<Div> + use<T> {
    let owner = cx.weak_entity();
    move |handle| {
        let keys = owner.clone();
        let mut handle = handle
            .focusable()
            .tab_stop(true)
            .on_key_down(move |event, window, cx| {
                let Some(next) = resize_key(event, rows) else { return };
                let _ = keys.update(cx, |area, cx| resize(area, next, cx));
                window.prevent_default();
                cx.stop_propagation();
            })
            .role(gpui::Role::Splitter)
            .aria_orientation(gpui::Orientation::Horizontal)
            .aria_keyshortcuts("ArrowUp ArrowDown")
            .when_some(label, |handle, name| handle.aria_label(name))
            .aria_numeric_value(rows as f64)
            .aria_numeric_value_step(1.)
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(rows.max(40) as f64);
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            if (action == Action::Increment && rows >= 40) || (action == Action::Decrement && rows <= 1) {
                continue;
            }
            let owner = owner.clone();
            handle = handle.on_a11y_action(action, move |data, _, cx| {
                let next = match (action, data) {
                    (Action::Increment, _) => rows + 1,
                    (Action::Decrement, _) => rows - 1,
                    (Action::SetValue, Some(ActionData::NumericValue(value))) if value.is_finite() => {
                        value.round().clamp(1., 40.) as usize
                    }
                    _ => return,
                };
                let _ = owner.update(cx, |area, cx| resize(area, next, cx));
            });
        }
        handle
    }
}

pub(super) trait Editor: EntityInputHandler {
    fn text_geometry(&self) -> Option<&Geometry>;
    fn editable_value(&self) -> Option<&str>;
}

pub(super) enum Selection {
    Chars(usize, usize),
    Bytes(usize, usize),
}

struct Run {
    id: NodeId,
    start: usize,
    lengths: Vec<u8>,
}

fn character_lengths(line: &str) -> Vec<u8> {
    let mut lengths = Vec::new();
    for cluster in line.graphemes(true) {
        // AccessKit stores lengths in bytes. Preserve every byte even for
        // unusually long combining sequences that cannot fit in one entry.
        if let Ok(len) = u8::try_from(cluster.len()) {
            lengths.push(len);
        } else {
            lengths.extend(cluster.chars().map(|c| c.len_utf8() as u8));
        }
    }
    lengths
}

impl Run {
    fn node(&self, line: &str) -> Node {
        let mut node = Node::new(gpui::Role::TextRun);
        node.set_value(line.to_owned());
        node.set_character_lengths(self.lengths.clone());
        node
    }
}

struct CharacterBounds {
    start: f32,
    end: f32,
    top: f32,
    bottom: f32,
}

fn measure((geometry, scale): &(Geometry, f32), start: usize, end: usize, newline: bool) -> Option<CharacterBounds> {
    // Lean into the grapheme on both sides of a wrap or bidi boundary.
    let first = geometry.layout.caret_bounds(at(start)).ok()?;
    let last = if newline || start == end {
        first
    } else {
        geometry
            .layout
            .caret_bounds(gpui::ParagraphPosition { byte_index: end, affinity: gpui::TextAffinity::Upstream })
            .ok()?
    };
    let origin = geometry.origin;
    Some(CharacterBounds {
        start: f32::from(origin.x + first.left()) * scale,
        end: f32::from(origin.x + last.left()) * scale,
        top: f32::from(origin.y + first.top()) * scale,
        bottom: f32::from(origin.y + first.bottom()) * scale,
    })
}

fn set_geometry(node: &mut Node, cells: &[CharacterBounds], rtl: bool) {
    let Some(first) = cells.first() else { return };
    let left = cells.iter().fold(first.start, |x, c| x.min(c.start).min(c.end));
    let right = cells.iter().fold(first.start, |x, c| x.max(c.start).max(c.end));
    node.set_bounds(Rect { x0: left.into(), x1: right.into(), y0: first.top.into(), y1: first.bottom.into() });
    if !node.character_lengths().is_empty() {
        node.set_character_positions(
            cells.iter().map(|c| if rtl { right - c.start } else { c.start - left }).collect::<Vec<_>>(),
        );
        node.set_character_widths(cells.iter().map(|c| (c.end - c.start).abs()).collect::<Vec<_>>());
    }
}

fn text_runs(
    value: &str,
    measured: Option<&(Geometry, f32)>,
    default_rtl: bool,
    id: impl Fn(usize) -> NodeId,
) -> Vec<(Run, Node)> {
    let measured = measured.filter(|(geometry, _)| geometry.layout.source() == value);
    let mut nodes: Vec<(Run, Node)> = Vec::new();
    let mut start = 0;
    for end in value.match_indices('\n').map(|(i, _)| i + 1).chain(std::iter::once(value.len())) {
        let line = &value[start..end];
        let lengths = character_lengths(line);
        let mut words = line.unicode_word_indices().map(|(byte, _)| start + byte).peekable();
        let mut rtl = match unicode_bidi::get_base_direction_full(line) {
            unicode_bidi::Direction::Rtl => true,
            unicode_bidi::Direction::Ltr => false,
            _ => default_rtl,
        };
        let mut byte = start;
        let mut index = 0;
        let mut continued = false;
        loop {
            let mut run = Run { id: id(nodes.len()), start: byte, lengths: Vec::new() };
            let mut starts = Vec::new();
            let mut cells: Vec<CharacterBounds> = Vec::new();
            // AccessKit word indices are u8, even for long unwrapped lines.
            let mut same_line = true;
            while let Some(&len) = lengths.get(index) {
                let next = byte + usize::from(len);
                let cell = measured.and_then(|m| measure(m, byte, next, value[byte..next].ends_with('\n')));
                let direction = cell.as_ref().filter(|c| c.start != c.end).map_or(rtl, |c| c.start > c.end);
                same_line = cells.last().zip(cell.as_ref()).is_none_or(|(a, b)| a.top == b.top);
                if !run.lengths.is_empty() && (!same_line || rtl != direction || run.lengths.len() == 256) {
                    break;
                }
                rtl = direction;
                if words.next_if_eq(&byte).is_some() {
                    starts.push(run.lengths.len() as u8);
                }
                run.lengths.push(len);
                cells.extend(cell);
                byte = next;
                index += 1;
            }
            let mut node = run.node(&value[run.start..byte]);
            node.set_text_direction(if rtl {
                TextDirection::RightToLeft
            } else {
                TextDirection::LeftToRight
            });
            node.set_word_starts(starts);
            if continued && let Some((previous, previous_node)) = nodes.last_mut() {
                previous_node.set_next_on_line(run.id);
                node.set_previous_on_line(previous.id);
            }
            if cells.len() == run.lengths.len() {
                if cells.is_empty() {
                    cells.extend(measured.and_then(|m| measure(m, end, end, false)));
                }
                set_geometry(&mut node, &cells, rtl);
            }
            nodes.push((run, node));
            if byte == end {
                break;
            }
            continued = same_line;
        }
        start = end;
    }
    nodes
}

fn position(runs: &[Run], byte: usize) -> TextPosition {
    let run = &runs[runs.partition_point(|run| run.start <= byte) - 1];
    let mut offset = run.start;
    let character_index = run
        .lengths
        .iter()
        .take_while(|&&len| {
            offset += usize::from(len);
            offset <= byte
        })
        .count();
    TextPosition { node: run.id, character_index }
}

fn selection(text: &str, runs: &[Run], selection: Selection) -> TextSelection {
    let byte = |index| text.char_indices().nth(index).map_or(text.len(), |(i, _)| i);
    let (anchor, focus) = match selection {
        Selection::Chars(anchor, focus) => (byte(anchor), byte(focus)),
        Selection::Bytes(anchor, focus) => (anchor, focus),
    };
    TextSelection { anchor: position(runs, anchor), focus: position(runs, focus) }
}

fn utf16(text: &str, runs: &[Run], position: TextPosition) -> Option<usize> {
    let run = runs.iter().find(|run| run.id == position.node)?;
    let byte = run.start + run.lengths.get(..position.character_index)?.iter().map(|&n| usize::from(n)).sum::<usize>();
    Some(text.get(..byte)?.encode_utf16().count())
}

fn apply<T: Editor>(
    editor: &mut T,
    action: Action,
    data: &ActionData,
    runs: &[Run],
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let Some(value) = editor.editable_value() else { return };
    match (action, data) {
        (Action::SetTextSelection, ActionData::SetTextSelection(range)) => {
            let (Some(anchor), Some(focus)) = (utf16(value, runs, range.anchor), utf16(value, runs, range.focus))
            else {
                return;
            };
            editor.unmark_text(window, cx);
            editor.set_selected_text_range(anchor..focus, window, cx);
        }
        (Action::SetValue, ActionData::Value(text)) => {
            let end = value.encode_utf16().count();
            editor.replace_text_in_range(Some(0..end), text, window, cx);
        }
        (Action::ReplaceSelectedText, ActionData::Value(text)) => {
            let Some(selected) = editor.selected_text_range(false, window, cx) else {
                return;
            };
            editor.replace_text_in_range(Some(selected.range), text, window, cx);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn accessible<T: Editor>(
    root: Stateful<Div>,
    value: SharedString,
    placeholder: &SharedString,
    label: Option<SharedString>,
    enabled: bool,
    invalid: bool,
    selected: Selection,
    cx: &Context<T>,
) -> Stateful<Div> {
    let listbox = gpui::Element::a11y_role(&root) == Some(gpui::Role::EditableComboBox);
    // Populate the offset map only when the platform requests an accessibility tree.
    let runs = Rc::new(OnceCell::<Vec<Run>>::new());
    // The editor canvas measures the current frame during child prepaint.
    // Capture its scrolled origin after that, before GPUI builds the subtree.
    let measured = Rc::new(OnceCell::new());
    let snapshot = measured.clone();
    let owner = cx.weak_entity();
    let rtl = ReadingDirection::of(cx) == LayoutDirection::RightToLeft;
    let mut root = root
        .on_prepaint(move |_, window, app| {
            if window.is_a11y_active()
                && let Some(editor) = owner.upgrade()
                && let Some(geometry) = editor.read(app).text_geometry()
            {
                let _ = snapshot.set((geometry.clone(), window.scale_factor()));
            }
        })
        .aria_value(value.clone())
        .when(!placeholder.is_empty(), |root| root.aria_placeholder(placeholder.clone()))
        .when_some(label.filter(|name| !name.is_empty()), |root, name| root.aria_label(name));
    if enabled {
        for action in [Action::SetTextSelection, Action::SetValue, Action::ReplaceSelectedText] {
            let owner = cx.weak_entity();
            let runs = runs.clone();
            let snapshot = value.clone();
            root = root.on_a11y_action(action, move |data, window, cx| {
                let Some(data) = data else { return };
                let _ = owner.update(cx, |editor, cx| {
                    if editor.editable_value() == Some(snapshot.as_ref()) {
                        apply(editor, action, data, runs.get().map(Vec::as_slice).unwrap_or_default(), window, cx);
                    }
                });
            });
        }
    }
    root.a11y_synthetic_children(move |tree| {
        if listbox {
            tree.parent_node().set_has_popup(gpui::accesskit::HasPopup::Listbox);
        }
        if !enabled {
            tree.parent_node().set_disabled();
        }
        if invalid {
            tree.parent_node().set_invalid(gpui::accesskit::Invalid::True);
        }
        let nodes = text_runs(&value, measured.get(), rtl, |index| tree.synthetic_node_id(index));
        let mut lines = Vec::with_capacity(nodes.len());
        for (run, node) in nodes {
            tree.push_child(run.id, node);
            lines.push(run);
        }
        tree.parent_node().set_text_selection(selection(&value, &lines, selected));
        let _ = runs.set(lines);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_actions_use_the_existing_input_handler_in_all_four_editors() {
        use crate::controls::text::{parley::ParleyTextField, textarea::TextAreaBuilder, textfield::TextFieldBuilder};
        fn check<T: Editor>(field: gpui::Entity<T>, window: &mut Window, app: &mut gpui::App) {
            field.update(app, |editor, cx| {
                let runs = [Run { id: NodeId(12), start: 0, lengths: character_lengths("a🙂b") }];
                let reversed = selection("a🙂b", &runs, Selection::Chars(2, 1));
                apply(editor, Action::SetTextSelection, &ActionData::SetTextSelection(reversed), &runs, window, cx);
                let selected = editor.selected_text_range(false, window, cx).unwrap();
                assert!(selected.reversed);
                assert_eq!(selected.range, 1..3);
                apply(editor, Action::ReplaceSelectedText, &ActionData::Value("ع".into()), &runs, window, cx);
                assert_eq!(editor.editable_value(), Some("aعb"));
                apply(editor, Action::SetValue, &ActionData::Value("أ".into()), &[], window, cx);
                assert_eq!(editor.editable_value(), Some("أ"));
            });
        }
        let mut app = gpui::TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| gpui::Empty);
        cx.update(|window, app| {
            check(TextFieldBuilder::new("input").value("a🙂b").spawn(app), window, app);
            check(TextAreaBuilder::new("area").value("a🙂b").spawn(app), window, app);
            check(ParleyTextField::new("input-p").value("a🙂b").spawn(app), window, app);
            check(ParleyTextField::new("area-p").rows(3).value("a🙂b").spawn(app), window, app);
        });
    }

    #[test]
    fn grip_reports_the_row_count_and_available_actions() {
        use gpui::{Element, AppContext};
        gpui::TestAppContext::single().update(|app| {
            app.new(|cx: &mut Context<()>| {
                for rows in [1, 3, 40] {
                    let handle = resize_handle(rows, Some("Notes".into()), cx, |_, _, _| {})(gpui::div().id("grip"));
                    assert_eq!(handle.a11y_role(), Some(gpui::Role::Splitter));
                    let mut node = Node::new(gpui::Role::Splitter);
                    handle.write_a11y_info(&mut node);
                    assert_eq!(node.label(), Some("Notes"));
                    assert_eq!(node.numeric_value(), Some(rows as f64));
                    assert_eq!(node.supports_action(Action::Increment), rows < 40);
                    assert_eq!(node.supports_action(Action::Decrement), rows > 1);
                    assert!(node.supports_action(Action::SetValue));
                }
            });
        });
    }

    #[test]
    fn word_indices_count_graphemes_and_do_not_wrap_on_long_lines() {
        let value = format!("e\u{301} cat\n{} dog", "x".repeat(260));
        let nodes = text_runs(&value, None, false, |i| NodeId(i as u64));
        assert_eq!(nodes[0].1.word_starts(), &[0, 2]);
        assert_eq!(nodes[1].1.word_starts(), &[0]);
        assert_eq!(nodes[2].1.word_starts(), &[5]);
        assert_eq!(nodes[1].1.next_on_line(), Some(nodes[2].0.id));
        assert_eq!(nodes[2].1.previous_on_line(), Some(nodes[1].0.id));
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn measured_runs_follow_bidi_wraps_scroll_and_display_scale() {
        use super::super::{parley::test_backend, stacked::StackedLayout};
        use gpui::{point, px};
        let mut app =
            gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, test_backend::backend());
        let (_, cx) = app.add_window_view(|_, _| gpui::Empty);
        cx.update(|window, app| {
            let text = "abc אבג\none two three four five\n";
            let font = window.text_system().resolve_font(&test_backend::font());
            let layout =
                StackedLayout::shape(text, font, px(16.), px(85.), gpui::TextDirection::Auto, window, app).unwrap();
            let origin = point(px(-7.), px(13.));
            let geometry = Geometry { viewport: Default::default(), origin, layout, line_height: px(20.) };
            let nodes = text_runs(text, Some(&(geometry, 2.)), false, |i| NodeId(i as u64));
            assert_eq!(nodes[0].1.value(), Some("abc "));
            assert_eq!(nodes[0].1.bounds().unwrap().x0, -14.);
            assert_eq!(nodes[0].1.text_direction(), Some(TextDirection::LeftToRight));
            assert_eq!(nodes[1].1.value(), Some("אבג\n"));
            assert_eq!(nodes[1].1.text_direction(), Some(TextDirection::RightToLeft));
            assert_eq!(nodes[1].1.character_widths().unwrap().last(), Some(&0.));
            assert_eq!(nodes[0].1.next_on_line(), Some(nodes[1].0.id));
            assert_eq!(nodes[1].1.next_on_line(), None);
            assert!(nodes[3].1.bounds().unwrap().y0 > nodes[2].1.bounds().unwrap().y0);
            assert_eq!(nodes.last().unwrap().1.value(), Some(""));
            for (run, node) in &nodes[..nodes.len() - 1] {
                let positions = node.character_positions().unwrap();
                assert_eq!(positions.len(), run.lengths.len());
                assert!(positions.windows(2).all(|p| p[0] <= p[1]), "{:?} {positions:?}", node.value());
                assert_eq!(node.character_widths().unwrap().len(), positions.len());
            }
        });
    }

    #[test]
    fn reversed_multiline_selection_round_trips_across_engines() {
        let text = "e\u{301}🙂\nع\n";
        let nodes = text_runs(text, None, false, |i| NodeId(i as u64 + 1));
        assert_eq!(nodes[0].1.character_lengths(), &[3, 4, 1]);
        let runs: Vec<_> = nodes.into_iter().map(|(run, _)| run).collect();
        let backwards = selection(text, &runs, Selection::Chars(5, 2));
        assert_eq!(backwards, selection(text, &runs, Selection::Bytes(10, 3)));
        assert_eq!(utf16(text, &runs, backwards.anchor), Some(6));
        assert_eq!(utf16(text, &runs, backwards.focus), Some(2));
        assert_eq!(position(&runs, text.len()), TextPosition { node: NodeId(3), character_index: 0 });
        for (node, index) in [(1, 99), (4, 0)] {
            assert_eq!(utf16(text, &runs, TextPosition { node: NodeId(node), character_index: index }), None);
        }
    }
}
