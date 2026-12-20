use std::sync::Arc;

use gpui::{AnyElement, App, IntoElement, SharedString, ParentElement, Styled, div};

use super::SelectionItem;

pub struct SearchSelectorItemRenderModel<'a, T> {
    pub search_selector_id: &'a SharedString,
    pub item: &'a T,
    pub source_index: usize,
    pub visible_index: usize,
    pub selected: bool,
    pub active: bool,
    pub open: bool,
    pub enabled: bool,
}

pub type SearchSelectorItemTemplate<T> =
    Arc<dyn for<'a> Fn(&SearchSelectorItemRenderModel<'a, T>, &mut App) -> AnyElement + Send + Sync + 'static>;

pub type SearchSelectorItemTemplateModifier<T> = Box<
    dyn for<'a> Fn(AnyElement, &SearchSelectorItemRenderModel<'a, T>, &mut App) -> AnyElement + Send + Sync + 'static,
>;

pub fn make_search_selector_item_template<T, F, E>(template: F) -> SearchSelectorItemTemplate<T>
where
    F: for<'a> Fn(&SearchSelectorItemRenderModel<'a, T>, &mut App) -> E + Send + Sync + 'static,
    E: IntoElement + 'static,
{
    Arc::new(move |model, cx| template(model, cx).into_any_element())
}

pub(super) fn label_content(item: &SelectionItem) -> gpui::Div {
    div().flex_1().child(item.label_text().clone())
}

pub(super) fn default_item_template() -> SearchSelectorItemTemplate<SelectionItem> {
    make_search_selector_item_template(|model, _| label_content(model.item))
}

pub(super) fn item_template_with_modifier<T, F>(
    template: SearchSelectorItemTemplate<T>,
    modifier: F,
) -> SearchSelectorItemTemplate<T>
where
    T: 'static,
    F: for<'a> Fn(AnyElement, &SearchSelectorItemRenderModel<'a, T>, &mut App) -> AnyElement + Send + Sync + 'static,
{
    Arc::new(move |model, cx| {
        let element = template(model, cx);
        modifier(element, model, cx)
    })
}
