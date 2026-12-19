use gpui::SharedString;

use crate::infra::menu_item::MenuItem;
use crate::infra::menu_navigation::{MenuDirection, MenuNavigator};
use crate::infra::state::MenuPath;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FloatingMenuState {
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FloatingMenuStepDirection {
    Previous,
    Next,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FloatingMenuActivateResult {
    None,
    OpenedSubmenu,
    /// The stable item ID and a snapshot of its display text at activation.
    Select {
        item_id: SharedString,
        label: SharedString,
    },
}

impl FloatingMenuState {
    pub fn open_submenu(&self) -> Option<usize> {
        self.open_submenu
    }

    pub fn active_path(&self) -> Option<MenuPath> {
        self.active_path
    }

    pub fn clear(&mut self) {
        self.open_submenu = None;
        self.active_path = None;
    }

    pub fn open_with(&mut self, active_path: Option<MenuPath>) -> bool {
        let open_submenu = match active_path {
            Some(MenuPath::Submenu { parent, .. }) => Some(parent),
            _ => None,
        };

        let changed = self.open_submenu != open_submenu || self.active_path != active_path;
        self.open_submenu = open_submenu;
        self.active_path = active_path;
        changed
    }

    pub fn item_click_paths(&self, items: &[MenuItem]) -> Vec<Vec<usize>> {
        let mut paths = Vec::new();

        for (index, item) in items.iter().enumerate() {
            if item.is_enabled() && item.submenu_items.is_empty() {
                paths.push(vec![index]);
            } else if item.is_enabled() && self.open_submenu == Some(index) {
                paths.extend(
                    item.submenu_items
                        .iter()
                        .enumerate()
                        .filter(|(_, submenu_item)| submenu_item.is_enabled() && submenu_item.submenu_items.is_empty())
                        .map(|(submenu_index, _)| vec![index, submenu_index]),
                );
            }
        }

        paths
    }

    /// Stable (parent ID, command ID) pairs in template click order. Capture
    /// these IDs and use [`Self::leaf_by_id`] at dispatch after a possible reorder.
    pub fn item_click_targets(&self, items: &[MenuItem]) -> impl Iterator<Item = (Option<SharedString>, SharedString)> {
        self.item_click_paths(items).into_iter().map(|path| {
            let root = &items[path[0]];
            match path.get(1) {
                Some(child) => (Some(root.id().clone()), root.submenu_items()[*child].id().clone()),
                None => (None, root.id().clone()),
            }
        })
    }

    /// Find an enabled command in the current items. A child must still belong to
    /// the open, enabled parent. IDs must be unique within each pane.
    pub fn leaf_by_id<'a>(
        &self,
        items: &'a [MenuItem],
        parent: Option<&SharedString>,
        id: &SharedString,
    ) -> Option<&'a MenuItem> {
        let rows = match parent {
            None => items,
            Some(parent) => {
                let branch = items.get(self.open_submenu?)?;
                if branch.id() != parent || !branch.is_enabled() {
                    return None;
                }
                branch.submenu_items()
            }
        };
        rows.iter().find(|item| item.id() == id && item.is_enabled() && item.submenu_items().is_empty())
    }

    /// Apply an accessible expand or collapse action by stable parent ID.
    /// Expanding moves to the first enabled child when available.
    pub fn set_submenu_expanded(&mut self, items: &[MenuItem], id: &SharedString, expand: bool) -> bool {
        let Some(index) = items
            .iter()
            .position(|item| item.id() == id && item.is_enabled() && !item.submenu_items().is_empty())
        else {
            return false;
        };
        if expand {
            self.hover_root_item(items, index);
            self.open_active_submenu(items);
            true
        } else {
            self.open_submenu == Some(index) && self.close_active_submenu()
        }
    }

    pub fn hover_root_item(&mut self, items: &[MenuItem], index: usize) -> bool {
        if !items.get(index).is_some_and(MenuItem::is_enabled) {
            return false;
        }
        let next_submenu = items
            .get(index)
            .is_some_and(|item| item.is_enabled() && !item.submenu_items.is_empty())
            .then_some(index);

        let next_active_path = Some(MenuPath::Root(index));
        let changed = self.open_submenu != next_submenu || self.active_path != next_active_path;
        if changed {
            self.open_submenu = next_submenu;
            self.active_path = next_active_path;
        }
        changed
    }

    /// Update a child only while its parent is open. A deferred hover can arrive
    /// after the user has closed or switched submenus.
    pub fn hover_submenu_item(&mut self, items: &[MenuItem], parent: usize, child: usize) -> bool {
        if self.open_submenu != Some(parent) {
            return false;
        }
        let Some(item) =
            items.get(parent).filter(|item| item.is_enabled()).and_then(|item| item.submenu_items().get(child))
        else {
            return false;
        };
        let next_path = Some(MenuPath::Submenu { parent, child });
        if !item.is_enabled() || !item.submenu_items().is_empty() || self.active_path == next_path {
            return false;
        }
        self.active_path = next_path;
        true
    }

    pub fn select_at_path(&self, items: &[MenuItem], path: &[usize]) -> Option<(SharedString, SharedString)> {
        let item = match path {
            [index] => items.get(*index),
            [index, submenu_index] => items.get(*index)?.submenu_items.get(*submenu_index),
            _ => None,
        }?;

        if !item.is_enabled() || !item.submenu_items.is_empty() {
            return None;
        }

        Some((item.id().clone(), item.label_text().clone()))
    }

    pub fn step(&mut self, items: &[MenuItem], direction: FloatingMenuStepDirection) -> bool {
        let direction = match direction {
            FloatingMenuStepDirection::Previous => MenuDirection::Previous,
            FloatingMenuStepDirection::Next => MenuDirection::Next,
        };

        let navigator = MenuNavigator::new(items);
        let next_path = match self.active_path {
            Some(MenuPath::Submenu { parent, child }) => navigator
                .step_submenu(parent, Some(child), direction)
                .map(|child| MenuPath::Submenu { parent, child }),
            _ => navigator.step_root(navigator.active_root(self.active_path), direction).map(MenuPath::Root),
        };

        if let Some(next_path) = next_path
            && self.active_path != Some(next_path)
        {
            self.active_path = Some(next_path);
            if matches!(next_path, MenuPath::Root(_)) {
                self.open_submenu = None;
            }
            return true;
        }

        false
    }

    pub fn move_to_boundary(&mut self, items: &[MenuItem], first: bool) -> bool {
        let navigator = MenuNavigator::new(items);
        let next_path = match self.active_path {
            Some(MenuPath::Submenu { parent, .. }) => {
                let child = if first {
                    navigator.first_submenu(parent)
                } else {
                    navigator.last_submenu(parent)
                };

                child.map(|child| MenuPath::Submenu { parent, child })
            }
            _ => {
                let root = if first {
                    navigator.first_root()
                } else {
                    navigator.last_root()
                };

                root.map(MenuPath::Root)
            }
        };

        if let Some(next_path) = next_path
            && self.active_path != Some(next_path)
        {
            self.active_path = Some(next_path);
            if matches!(next_path, MenuPath::Root(_)) {
                self.open_submenu = None;
            }
            return true;
        }

        false
    }

    pub fn open_active_submenu(&mut self, items: &[MenuItem]) -> bool {
        let navigator = MenuNavigator::new(items);
        if let Some(parent) = navigator.active_root(self.active_path)
            && let Some(child) = navigator.first_submenu(parent)
        {
            let next_path = Some(MenuPath::Submenu { parent, child });
            if self.open_submenu != Some(parent) || self.active_path != next_path {
                self.open_submenu = Some(parent);
                self.active_path = next_path;
                return true;
            }
        }

        false
    }

    pub fn close_active_submenu(&mut self) -> bool {
        if let Some(parent) = self.open_submenu.take() {
            self.active_path = Some(MenuPath::Root(parent));
            return true;
        }

        false
    }

    pub fn activate(&mut self, items: &[MenuItem]) -> FloatingMenuActivateResult {
        let navigator = MenuNavigator::new(items);
        let Some(active_path) = self.active_path else {
            return FloatingMenuActivateResult::None;
        };

        let Some(item) = navigator.active_item(Some(active_path)) else {
            return FloatingMenuActivateResult::None;
        };

        if !item.is_enabled() {
            return FloatingMenuActivateResult::None;
        }

        if !item.submenu_items().is_empty() {
            if let MenuPath::Root(parent) = active_path
                && let Some(child) = navigator.first_submenu(parent)
            {
                self.open_submenu = Some(parent);
                self.active_path = Some(MenuPath::Submenu { parent, child });
                return FloatingMenuActivateResult::OpenedSubmenu;
            }
            return FloatingMenuActivateResult::None;
        }

        FloatingMenuActivateResult::Select { item_id: item.id().clone(), label: item.label_text().clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<MenuItem> {
        vec![
            MenuItem::separator("leading"),
            MenuItem::new("first"),
            MenuItem::separator("middle").enabled(true),
            MenuItem::new("parent").submenu([
                MenuItem::separator("sub-leading"),
                MenuItem::new("child-first"),
                MenuItem::separator("sub-middle"),
                MenuItem::new("child-last"),
                MenuItem::separator("sub-trailing"),
            ]),
            MenuItem::separator("trailing"),
        ]
    }

    #[test]
    fn separators_are_skipped_by_root_and_submenu_navigation() {
        let items = items();
        let mut state = FloatingMenuState::default();
        state.move_to_boundary(&items, true);
        assert_eq!(state.active_path(), Some(MenuPath::Root(1)));
        state.step(&items, FloatingMenuStepDirection::Next);
        assert_eq!(state.active_path(), Some(MenuPath::Root(3)));
        state.step(&items, FloatingMenuStepDirection::Next);
        assert_eq!(state.active_path(), Some(MenuPath::Root(1)));
        state.step(&items, FloatingMenuStepDirection::Previous);
        assert_eq!(state.active_path(), Some(MenuPath::Root(3)));
        assert_eq!(state.activate(&items), FloatingMenuActivateResult::OpenedSubmenu);
        assert_eq!(state.active_path(), Some(MenuPath::Submenu { parent: 3, child: 1 }));
        state.step(&items, FloatingMenuStepDirection::Next);
        assert_eq!(state.active_path(), Some(MenuPath::Submenu { parent: 3, child: 3 }));
        state.step(&items, FloatingMenuStepDirection::Next);
        assert_eq!(state.active_path(), Some(MenuPath::Submenu { parent: 3, child: 1 }));
        state.move_to_boundary(&items, false);
        assert_eq!(state.active_path(), Some(MenuPath::Submenu { parent: 3, child: 3 }));
        state.move_to_boundary(&items, true);
        assert_eq!(state.active_path(), Some(MenuPath::Submenu { parent: 3, child: 1 }));
        state.close_active_submenu();
        state.move_to_boundary(&items, true);
        state.move_to_boundary(&items, false);
        assert_eq!(state.active_path(), Some(MenuPath::Root(3)));
    }

    #[test]
    fn separators_cannot_hover_click_or_activate() {
        let items = items();
        let mut state = FloatingMenuState::default();
        state.hover_root_item(&items, 3);
        let previous = state.clone();
        assert!(!state.hover_root_item(&items, 2));
        assert!(!state.hover_submenu_item(&items, 3, 2));
        assert_eq!(state, previous);
        assert_eq!(state.item_click_paths(&items), vec![vec![1], vec![3, 1], vec![3, 3]]);
        assert_eq!(state.select_at_path(&items, &[2]), None);
        assert_eq!(state.select_at_path(&items, &[3, 2]), None);
        assert_eq!(state.select_at_path(&items, &[3, 3]).unwrap().0.as_ref(), "child-last");
        for path in [MenuPath::Root(2), MenuPath::Submenu { parent: 3, child: 2 }] {
            state.open_with(Some(path));
            assert_eq!(state.activate(&items), FloatingMenuActivateResult::None);
        }
    }

    #[test]
    fn stable_targets_require_an_enabled_command_and_its_open_parent() {
        let mut state = FloatingMenuState::default();
        let rows = items();
        let parent = SharedString::from("parent");
        assert!(state.set_submenu_expanded(&rows, &parent, true));
        let (branch, command) = {
            let mut targets = state.item_click_targets(&rows);
            assert_eq!(targets.next(), Some((None, "first".into())));
            targets.next().unwrap()
        };
        assert_eq!(branch.as_ref(), Some(&parent));
        let selected = |state: &FloatingMenuState, items: &[MenuItem]| {
            state.leaf_by_id(items, branch.as_ref(), &command).map(|row| row.id().clone())
        };
        assert_eq!(selected(&state, &rows), Some("child-first".into()));
        for (parent_enabled, child_enabled) in [(false, true), (true, false)] {
            let mut changed = items();
            changed[3] = MenuItem::new("parent")
                .enabled(parent_enabled)
                .submenu([MenuItem::new("child-first").enabled(child_enabled)]);
            assert_eq!(selected(&state, &changed), None);
        }
        assert!(state.set_submenu_expanded(&rows, &parent, false));
        assert_eq!(selected(&state, &rows), None);
    }

    #[test]
    fn delayed_child_hover_cannot_reopen_or_switch_submenus() {
        let items = [
            MenuItem::new("export").submenu([MenuItem::new("pdf"), MenuItem::new("png")]),
            MenuItem::new("share").submenu([MenuItem::new("link")]),
        ];
        let mut state = FloatingMenuState::default();
        state.hover_root_item(&items, 0);
        assert!(state.hover_submenu_item(&items, 0, 0));
        state.close_active_submenu();
        assert!(!state.hover_submenu_item(&items, 0, 1));
        assert_eq!(state.open_submenu(), None);
        assert_eq!(state.active_path(), Some(MenuPath::Root(0)));
        state.hover_root_item(&items, 1);
        assert!(!state.hover_submenu_item(&items, 0, 1));
        assert_eq!(state.open_submenu(), Some(1));
        assert_eq!(state.active_path(), Some(MenuPath::Root(1)));
    }

    #[test]
    fn pointer_and_keyboard_report_the_same_leaf_id_and_label() {
        let items = [
            MenuItem::new("first").label("Same"),
            MenuItem::new("parent").submenu([MenuItem::new("second").label("Same"), MenuItem::new("blank")]),
        ];
        for (path, indices, id, text) in [
            (MenuPath::Root(0), &[0][..], "first", "Same"),
            (MenuPath::Submenu { parent: 1, child: 0 }, &[1, 0], "second", "Same"),
            (MenuPath::Submenu { parent: 1, child: 1 }, &[1, 1], "blank", ""),
        ] {
            let mut state = FloatingMenuState::default();
            state.open_with(Some(path));
            assert_eq!(state.select_at_path(&items, indices), Some((id.into(), text.into())));
            assert_eq!(
                state.activate(&items),
                FloatingMenuActivateResult::Select { item_id: id.into(), label: text.into() }
            );
        }
    }

    #[test]
    fn separator_only_menus_have_no_keyboard_target() {
        let items = [MenuItem::separator("one"), MenuItem::separator("two")];
        let mut state = FloatingMenuState::default();
        assert!(!state.step(&items, FloatingMenuStepDirection::Next));
        assert!(!state.step(&items, FloatingMenuStepDirection::Previous));
        assert!(!state.move_to_boundary(&items, true));
        assert!(!state.move_to_boundary(&items, false));
        assert_eq!(state.activate(&items), FloatingMenuActivateResult::None);
    }
}
