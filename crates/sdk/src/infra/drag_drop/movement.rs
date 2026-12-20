//! Move a keyed selection by one position using the same gap as a pointer drop.
use gpui::{AccessibleAction, App, Axis, Div, KeyDownEvent, Stateful, Window, prelude::*};
use crate::infra::{label::ReadingDirection, popup_placement::LayoutDirection};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Move {
    Earlier,
    Later,
}

impl Move {
    pub(crate) fn key(event: &KeyDownEvent, axis: Axis, cx: &App) -> Option<Self> {
        let mods = event.keystroke.modifiers;
        if !mods.alt || !mods.shift || mods.platform || mods.control {
            return None;
        }
        let later = match (axis, event.keystroke.key.as_str()) {
            (Axis::Vertical, "up") => false,
            (Axis::Vertical, "down") => true,
            (Axis::Horizontal, key @ ("left" | "right")) => {
                (key == "right") != (ReadingDirection::of(cx) == LayoutDirection::RightToLeft)
            }
            _ => return None,
        };
        Some(if later { Self::Later } else { Self::Earlier })
    }

    /// Index of a gap in the original order. The selection moves as a block.
    pub(crate) fn gap(self, first: usize, last: usize, len: usize) -> Option<usize> {
        match self {
            Self::Earlier => first.checked_sub(1),
            Self::Later => (last + 1 < len).then_some(last + 2),
        }
    }

    pub(crate) fn actions(
        row: Stateful<Div>,
        index: usize,
        count: usize,
        change: impl Fn(Self, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        Self::available_actions(row, index, count, |direction| direction.gap(index, index, count).is_some(), change)
    }

    /// Report the item's position, but expose only moves available to the entire selection.
    pub(crate) fn available_actions(
        row: Stateful<Div>,
        index: usize,
        count: usize,
        available: impl Fn(Self) -> bool,
        change: impl Fn(Self, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        if count < 2 || index >= count {
            return row;
        }
        let change = std::rc::Rc::new(change);
        let mut row = row
            .aria_numeric_value((index + 1) as f64)
            .aria_numeric_value_step(1.)
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(count as f64);
        for (direction, action) in
            [(Self::Earlier, AccessibleAction::Decrement), (Self::Later, AccessibleAction::Increment)]
        {
            if available(direction) {
                let change = change.clone();
                row = row.on_a11y_action(action, move |_, window, cx| change(direction, window, cx));
            }
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Element;

    #[test]
    fn positions_and_actions_stop_at_collection_edges() {
        assert_eq!(Move::Earlier.gap(1, 2, 4), Some(0));
        assert_eq!(Move::Later.gap(1, 2, 4), Some(4));
        // The middle row can belong to a selection touching either edge, or both.
        for (first, last) in [(0, 1), (1, 2), (0, 2)] {
            let row = Move::available_actions(
                gpui::div().id("middle"),
                1,
                3,
                |direction| direction.gap(first, last, 3).is_some(),
                |_, _, _| {},
            );
            let mut node = gpui::accesskit::Node::new(gpui::Role::Row);
            row.write_a11y_info(&mut node);
            assert_eq!(node.numeric_value(), Some(2.));
            assert_eq!(node.supports_action(AccessibleAction::Decrement), first > 0);
            assert_eq!(node.supports_action(AccessibleAction::Increment), last < 2);
        }
        for index in 0..3 {
            let row = Move::actions(gpui::div().id("item"), index, 3, |_, _, _| {});
            let mut node = gpui::accesskit::Node::new(gpui::Role::ListBoxOption);
            row.write_a11y_info(&mut node);
            assert_eq!(node.numeric_value(), Some((index + 1) as f64));
            assert_eq!(node.supports_action(AccessibleAction::Increment), index < 2);
            assert_eq!(node.supports_action(AccessibleAction::Decrement), index > 0);
        }
    }
}
