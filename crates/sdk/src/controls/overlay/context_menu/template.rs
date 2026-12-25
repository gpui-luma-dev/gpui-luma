use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use crate::style::{PartRead, StyleStates};
use std::sync::{Arc, OnceLock};

use gpui::{
    App, Bounds, ClickEvent, Div, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Stateful, Window, anchored,
    deferred, div, px, prelude::*, relative,
};

use super::ContextMenuRenderModel;
use crate::infra::label::ReadingDirection;
use crate::infra::popup_placement::{LayoutDirection, PopupPlacementRequest, PopupSide, PopupSpace};
use crate::controls::floating_menu::{FloatingMenuRenderModel, FloatingMenuTemplateHandlers, ThemedFloatingMenuTemplate};
use crate::controls::context_menu::{ContextMenuTheme, default_context_menu_theme};

pub type ContextMenuBoundsHandler = Box<dyn Fn(&Bounds<Pixels>, &mut Window, &mut App) + 'static>;
pub type ContextMenuClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type ContextMenuHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
pub type ContextMenuMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type ContextMenuMouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;

pub struct ContextMenuTemplateHandlers {
    /// Live pane navigation and accessibility. Static previews use `None`.
    pub menu_interaction: Option<crate::controls::floating_menu::MenuInteraction>,
    /// Child hover handlers grouped by parent row, including separators.
    pub submenu_hovers: Vec<Vec<ContextMenuHoverHandler>>,
    pub target_bounds: ContextMenuBoundsHandler,
    pub target_aux_click: ContextMenuClickHandler,
    pub target_hover: ContextMenuHoverHandler,
    pub target_mouse_down: ContextMenuMouseDownHandler,
    pub target_mouse_up: ContextMenuMouseUpHandler,
    pub target_mouse_up_out: ContextMenuMouseUpHandler,
    pub root_mouse_down_out: ContextMenuMouseDownHandler,
    pub item_hovers: Vec<ContextMenuHoverHandler>,
    pub item_clicks: Vec<ContextMenuClickHandler>,
}

pub type ContextMenuTemplateModifier =
    Box<dyn Fn(Stateful<Div>, &ContextMenuRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static>;

pub trait ContextMenuTemplate: Send + Sync {
    fn render(
        &self,
        model: &ContextMenuRenderModel<'_>,
        handlers: ContextMenuTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

impl RenderModel for dyn ContextMenuTemplate {
    type Model<'a> = ContextMenuRenderModel<'a>;
}

pub struct ThemedContextMenuTemplate {
    theme: Arc<dyn ContextMenuTheme>,
    modifiers: RootModifiers<dyn ContextMenuTemplate>,
}

impl ThemedContextMenuTemplate {
    pub fn new(theme: Arc<dyn ContextMenuTheme>) -> Self {
        Self { theme, modifiers: RootModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &ContextMenuRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

pub fn default_context_menu_template() -> Arc<dyn ContextMenuTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn ContextMenuTemplate>> = OnceLock::new();

    TEMPLATE
        .get_or_init(|| Arc::new(ThemedContextMenuTemplate::new(default_context_menu_theme())))
        .clone()
}

pub(super) fn modified_context_menu_template<F>(
    template: Arc<dyn ContextMenuTemplate>,
    modifier: F,
) -> Arc<dyn ContextMenuTemplate>
where
    F: Fn(Stateful<Div>, &ContextMenuRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl ContextMenuTemplate for ModifiedTemplate<dyn ContextMenuTemplate> {
    fn render(
        &self,
        model: &ContextMenuRenderModel<'_>,
        handlers: ContextMenuTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, handlers, window, cx);
        self.apply(root, model)
    }
}

impl ContextMenuTemplate for ThemedContextMenuTemplate {
    fn render(
        &self,
        model: &ContextMenuRenderModel<'_>,
        handlers: ContextMenuTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let ContextMenuTemplateHandlers {
            menu_interaction,
            submenu_hovers,
            target_bounds,
            target_aux_click,
            target_hover,
            target_mouse_down,
            target_mouse_up,
            target_mouse_up_out,
            root_mouse_down_out,
            item_hovers,
            item_clicks,
        } = handlers;
        // Drawn straight from the resolved style (#433); the menu is the floating menu's look.
        let direction = ReadingDirection::of(cx);
        let resolved =
            self.theme.style().reading_direction(direction).resolve_states(StyleStates::new(model.state), 1.0);
        let style = resolved.root();
        let menu_style = self.theme.menu().reading_direction(direction);
        let window_margin = px(style.number("window_margin"));
        let custom_content = model.target_content.map(|content| content(cx));
        let has_custom_content = custom_content.is_some();
        let mut target = div()
            .id("target")
            .debug_selector(|| format!("{}-target", model.id))
            .relative()
            .flex()
            .on_hover(target_hover)
            .on_mouse_down(MouseButton::Right, target_mouse_down)
            .on_mouse_up(MouseButton::Right, target_mouse_up)
            .on_mouse_up_out(MouseButton::Right, target_mouse_up_out)
            .on_aux_click(target_aux_click);

        if let Some(content) = custom_content {
            target = target.items_start().justify_start().w_full().min_h(relative(1.0)).child(content);
        } else {
            let typography = style.typography(14.0, 20.0);
            target = target
                .cursor_pointer()
                .when(direction == LayoutDirection::RightToLeft, |target| target.justify_end())
                .min_w(px(style.number("min_width")))
                .px(px(style.number("padding_x")))
                .py(px(style.number("padding_y")))
                .bg(style.color("background"))
                .text_color(style.color("foreground"))
                .border(px(style.number("border_width")))
                .border_color(style.color("border"))
                .rounded(px(style.number("radius")))
                .text_size(px(typography.size))
                .line_height(px(typography.line_height))
                .font_weight(typography.weight)
                .child(div().debug_selector(|| format!("{}-label", model.id)).child(model.label.clone()));
        }

        target = crate::style::fade(target, style.opacity());

        let mut root = div()
            .on_children_prepainted(move |bounds, window, cx| {
                if let Some(bounds) = bounds.first() {
                    target_bounds(bounds, window, cx);
                }
            })
            .id(model.id.clone())
            .relative()
            .child(target);
        if has_custom_content {
            root = root.w_full().min_h(relative(1.0));
        }

        if let Some(position) = model.menu_position {
            let open = model.presence.is_logical_open();
            let item_clicks = if open { item_clicks } else { Vec::new() };
            let menu = ThemedFloatingMenuTemplate::shared().render_interactive_panes(
                &FloatingMenuRenderModel {
                    id: model.id,
                    items: model.items,
                    open_submenu: model.open_submenu,
                    active_path: model.active_path,
                    highlight: None,
                    submenu_presence: model.submenu_presence.clone(),
                    style: menu_style.clone(),
                    disclosure_icons: &crate::infra::icon::DisclosureIcons::default(),
                    submenu_transition: model.submenu_transition,
                },
                FloatingMenuTemplateHandlers { item_hovers, submenu_hovers, controlled_hover: true, item_clicks },
                Some(root_mouse_down_out),
                menu_interaction.as_ref(),
                window.viewport_size().height,
            );
            // Align the menu’s reading start to the pointer or keyboard anchor.
            let menu_size = crate::controls::floating_menu::floating_menu_size(&menu_style, model.items);
            let placement = PopupPlacementRequest::new(
                Bounds::new(position, gpui::Size::default()),
                PopupSide::Below,
                PopupSpace { viewport: window.viewport_size(), direction },
            )
            .flip(true)
            .content_size(Some(menu_size))
            .window_margin(window_margin)
            .resolve();
            let menu = menu
                .when(!open, |pane| {
                    pane.role(gpui::Role::Menu).a11y_synthetic_children(|tree| tree.parent_node().set_hidden())
                })
                .when(placement.scrolling, |pane| pane.max_h(placement.max_size.height).overflow_y_scroll());
            let overlay = anchored()
                .snap_to_window_with_margin(window_margin)
                .anchor(placement.anchor)
                .position(placement.position)
                .child(
                    div()
                        .debug_selector(|| format!("{}-panel", model.id))
                        .opacity(model.presence.opacity())
                        .child(menu),
                );

            root = root.child(deferred(overlay).with_priority(1));
        }

        self.modifiers.apply(root, model)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod resolved_style_tests {}
