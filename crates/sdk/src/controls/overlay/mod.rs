//! Overlay and menu controls.
//!
//! Spawnable: [`popup_menu`], [`context_menu`], [`popover_button`], [`overlay_window`],
//! [`slide_panel`].
//!
//! Not spawnable: [`floating_menu`] is shared menu **renderer** chrome (model/template/theme)
//! used by popup/context menus — there is no `FloatingMenu` entity.

pub mod context_menu;
pub mod floating_menu;
pub mod overlay_window;
pub mod popover_button;
pub mod popup_menu;
pub mod slide_panel;

pub mod tooltip;

#[cfg(test)]
mod tests {
    use super::context_menu::ContextMenuBuilder;
    use crate::infra::menu_item::MenuItem;

    #[test]
    fn omitted_text_does_not_expose_menu_ids() {
        #[cfg(feature = "test-support")]
        gpui::TestAppContext::single().read(|cx| {
            assert!(super::popup_menu::PopupMenuBuilder::new("internal").model.label.resolve(cx).is_empty());
        });
        assert!(ContextMenuBuilder::new("internal").model.label.is_empty());
        assert!(MenuItem::new("internal").label_text().is_empty());
        assert!(MenuItem::separator("internal").label_text().is_empty());
    }
}
