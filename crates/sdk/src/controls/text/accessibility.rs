//! The editors use character or byte offsets. AccessKit addresses graphemes
//! within a text run, and GPUI's existing editing operations take UTF-16.
use gpui::{Context, Div, EntityInputHandler, SharedString, Stateful, Window, prelude::*};
use gpui::accesskit::{Action, ActionData, Node, NodeId, TextPosition, TextSelection};
use std::{cell::OnceCell, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn resize_key(event: &gpui::KeyDownEvent, rows: usize) -> Option<usize> {
    let key = &event.keystroke;
    if key.modifiers != (gpui::Modifiers { alt: true, shift: true, ..Default::default() }) {
        return None;
    }
    match key.key.as_str() {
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
        let mut handle = handle
            .role(gpui::Role::Splitter)
            .aria_orientation(gpui::Orientation::Horizontal)
            .aria_keyshortcuts("Alt+Shift+ArrowUp Alt+Shift+ArrowDown")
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

impl Run {
    fn new(id: NodeId, start: usize, line: &str) -> Self {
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
        Self { id, start, lengths }
    }

    fn node(&self, line: &str) -> Node {
        let mut node = Node::new(gpui::Role::TextRun);
        node.set_value(line.to_owned());
        node.set_character_lengths(self.lengths.clone());
        node
    }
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
    let mut root = root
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
        let mut lines = Vec::new();
        let mut start = 0;
        for end in value.match_indices('\n').map(|(i, _)| i + 1).chain(std::iter::once(value.len())) {
            let line = &value[start..end];
            let run = Run::new(tree.synthetic_node_id(lines.len()), start, line);
            tree.push_child(run.id, run.node(line));
            lines.push(run);
            start = end;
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
                let runs = [Run::new(NodeId(12), 0, "a🙂b")];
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
    fn reversed_multiline_selection_round_trips_across_engines() {
        let text = "e\u{301}🙂\nع\n";
        let runs =
            [Run::new(NodeId(1), 0, &text[..8]), Run::new(NodeId(2), 8, &text[8..]), Run::new(NodeId(3), 11, "")];
        assert_eq!(runs[0].node(&text[..8]).character_lengths(), &[3, 4, 1]);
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
