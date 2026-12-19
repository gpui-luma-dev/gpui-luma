use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};

use gpui::{App, SharedString, Stateful};

use super::behavior::SelectionItem;
use super::item_template::ComboBoxItemTemplate;
use crate::controls::selector_list::{SelectorPanelClickHandler, SelectorPanelHoverHandler};

pub struct ComboBoxItemsRenderModel<'a> {
    pub menu_id: &'a SharedString,
    pub combobox_id: &'a SharedString,
    pub items: &'a [SelectionItem],
    pub visible_indices: &'a [usize],
    pub selected_source_index: Option<usize>,
    pub active_visible_index: Option<usize>,
    pub open: bool,
    pub enabled: bool,
    pub item_template: Option<&'a ComboBoxItemTemplate<SelectionItem>>,
    /// The panel's style (a `floating_menu` binding, #433): the template resolves it and draws from its parts.
    pub menu: crate::style::StyleBinding,
}

pub struct ComboBoxItemsTemplateHandlers {
    pub item_hovers: Vec<SelectorPanelHoverHandler>,
    /// One callback per visible row, including disabled rows; consume in visible order.
    pub item_clicks: Vec<SelectorPanelClickHandler>,
}

pub type ComboBoxItemsTemplateModifier =
    Box<dyn Fn(Stateful<gpui::Div>, &ComboBoxItemsRenderModel<'_>) -> Stateful<gpui::Div> + Send + Sync + 'static>;

pub trait ComboBoxItemsTemplate: Send + Sync {
    fn render(
        &self,
        model: &ComboBoxItemsRenderModel<'_>,
        handlers: ComboBoxItemsTemplateHandlers,
        cx: &mut App,
    ) -> Stateful<gpui::Div>;
}

impl RenderModel for dyn ComboBoxItemsTemplate {
    type Model<'a> = ComboBoxItemsRenderModel<'a>;
}

pub struct DefaultComboBoxItemsTemplate {
    modifiers: RootModifiers<dyn ComboBoxItemsTemplate>,
}

impl DefaultComboBoxItemsTemplate {
    pub fn new() -> Self {
        Self { modifiers: RootModifiers::default() }
    }

    #[allow(dead_code)]
    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<gpui::Div>, &ComboBoxItemsRenderModel<'_>) -> Stateful<gpui::Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

impl Default for DefaultComboBoxItemsTemplate {
    fn default() -> Self {
        Self::new()
    }
}

pub fn default_combobox_items_template() -> Arc<dyn ComboBoxItemsTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn ComboBoxItemsTemplate>> = OnceLock::new();
    TEMPLATE.get_or_init(|| Arc::new(DefaultComboBoxItemsTemplate::new())).clone()
}

pub fn combobox_items_template_with_modifier<F>(
    template: Arc<dyn ComboBoxItemsTemplate>,
    modifier: F,
) -> Arc<dyn ComboBoxItemsTemplate>
where
    F: Fn(Stateful<gpui::Div>, &ComboBoxItemsRenderModel<'_>) -> Stateful<gpui::Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl ComboBoxItemsTemplate for DefaultComboBoxItemsTemplate {
    fn render(
        &self,
        model: &ComboBoxItemsRenderModel<'_>,
        handlers: ComboBoxItemsTemplateHandlers,
        cx: &mut App,
    ) -> Stateful<gpui::Div> {
        let ComboBoxItemsTemplateHandlers { item_hovers, item_clicks } = handlers;
        use super::super::filtered_list::{self, FilteredList};
        let list = FilteredList {
            id: model.combobox_id,
            menu_id: model.menu_id,
            menu: &model.menu,
            items: model.items,
            visible_indices: model.visible_indices,
            selected_source_index: model.selected_source_index,
            active_visible_index: model.active_visible_index,
            enabled: model.enabled,
            trailing_icon_size: None,
            expose_listbox: false,
        };
        let root = filtered_list::render(list, item_hovers, item_clicks, cx, |row, cx| {
            let template = model.item_template.as_ref()?;
            let item = super::item_template::ComboBoxItemRenderModel {
                combobox_id: model.combobox_id,
                item: row.item,
                source_index: row.source_index,
                visible_index: row.visible_index,
                selected: row.selected,
                active: row.active,
                enabled: row.enabled,
                open: model.open,
            };
            Some(template(&item, cx))
        });
        self.modifiers.apply(root, model)
    }
}

impl ComboBoxItemsTemplate for ModifiedTemplate<dyn ComboBoxItemsTemplate> {
    fn render(
        &self,
        model: &ComboBoxItemsRenderModel<'_>,
        handlers: ComboBoxItemsTemplateHandlers,
        cx: &mut App,
    ) -> Stateful<gpui::Div> {
        let root = self.base.render(model, handlers, cx);
        self.apply(root, model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_template_with_modifier_wraps_template() {
        let template = default_combobox_items_template();
        let wrapped = combobox_items_template_with_modifier(template.clone(), |element, _| element);

        assert!(!Arc::ptr_eq(&wrapped, &template));
    }
}
