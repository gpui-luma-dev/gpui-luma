//! Accessibility and keyboard scrolling for hosted menus and standalone panes.
use gpui::{App, ClickEvent, Div, Role, ScrollHandle, SharedString, Stateful, Window, prelude::*};
use gpui::accesskit::{Action, HasPopup, Live, Node};
use crate::infra::menu_item::MenuItem;
use super::FloatingMenuClickHandler;
use std::rc::Rc;

type ItemContext = dyn Fn(&SharedString, gpui::Point<gpui::Pixels>, &mut App);
type SubmenuAction = dyn Fn(&SharedString, bool, &mut Window, &mut App);

/// Scroll handles and submenu activation supplied by the live menu owner.
/// Forward this with the other popup template handlers when wrapping the default template.
pub struct MenuInteraction {
    pub(crate) context: Option<Rc<ItemContext>>,
    pub(crate) current_page: Option<SharedString>,
    pub(crate) name: SharedString,
    pub(crate) root_scroll: ScrollHandle,
    pub(crate) submenu_scroll: ScrollHandle,
    pub(crate) reveal_active: bool,
    pub(crate) submenu: Rc<SubmenuAction>,
}

impl MenuInteraction {
    /// Create the interaction for this render. Retain both scroll handles on the host.
    /// The accessible name is resolved now. The callback receives a stable parent ID
    /// and the requested expanded state for [`super::FloatingMenuState::set_submenu_expanded`].
    pub fn new(
        name: impl Into<crate::infra::label::UiText>,
        root_scroll: &ScrollHandle,
        submenu_scroll: &ScrollHandle,
        submenu: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        Self {
            context: None,
            current_page: None,
            name: name.into().resolve(cx),
            root_scroll: root_scroll.clone(),
            submenu_scroll: submenu_scroll.clone(),
            reveal_active: false,
            submenu: Rc::new(submenu),
        }
    }

    /// Reveal the active row on this render after keyboard or accessible navigation.
    /// Leave this off for pointer hover and manual scrolling.
    pub fn reveal_active(mut self, reveal: bool) -> Self {
        self.reveal_active = reveal;
        self
    }
}

pub(super) fn pane(
    pane: Stateful<Div>,
    scroll: &ScrollHandle,
    active: Option<usize>,
    reveal: bool,
    has_highlight: bool,
) -> Stateful<Div> {
    if reveal && let Some(index) = active {
        // The animated highlight is an absolute layout child, but has no accessibility node.
        scroll.scroll_to_item(index + usize::from(has_highlight));
    }
    pane.track_scroll(scroll)
        .role(Role::Menu)
        .aria_orientation(gpui::Orientation::Vertical)
        .a11y_synthetic_children(move |tree| {
            let node = tree.parent_node();
            if let Some(id) = active.and_then(|i| node.children().get(i)).copied() {
                node.set_active_descendant(id);
            }
        })
}

pub(super) fn separator(row: Stateful<Div>) -> Stateful<Div> {
    // AccessKit uses Splitter for a separator. This one has no focus or resize actions.
    row.role(Role::Splitter).aria_orientation(gpui::Orientation::Horizontal)
}

pub(super) fn item(
    row: Stateful<Div>,
    item: &MenuItem,
    active: bool,
    expanded: bool,
    interaction: &MenuInteraction,
) -> Stateful<Div> {
    let enabled = item.is_enabled();
    let branch = !item.submenu_items().is_empty();
    let current = !branch && interaction.current_page.as_ref() == Some(item.id());
    let mut row = row
        .role(Role::MenuItem)
        .when(!item.label_text().is_empty(), |row| row.aria_label(item.label_text().clone()))
        .when_some(item.description_text().cloned(), |row, description| row.aria_description(description))
        .when(active, |row| row.aria_active_descendant())
        .when(branch, |row| row.aria_expanded(expanded))
        .a11y_synthetic_children(move |tree| item_state(tree.parent_node(), enabled, branch, active, current));
    if enabled && let Some(context) = &interaction.context {
        let id = item.id().clone();
        let context = context.clone();
        row =
            crate::infra::item_context::bind(row, Rc::new(move |event, _, cx| context(&id, event.position, cx)), false);
    }
    if enabled && branch {
        for action in [Action::Click, if expanded { Action::Collapse } else { Action::Expand }] {
            let id = item.id().clone();
            let submenu = interaction.submenu.clone();
            row = row.on_a11y_action(action, move |_, window, cx| {
                submenu(&id, action != Action::Collapse, window, cx);
            });
        }
    }
    row
}

fn item_state(node: &mut Node, enabled: bool, branch: bool, active: bool, current: bool) {
    if current {
        node.set_aria_current(gpui::accesskit::AriaCurrent::Page);
    }
    if branch {
        node.set_has_popup(HasPopup::Menu);
    }
    if !enabled {
        node.set_disabled();
    } else if active && let Some(title) = node.label().map(str::to_owned) {
        // Focus stays on the host. macOS announces a live node's value.
        node.set_value(title);
        node.set_live(Live::Polite);
    }
}

pub(super) fn leaf(row: Stateful<Div>, click: FloatingMenuClickHandler) -> Stateful<Div> {
    // Both listeners activate the original command even if the row has scrolled out of view.
    let click = Rc::new(click);
    let activate = click.clone();
    row.on_click(move |event, window, cx| click(event, window, cx))
        .on_a11y_action(Action::Click, move |_, window, cx| {
            activate(&ClickEvent::Keyboard(Default::default()), window, cx)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::label::Label;
    use gpui::{Element, div};

    #[test]
    fn menu_rows_distinguish_commands_branches_and_separators() {
        let interaction = MenuInteraction {
            context: None,
            current_page: Some("pdf".into()),
            name: "Actions".into(),
            root_scroll: ScrollHandle::new(),
            submenu_scroll: ScrollHandle::new(),
            reveal_active: false,
            submenu: Rc::new(|_, _, _, _| {}),
        };
        let row = || div().id("row");
        assert_eq!(separator(row()).a11y_role(), Some(Role::Splitter));
        let branch = MenuItem::new("export")
            .label(Label::new("تصدير").description("اختر التنسيق"))
            .submenu([MenuItem::new("pdf")]);
        for (enabled, expanded) in [(true, false), (true, true), (false, false)] {
            let entry = branch.clone().enabled(enabled);
            let element = item(row(), &entry, enabled, expanded, &interaction);
            assert_eq!(element.a11y_role(), Some(Role::MenuItem));
            let mut node = Node::new(Role::MenuItem);
            element.write_a11y_info(&mut node);
            item_state(&mut node, enabled, true, enabled, false);
            assert_eq!(node.label(), Some("تصدير"));
            assert_eq!(node.description(), Some("اختر التنسيق"));
            assert_eq!(node.has_popup(), Some(HasPopup::Menu));
            assert_eq!(node.is_expanded(), Some(expanded));
            assert_eq!(node.is_disabled(), !enabled);
            assert_eq!(node.supports_action(Action::Click), enabled);
            assert_eq!(node.supports_action(Action::Expand), enabled && !expanded);
            assert_eq!(node.supports_action(Action::Collapse), enabled && expanded);
            assert_eq!(node.live(), enabled.then_some(Live::Polite));
        }
        let mut current = Node::new(Role::MenuItem);
        item_state(&mut current, true, false, false, true);
        assert_eq!(current.aria_current(), Some(gpui::accesskit::AriaCurrent::Page));
        let command = MenuItem::new("pdf").label("PDF");
        let element = leaf(item(row(), &command, false, false, &interaction), Box::new(|_, _, _| {}));
        let mut node = Node::new(Role::MenuItem);
        element.write_a11y_info(&mut node);
        assert_eq!(node.is_expanded(), None);
        assert!(node.supports_action(Action::Click));
        assert!(!node.supports_action(Action::Expand));
    }
}
