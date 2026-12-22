//! Labeled, directly selectable lab settings. Numeric IDs stay independent of display labels.
use std::{cell::RefCell, rc::Rc};
use gpui::{prelude::*, App, Context, Entity, SharedString, Window, div};
use xgpui_luma::controls::control_group::{ControlGroupBuilder, ControlGroupItemLike};
use xgpui_luma::controls::selector::{Selector, SelectorItem};
use xgpui_luma::prelude::UiText;
use crate::theme::Look;

#[derive(Clone)]
pub(crate) struct Choice {
    pub selector: Entity<Selector>,
    label: UiText,
    labels: Rc<RefCell<Vec<String>>>,
}

/// A joined toggle face per item; `content` receives the item and its label resolved for this render.
pub(crate) fn labeled_group_item_template<T>(
    look: &Look,
    content: impl Fn(&T, &xgpui_luma::infra::label::ResolvedLabel) -> gpui::AnyElement + Send + Sync + 'static,
) -> xgpui_luma::controls::control_group::ControlGroupItemTemplate<T>
where
    T: ControlGroupItemLike + Clone + 'static,
{
    look.group_item_template(content)
}

/// SDK toggle segments showing each item's resolved title. Add `.single_required()` and the items.
pub(crate) fn toggle_group<T>(look: &Look, id: impl Into<SharedString>) -> ControlGroupBuilder<T>
where
    T: ControlGroupItemLike + Clone + 'static,
{
    xgpui_luma::controls::icon_group::new(id).template(look.control_group_template()).item_template(
        labeled_group_item_template(look, |_, label| div().child(label.title.clone()).into_any_element()),
    )
}

pub(crate) fn labels(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn items(labels: &[String]) -> Vec<SelectorItem> {
    labels
        .iter()
        .enumerate()
        .map(|(index, label)| SelectorItem::new(index.to_string()).label(label.clone()))
        .collect()
}

impl Choice {
    pub fn new<M: 'static>(
        id: impl Into<SharedString>,
        label: impl Into<UiText>,
        look: &Look,
        options: Vec<String>,
        selected: usize,
        cx: &mut Context<M>,
        on_change: impl Fn(&mut M, usize, &mut Context<M>) + 'static,
    ) -> Self {
        Self::sized(id, label, look, options, selected, cx, on_change)
    }

    /// Like [`Self::new`], with the same arguments.
    #[allow(clippy::too_many_arguments)]
    pub fn sized<M: 'static>(
        id: impl Into<SharedString>,
        label: impl Into<UiText>,
        look: &Look,
        options: Vec<String>,
        selected: usize,
        cx: &mut Context<M>,
        on_change: impl Fn(&mut M, usize, &mut Context<M>) + 'static,
    ) -> Self {
        let label = label.into();
        let labels = Rc::new(RefCell::new(options));
        let callback_labels = labels.clone();
        let selector = xgpui_luma::controls::selector::SelectorBuilder::new(id)
            .template(look.selector_template())
            .aria_label(label.clone())
            .enabled(!labels.borrow().is_empty())
            .items(items(&labels.borrow()))
            .selected_id(selected.to_string())
            .on_selection_changed(cx, move |owner, id, _, cx| {
                let count = callback_labels.borrow().len();
                if let Ok(index) = id.parse::<usize>()
                    && index < count
                {
                    on_change(owner, index, cx);
                }
            })
            .spawn(cx);
        Self { selector, label, labels }
    }

    pub fn sync(&self, options: Vec<String>, selected: usize, cx: &mut gpui::App) {
        let changed = *self.labels.borrow() != options;
        if changed {
            *self.labels.borrow_mut() = options;
        }
        let id = (selected < self.labels.borrow().len()).then(|| selected.to_string());
        if changed || self.selector.read(cx).selected_id().map(|id| id.as_ref()) != id.as_deref() {
            self.selector.update(cx, |selector, cx| {
                if changed {
                    selector.set_items(items(&self.labels.borrow()), cx);
                    selector.set_enabled(!self.labels.borrow().is_empty(), cx);
                }
                if let Some(id) = id {
                    selector.set_selected_id(id, cx);
                }
            });
        }
    }

    #[cfg(all(test, feature = "test-support"))]
    pub fn select(&self, index: usize, cx: &mut gpui::App) {
        let label = self.labels.borrow()[index].clone();
        self.selector.update(cx, |selector, cx| {
            selector.set_selected_id(index.to_string(), cx);
            cx.emit(xgpui_luma::controls::selector::SelectorEvent::SelectionChanged {
                item_id: index.to_string().into(),
                label: label.into(),
            });
        });
    }
}

impl IntoElement for Choice {
    type Element = gpui::Div;
    fn into_element(self) -> Self::Element {
        div().flex().items_center().gap_2().child(Caption(self.label)).child(self.selector)
    }
}

/// The visible label of a [`Choice`], resolved at render so it follows the locale.
#[derive(IntoElement)]
struct Caption(UiText);

impl RenderOnce for Caption {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0.resolve(cx)
    }
}
