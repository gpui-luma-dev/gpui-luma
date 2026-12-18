use gpui::{AnyElement, App, div, prelude::*, px};

use super::SelectorRenderModel;
use crate::infra::label::ReadingDirection;
use crate::infra::popup_placement::LayoutDirection;
use crate::controls::selector_list::{SelectorItemLike, SelectorItemRenderModel, SelectorItemTemplate};

pub(super) fn render_trigger_content<T>(
    model: &SelectorRenderModel<'_, T>,
    template: Option<&SelectorItemTemplate<T>>,
    cx: &mut App,
) -> AnyElement
where
    T: SelectorItemLike + 'static,
{
    if let (Some(selected_index), Some(item_template)) = (model.selected_index, template)
        && let Some(item) = model.items.get(selected_index)
    {
        let active = model.active_path.is_some_and(|path| path.is_item(selected_index));
        let item_model = SelectorItemRenderModel {
            selector_id: model.id,
            item,
            index: selected_index,
            selected: true,
            active,
            open: model.open,
            enabled: model.enabled,
        };
        return item_template(&item_model, cx);
    }

    div()
        .debug_selector(|| format!("{}-value", model.id))
        .flex()
        .flex_1()
        .min_w(px(0.))
        .items_center()
        .when(ReadingDirection::of(cx) == LayoutDirection::RightToLeft, |value| value.justify_end())
        .child(div().min_w(px(0.)).truncate().child(model.label.clone()))
        .into_any_element()
}
