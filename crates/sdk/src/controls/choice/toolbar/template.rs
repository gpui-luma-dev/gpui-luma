use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};

use crate::infra::label::ReadingDirection;
use crate::infra::popup_placement::LayoutDirection;
use crate::style::PartRead;
use gpui::{App, Div, Stateful, Window, div, px, prelude::*};

use crate::style::lss::PartId;
use super::model::{ToolbarItem, ToolbarItemKind, ToolbarItemRenderModel, ToolbarRenderModel, fallback_item};
use super::theme::{ToolbarTheme, ToolbarVariant, default_toolbar_theme};
use crate::controls::control_group::{
    ControlGroupBoundsHandler, ControlGroupItemLike, ControlGroupRenderModel, ControlGroupTemplate,
};

pub type ToolbarTemplateModifier =
    Box<dyn Fn(Stateful<Div>, &ToolbarRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static>;

pub trait ToolbarTemplate: Send + Sync {
    fn render(
        &self,
        model: &ToolbarRenderModel<'_>,
        items: Vec<ToolbarRenderedItem>,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

impl RenderModel for dyn ToolbarTemplate {
    type Model<'a> = ToolbarRenderModel<'a>;
}

pub struct ToolbarRenderedItem {
    /// Report this child's actual bounds so Control Group can follow a mirrored row.
    /// Use None for a non-interactive preview.
    pub on_bounds: Option<ControlGroupBoundsHandler>,
    pub kind: ToolbarItemKind,
    pub element: gpui::AnyElement,
}

pub struct ThemedToolbarTemplate {
    theme: Arc<dyn ToolbarTheme>,
    modifiers: RootModifiers<dyn ToolbarTemplate>,
}

impl ThemedToolbarTemplate {
    pub fn new(theme: Arc<dyn ToolbarTheme>) -> Self {
        Self { theme, modifiers: RootModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &ToolbarRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

impl ToolbarTemplate for ThemedToolbarTemplate {
    fn render(
        &self,
        model: &ToolbarRenderModel<'_>,
        items: Vec<ToolbarRenderedItem>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let style = self.theme.resolve_style(model.enabled, model.variant);
        let look = style.root();
        let (reports, children): (Vec<_>, Vec<_>) = items
            .into_iter()
            .map(|item| {
                let child = match item.kind {
                    ToolbarItemKind::Separator => div()
                        .w(px(look.number("separator_width")))
                        .h(px(look.number("separator_height")))
                        .flex_none()
                        .bg(style.part(PartId::new("separator")).color("background"))
                        .into_any_element(),
                    ToolbarItemKind::Hosted => item.element,
                };
                (item.on_bounds, child)
            })
            .unzip();
        let mut root = div()
            .on_children_prepainted(move |bounds, window, cx| {
                for (report, bounds) in reports.iter().zip(bounds) {
                    if let Some(report) = report {
                        report(&bounds, window, cx);
                    }
                }
            })
            .id(model.id.clone())
            .role(gpui::Role::Toolbar)
            .aria_orientation(gpui::Orientation::Horizontal)
            .when(!model.enabled, |root| root.a11y_synthetic_children(|tree| tree.parent_node().set_disabled()))
            .flex()
            .when(ReadingDirection::of(cx) == LayoutDirection::RightToLeft, |row| row.flex_row_reverse())
            .items_center()
            .gap(px(look.number("gap")))
            .px(px(look.number("padding_x")))
            .py(px(look.number("padding_y")))
            .rounded(px(look.number("radius")))
            .bg(look.color("background"));

        if model.variant == ToolbarVariant::Outline {
            root = root.border(px(look.number("border_width"))).border_color(look.color("border"));
        }

        root = root.children(children);
        self.modifiers.apply(root, model)
    }
}

impl ToolbarTemplate for ModifiedTemplate<dyn ToolbarTemplate> {
    fn render(
        &self,
        model: &ToolbarRenderModel<'_>,
        items: Vec<ToolbarRenderedItem>,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, items, window, cx);
        self.apply(root, model)
    }
}

pub fn default_toolbar_template() -> Arc<dyn ToolbarTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn ToolbarTemplate>> = OnceLock::new();
    TEMPLATE.get_or_init(|| Arc::new(ThemedToolbarTemplate::new(default_toolbar_theme()))).clone()
}

pub fn toolbar_template_with_theme(theme: Arc<dyn ToolbarTheme>) -> Arc<dyn ToolbarTemplate> {
    Arc::new(ThemedToolbarTemplate::new(theme))
}

pub(super) fn modified_toolbar_template<F>(template: Arc<dyn ToolbarTemplate>, modifier: F) -> Arc<dyn ToolbarTemplate>
where
    F: Fn(Stateful<Div>, &ToolbarRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

pub(crate) fn render_fallback_toolbar_item(model: &ToolbarItemRenderModel) -> gpui::AnyElement {
    fallback_item(model)
}

pub(crate) fn toolbar_control_group_template(
    variant: ToolbarVariant,
    template: Arc<dyn ToolbarTemplate>,
) -> ControlGroupTemplate<ToolbarItem> {
    Arc::new(move |model, handlers, window, cx| {
        let toolbar_model = toolbar_render_model(model, variant);
        let items = render_toolbar_items(model, &toolbar_model, handlers.item_bounds, window, cx);
        template.render(&toolbar_model, items, window, cx)
    })
}

fn toolbar_render_model<'a>(
    model: &'a ControlGroupRenderModel<'a, ToolbarItem>,
    variant: ToolbarVariant,
) -> ToolbarRenderModel<'a> {
    ToolbarRenderModel {
        id: model.id,
        items: model
            .items
            .iter()
            .map(|item| ToolbarItemRenderModel {
                label: item.label.clone(),
                id: item.item.id().clone(),
                kind: item.item.kind,
                index: item.index,
                enabled: item.enabled || item.item.is_separator(),
                state: item.state,
            })
            .collect(),
        enabled: model.enabled,
        variant,
    }
}

fn render_toolbar_items(
    model: &ControlGroupRenderModel<'_, ToolbarItem>,
    toolbar: &ToolbarRenderModel<'_>,
    reports: Vec<ControlGroupBoundsHandler>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<ToolbarRenderedItem> {
    model
        .items
        .iter()
        .zip(&toolbar.items)
        .zip(reports)
        .map(|((item, render_model), report)| {
            let element = match item.item.kind {
                ToolbarItemKind::Separator => div().into_any_element(),
                ToolbarItemKind::Hosted => item
                    .item
                    .content
                    .as_ref()
                    .map(|content| content.present(render_model, window, cx).element)
                    .unwrap_or_else(|| render_fallback_toolbar_item(render_model)),
            };
            ToolbarRenderedItem { kind: item.item.kind, element, on_bounds: Some(report) }
        })
        .collect()
}
