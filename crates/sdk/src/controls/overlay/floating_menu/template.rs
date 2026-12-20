use super::{accessibility, MenuInteraction};
use crate::infra::template::RootModifiers;
use crate::infra::ElementExt;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};

use gpui::{AnyElement, App, ClickEvent, Div, SharedString, Stateful, Window, div, px, prelude::*, svg};
use crate::style::lss::{InlinePosition, PartId, PartView, Prop, Resolved};
use crate::infra::{label::ResolvedLabel, popup_placement::LayoutDirection};

use crate::infra::icon::DisclosureIcons;
use crate::infra::menu_item::{MenuItem, MenuItemIcon};
use crate::infra::popup_placement::{PopupSide, attached_popup};
use crate::infra::state::MenuPath;
use crate::motion::overlay_presence::OverlayPresence;
use crate::style::{PartRead, StyleBinding, StyleStates};
use crate::theme::InteractionState;

pub type FloatingMenuClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type FloatingMenuHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

#[derive(Clone, Copy, Debug)]
pub struct FloatingMenuHighlight {
    pub from: MenuPath,
    pub to: MenuPath,
    pub progress: f32,
}

pub struct FloatingMenuRenderModel<'a> {
    pub id: &'a SharedString,
    pub items: &'a [MenuItem],
    pub open_submenu: Option<usize>,
    pub active_path: Option<MenuPath>,
    pub highlight: Option<FloatingMenuHighlight>,
    pub submenu_presence: OverlayPresence,
    /// The menu's style (the `floating_menu` control, #433): the template resolves it and draws from its parts.
    pub style: StyleBinding,
    pub disclosure_icons: &'a DisclosureIcons,
    pub submenu_transition: Option<(usize, f32)>,
}

pub struct FloatingMenuTemplateHandlers {
    /// Optional hover listeners in row order, including separators. An empty list keeps all rows.
    pub item_hovers: Vec<FloatingMenuHoverHandler>,
    pub submenu_hovers: Vec<Vec<FloatingMenuHoverHandler>>,
    pub controlled_hover: bool,
    /// Enabled leaf handlers in [`super::FloatingMenuState::item_click_targets`] order.
    /// Accessible activation delivers a keyboard click to the same handler.
    pub item_clicks: Vec<FloatingMenuClickHandler>,
}

pub type FloatingMenuTemplateModifier =
    Box<dyn Fn(Stateful<Div>, &FloatingMenuRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static>;

pub trait FloatingMenuTemplate: Send + Sync {
    fn render(&self, model: &FloatingMenuRenderModel<'_>, handlers: FloatingMenuTemplateHandlers) -> Stateful<Div>;
}

impl RenderModel for dyn FloatingMenuTemplate {
    type Model<'a> = FloatingMenuRenderModel<'a>;
}

/// Visual structure for a noninteractive menu divider, drawn from the menu's resolved `separator` part. Its outer
/// height must be the part's `height + 2 * padding_y` for highlight and submenu alignment.
pub trait FloatingMenuSeparatorTemplate: Send + Sync {
    fn render(&self, item: &MenuItem, separator: PartView<'_>) -> Stateful<Div>;
}

#[derive(Default)]
pub struct ThemedFloatingMenuSeparatorTemplate;

impl FloatingMenuSeparatorTemplate for ThemedFloatingMenuSeparatorTemplate {
    fn render(&self, item: &MenuItem, separator: PartView<'_>) -> Stateful<Div> {
        let (thickness, spacing) = (separator.number("height"), separator.number("padding_y"));
        div()
            .id((item.id().clone(), 0usize))
            .h(px(thickness + 2.0 * spacing))
            .py(px(spacing))
            .px(px(separator.number("padding_x")))
            .child(div().h(px(thickness)).bg(separator.color("background")))
    }
}

/// A menu's resolved style for one render (#433): at rest, with a row hovered and with a row disabled. Menu,
/// selector panel and selection panel templates read parts from these directly.
pub struct MenuStyle {
    direction: LayoutDirection,
    rest: Arc<Resolved>,
    hover: Arc<Resolved>,
    disabled: Arc<Resolved>,
}

impl MenuStyle {
    pub fn resolve(binding: &StyleBinding) -> Self {
        let resolve = |interaction| binding.resolve_states(StyleStates::new(interaction), 1.0);
        Self {
            direction: binding.direction(),
            rest: resolve(InteractionState::default()),
            hover: resolve(InteractionState { hovered: true, ..Default::default() }),
            disabled: resolve(InteractionState { disabled: true, ..Default::default() }),
        }
    }

    pub fn panel(&self) -> PartView<'_> {
        self.rest.root()
    }

    pub fn item(&self) -> PartView<'_> {
        self.rest.part(PartId::new("item"))
    }

    pub(crate) fn description(&self) -> PartView<'_> {
        self.rest.part(PartId::new("description"))
    }

    pub(crate) fn described_row_height(&self) -> f32 {
        let description = self.description();
        let lines = self.item().typography(14., 20.).line_height
            + self.panel().number("description_gap")
            + description.typography(12., 16.).line_height
            + 2. * description.number("padding_y");
        self.item().number("height").max(lines)
    }

    pub(crate) fn selector_label(
        &self,
        label: &crate::infra::label::ResolvedLabel,
        id: &SharedString,
        index: usize,
    ) -> Div {
        let description = self.description();
        let typography = description.typography(12., 16.);
        let details = div()
            .debug_selector(|| format!("{id}-description-{index}"))
            .text_size(px(typography.size))
            .line_height(px(typography.line_height))
            .font_weight(typography.weight)
            .opacity(description.opacity());
        label
            .block(details, self.panel().number("description_gap"))
            .debug_selector(|| format!("{id}-label-{index}"))
            .when(label.description.is_some(), |block| block.py(px(description.number("padding_y"))))
    }

    pub fn separator(&self) -> PartView<'_> {
        self.rest.part(PartId::new("separator"))
    }

    fn geometry(&self) -> MenuGeometry {
        let (panel, item, separator) = (self.panel(), self.item(), self.separator());
        MenuGeometry {
            padding: panel.number("padding"),
            min_width: panel.number("min_width"),
            item_height: item.number("height"),
            described_height: self.described_row_height(),
            separator_height: separator.number("height") + 2.0 * separator.number("padding_y"),
        }
    }

    pub fn row_colors(&self) -> RowColors {
        let (hover, disabled) = (self.hover.part(PartId::new("item")), self.disabled.part(PartId::new("item")));
        RowColors {
            foreground: self.panel().color("foreground"),
            hover_background: hover.color("background"),
            hover_foreground: hover.color("foreground"),
            disabled_foreground: disabled.color("foreground"),
        }
    }

    pub fn disabled_opacity(&self) -> f32 {
        self.disabled.part(PartId::new("item")).opacity()
    }

    pub fn item_radius(&self) -> f32 {
        self.item().number("radius")
    }

    pub fn icon_size(&self) -> f32 {
        self.panel().number("item_icon_size")
    }

    pub fn window_margin(&self) -> f32 {
        self.panel().number("window_margin")
    }

    /// The panel's surface: fill, stroke, corners and shadow.
    pub fn surface(&self, surface: Stateful<Div>) -> Stateful<Div> {
        let panel = self.panel();
        surface
            .bg(panel.color("background"))
            .border(px(panel.number("border_width")))
            .border_color(panel.color("border"))
            .rounded(px(panel.number("radius")))
            .shadow(panel.box_shadow())
    }

    /// The panel around the rows: its surface, padding and minimum width.
    pub fn pane(&self, pane: Stateful<Div>) -> Stateful<Div> {
        let panel = self.panel();
        self.surface(pane.min_w(px(panel.number("min_width"))).p(px(panel.number("padding")))).occlude()
    }

    fn menu_row(&self, item: &MenuItem, color: gpui::Hsla, icons: &DisclosureIcons, progress: f32) -> Stateful<Div> {
        let size = self.icon_size();
        let icon = div().flex_none().debug_selector(|| format!("menu-icon-{}", item.id())).child(render_item_icon(
            item.icon_ref(),
            color,
            size,
        ));
        let arrow =
            div()
                .flex_none()
                .debug_selector(|| format!("menu-arrow-{}", item.id()))
                .child(render_submenu_affordance(
                    !item.submenu_items().is_empty(),
                    color,
                    size,
                    icons,
                    progress,
                    self.direction,
                ));
        let label = ResolvedLabel {
            title: item.label_text().clone(),
            description: item.description_text().cloned(),
            direction: self.direction,
        };
        let text = self.selector_label(&label, item.id(), 0).flex_1().whitespace_nowrap();
        let row = self
            .row(div().id((item.id().clone(), 0usize)), color)
            .debug_selector(|| format!("menu-row-{}", item.id()));
        let icon_right = self.panel().get(Prop::new("item_icon_position")) == Some(InlinePosition::Right);
        let arrow_left = self.panel().get(Prop::new("submenu_arrow_position")) == Some(InlinePosition::Left);
        // The arrow stays at the outer edge when both adornments share a side.
        match (icon_right, arrow_left) {
            (false, false) => row.child(icon).child(text).child(arrow),
            (true, true) => row.child(arrow).child(text).child(icon),
            (true, false) => row.child(text).child(icon).child(arrow),
            (false, true) => row.child(arrow).child(icon).child(text),
        }
    }

    /// A row's box and text, before its paint.
    pub fn row(&self, row: Stateful<Div>, color: gpui::Hsla) -> Stateful<Div> {
        let item = self.item();
        let typography = item.typography(14.0, 20.0);
        row.flex()
            .items_center()
            .gap(px(item.number("gap")))
            .min_h(px(item.number("height")))
            .px(px(item.number("padding_x")))
            .rounded(px(item.number("radius")))
            .text_color(color)
            .text_size(px(typography.size))
            .line_height(px(typography.line_height))
            .font_weight(typography.weight)
    }
}

/// Row and panel geometry for layout math: where rows, the highlight and submenus sit.
#[derive(Clone, Copy, Debug)]
struct MenuGeometry {
    padding: f32,
    min_width: f32,
    item_height: f32,
    described_height: f32,
    separator_height: f32,
}

impl MenuGeometry {
    fn row_height(&self, item: &MenuItem) -> f32 {
        if item.is_separator() {
            self.separator_height
        } else if item.description_text().is_some() {
            self.described_height
        } else {
            self.item_height
        }
    }

    fn rows_height(&self, items: &[MenuItem]) -> f32 {
        items.iter().map(|item| self.row_height(item)).sum()
    }

    fn row_offset(&self, items: &[MenuItem], index: usize) -> f32 {
        self.rows_height(&items[..index.min(items.len())])
    }
}

/// The colors a row draws in: at rest, hovered or active, and disabled.
#[derive(Clone, Copy, Debug)]
pub struct RowColors {
    pub foreground: gpui::Hsla,
    pub hover_background: gpui::Hsla,
    pub hover_foreground: gpui::Hsla,
    pub disabled_foreground: gpui::Hsla,
}

/// The size a menu of `items` opens at in `style`: its minimum width, and its rows plus padding (#433). For
/// placing the menu before it is drawn.
pub fn floating_menu_size(style: &StyleBinding, items: &[MenuItem]) -> gpui::Size<gpui::Pixels> {
    let geometry = MenuStyle::resolve(style).geometry();
    gpui::size(px(geometry.min_width), px(geometry.padding * 2.0 + geometry.rows_height(items)))
}

/// The edge margin a menu in `style` keeps from the window.
pub fn floating_menu_window_margin(style: &StyleBinding) -> gpui::Pixels {
    px(MenuStyle::resolve(style).window_margin())
}

pub struct ThemedFloatingMenuTemplate {
    separator_template: Arc<dyn FloatingMenuSeparatorTemplate>,
    modifiers: RootModifiers<dyn FloatingMenuTemplate>,
}

impl ThemedFloatingMenuTemplate {
    pub fn new() -> Self {
        Self {
            separator_template: Arc::new(ThemedFloatingMenuSeparatorTemplate),
            modifiers: RootModifiers::default(),
        }
    }

    /// Customize divider structure while retaining the shared menu behavior.
    pub fn with_separator_template(mut self, template: Arc<dyn FloatingMenuSeparatorTemplate>) -> Self {
        self.separator_template = template;
        self
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &FloatingMenuRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

impl Default for ThemedFloatingMenuTemplate {
    fn default() -> Self {
        Self::new()
    }
}

impl FloatingMenuTemplate for ThemedFloatingMenuTemplate {
    fn render(&self, model: &FloatingMenuRenderModel<'_>, handlers: FloatingMenuTemplateHandlers) -> Stateful<Div> {
        self.render_panes(model, handlers, None)
    }
}

type OutsideClick = Box<dyn Fn(&gpui::MouseDownEvent, &mut Window, &mut App)>;

impl ThemedFloatingMenuTemplate {
    /// Render the root and optional submenu. The outside handler runs on a mouse press
    /// outside both panes, so crossing into the deferred submenu keeps it interactive.
    pub fn render_panes(
        &self,
        model: &FloatingMenuRenderModel<'_>,
        handlers: FloatingMenuTemplateHandlers,
        outside: Option<OutsideClick>,
    ) -> Stateful<Div> {
        self.render_interactive_panes(model, handlers, outside, None, px(0.))
    }

    /// Render a live menu with accessible rows and independently scrolling panes.
    /// Pass the current window height for the submenu and the root's upper bound.
    /// An inline host can further limit the returned root with `max_h` and
    /// `overflow_y_scroll`. Use [`Self::render_panes`] for a passive preview.
    pub fn render_interactive_panes(
        &self,
        model: &FloatingMenuRenderModel<'_>,
        handlers: FloatingMenuTemplateHandlers,
        outside: Option<OutsideClick>,
        interaction: Option<&MenuInteraction>,
        viewport_height: gpui::Pixels,
    ) -> Stateful<Div> {
        let FloatingMenuTemplateHandlers { item_hovers, mut submenu_hovers, controlled_hover, item_clicks } = handlers;
        // Drawn straight from the resolved style (#433).
        let style = MenuStyle::resolve(&model.style);
        let (geometry, colors) = (style.geometry(), style.row_colors());

        let mut menu = style.pane(div().id((model.id.clone(), 0usize)).relative());

        let highlight_rect = pane_highlight(model.highlight, None, controlled_hover, model.items, geometry);
        if let Some(rect) = highlight_rect {
            menu = menu.child(render_highlight(rect, style.item_radius(), colors.hover_background));
        }

        let available = (viewport_height - px(2. * style.window_margin())).max(px(1.));
        if let Some(interaction) = interaction {
            if px(geometry.padding * 2.0 + geometry.rows_height(model.items)) > available {
                menu = menu.max_h(available).overflow_y_scroll();
            }
            let active = model.active_path.map(|path| match path {
                MenuPath::Root(index) => index,
                MenuPath::Submenu { parent, .. } => parent,
            });
            menu = accessibility::pane(
                menu,
                &interaction.root_scroll,
                active,
                interaction.reveal_active,
                highlight_rect.is_some(),
            )
            .when(!interaction.name.is_empty(), |pane| pane.aria_label(interaction.name.clone()));
        }
        let mut item_clicks = item_clicks.into_iter();
        let mut submenu = None;
        // The exiting submenu can still paint after its handlers have been removed.
        let submenu_open = model.submenu_presence.is_logical_open();

        let mut item_hovers = item_hovers.into_iter();
        for (index, item) in model.items.iter().enumerate() {
            let item_hover = item_hovers.next();
            if item.is_separator() {
                let separator = self.separator_template.render(item, style.separator());
                menu = menu.child(separator.when(interaction.is_some(), accessibility::separator));
                continue;
            }
            let enabled = item.is_enabled();
            let is_active = matches!(model.active_path, Some(MenuPath::Root(active)) if active == index);
            let paint = row_paint(enabled, is_active, controlled_hover, highlight_rect.is_some(), colors);
            let mut row = style.menu_row(
                item,
                paint.foreground,
                model.disclosure_icons,
                submenu_transition_progress(index, model.open_submenu, model.submenu_transition),
            );

            if let Some(interaction) = interaction {
                row = accessibility::item(
                    row,
                    item,
                    is_active,
                    submenu_open && model.open_submenu == Some(index),
                    interaction,
                );
            }
            if enabled {
                row = row.cursor_pointer().when_some(item_hover, |row, hover| row.on_hover(hover));
                if item.submenu_items().is_empty() {
                    if let Some(item_click) = item_clicks.next() {
                        row = if interaction.is_some() {
                            accessibility::leaf(row, item_click)
                        } else {
                            row.on_click(item_click)
                        };
                    }
                } else if model.open_submenu == Some(index) {
                    submenu = Some(render_floating_submenu(
                        model.items,
                        self.separator_template.as_ref(),
                        item,
                        &style,
                        &mut item_clicks,
                        index,
                        model.active_path,
                        (index < submenu_hovers.len()).then(|| std::mem::take(&mut submenu_hovers[index])),
                        controlled_hover,
                        model.highlight,
                        &model.submenu_presence,
                        model.disclosure_icons,
                        interaction,
                    ));
                }
            } else {
                row = crate::style::fade(row, style.disabled_opacity());
            }

            menu = menu.child(apply_row_paint(row, paint));
        }

        if let Some(mut submenu) = submenu {
            if interaction.is_some() {
                submenu = submenu.max_h(available).overflow_y_scroll();
            }
            if let Some(outside) = outside {
                // The two deferred panes have separate hitboxes. Share this frame's measured submenu
                // bounds between its prepaint and the parent pane's capture handler.
                let bounds = std::rc::Rc::new(std::cell::Cell::new(None));
                let measured = bounds.clone();
                submenu = submenu.on_prepaint(move |rect, _, _| measured.set(Some(rect)));
                menu = menu.on_mouse_down_out(move |event, window, cx| {
                    if !bounds.get().is_some_and(|rect| rect.contains(&event.position)) {
                        outside(event, window, cx);
                    }
                });
            }
            // Beside its row, flipping to the other side at the window edge (#433).
            // Deferred, so a scrolling parent menu does not clip it.
            let index = model.open_submenu.unwrap_or(0);
            let row_top = px(geometry.padding + geometry.row_offset(model.items, index));
            menu = menu.child(
                gpui::deferred(
                    attached_popup(PopupSide::End, submenu)
                        .direction(style.direction)
                        .band(row_top, px(geometry.row_height(&model.items[index])))
                        .window_margin(px(style.window_margin())),
                )
                .with_priority(2),
            );
        } else if let Some(outside) = outside {
            menu = menu.on_mouse_down_out(outside);
        }

        self.modifiers.apply(menu, model)
    }
}

impl FloatingMenuTemplate for ModifiedTemplate<dyn FloatingMenuTemplate> {
    fn render(&self, model: &FloatingMenuRenderModel<'_>, handlers: FloatingMenuTemplateHandlers) -> Stateful<Div> {
        let root = self.base.render(model, handlers);
        self.apply(root, model)
    }
}

pub fn default_floating_menu_template() -> Arc<dyn FloatingMenuTemplate> {
    ThemedFloatingMenuTemplate::shared().clone()
}

impl ThemedFloatingMenuTemplate {
    pub(crate) fn shared() -> &'static Arc<Self> {
        static TEMPLATE: OnceLock<Arc<ThemedFloatingMenuTemplate>> = OnceLock::new();
        TEMPLATE.get_or_init(|| Arc::new(Self::new()))
    }
}

pub fn floating_menu_template_with_modifier<F>(
    template: Arc<dyn FloatingMenuTemplate>,
    modifier: F,
) -> Arc<dyn FloatingMenuTemplate>
where
    F: Fn(Stateful<Div>, &FloatingMenuRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

pub fn render_floating_menu(
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    item_clicks: Vec<FloatingMenuClickHandler>,
) -> Stateful<Div> {
    render_floating_menu_with_template(
        default_floating_menu_template(),
        id,
        items,
        open_submenu,
        active_path,
        style,
        item_hovers,
        item_clicks,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_floating_menu_with_submenu_presence(
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    submenu_presence: OverlayPresence,
) -> Stateful<Div> {
    render_floating_menu_with_submenu_presence_and_transition(
        id,
        items,
        open_submenu,
        active_path,
        style,
        item_hovers,
        item_clicks,
        submenu_presence,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_floating_menu_with_submenu_presence_and_transition(
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    submenu_presence: OverlayPresence,
    submenu_transition: Option<(usize, f32)>,
) -> Stateful<Div> {
    render_floating_menu_with_template_and_submenu_presence(
        default_floating_menu_template(),
        id,
        items,
        open_submenu,
        active_path,
        style,
        item_hovers,
        item_clicks,
        submenu_presence,
        submenu_transition,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_floating_menu_with_template(
    template: Arc<dyn FloatingMenuTemplate>,
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    item_clicks: Vec<FloatingMenuClickHandler>,
) -> Stateful<Div> {
    let disclosure_icons = DisclosureIcons::default();
    template.render(
        &FloatingMenuRenderModel {
            id,
            items,
            open_submenu,
            active_path,
            highlight: None,
            submenu_presence: OverlayPresence::new(true, false),
            style,
            disclosure_icons: &disclosure_icons,
            submenu_transition: None,
        },
        FloatingMenuTemplateHandlers { item_hovers, submenu_hovers: Vec::new(), controlled_hover: false, item_clicks },
    )
}

#[allow(clippy::too_many_arguments)]
fn render_floating_menu_with_template_and_submenu_presence(
    template: Arc<dyn FloatingMenuTemplate>,
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    submenu_presence: OverlayPresence,
    submenu_transition: Option<(usize, f32)>,
) -> Stateful<Div> {
    template.render(
        &FloatingMenuRenderModel {
            id,
            items,
            open_submenu,
            active_path,
            highlight: None,
            submenu_presence,
            style,
            disclosure_icons: &DisclosureIcons::default(),
            submenu_transition,
        },
        FloatingMenuTemplateHandlers { item_hovers, submenu_hovers: Vec::new(), controlled_hover: false, item_clicks },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_floating_menu_with_submenu_hovers(
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    submenu_hovers: Vec<Vec<FloatingMenuHoverHandler>>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    highlight: Option<FloatingMenuHighlight>,
) -> Stateful<Div> {
    render_floating_menu_with_submenu_hovers_and_icons(
        id,
        items,
        open_submenu,
        active_path,
        style,
        item_hovers,
        submenu_hovers,
        item_clicks,
        highlight,
        DisclosureIcons::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_floating_menu_with_submenu_hovers_and_icons(
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    submenu_hovers: Vec<Vec<FloatingMenuHoverHandler>>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    highlight: Option<FloatingMenuHighlight>,
    disclosure_icons: DisclosureIcons,
) -> Stateful<Div> {
    render_floating_menu_with_submenu_hovers_and_icons_and_transition(
        id,
        items,
        open_submenu,
        active_path,
        style,
        item_hovers,
        submenu_hovers,
        item_clicks,
        highlight,
        disclosure_icons,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_floating_menu_with_submenu_hovers_and_icons_and_transition(
    id: &SharedString,
    items: &[MenuItem],
    open_submenu: Option<usize>,
    active_path: Option<MenuPath>,
    style: StyleBinding,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    submenu_hovers: Vec<Vec<FloatingMenuHoverHandler>>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    highlight: Option<FloatingMenuHighlight>,
    disclosure_icons: DisclosureIcons,
    submenu_transition: Option<(usize, f32)>,
) -> Stateful<Div> {
    default_floating_menu_template().render(
        &FloatingMenuRenderModel {
            id,
            items,
            open_submenu,
            active_path,
            highlight,
            submenu_presence: OverlayPresence::new(true, false),
            style,
            disclosure_icons: &disclosure_icons,
            submenu_transition,
        },
        FloatingMenuTemplateHandlers { item_hovers, submenu_hovers, controlled_hover: true, item_clicks },
    )
}

#[allow(clippy::too_many_arguments)]
fn render_floating_submenu(
    items: &[MenuItem],
    separator_template: &dyn FloatingMenuSeparatorTemplate,
    item: &MenuItem,
    style: &MenuStyle,
    item_clicks: &mut std::vec::IntoIter<FloatingMenuClickHandler>,
    index: usize,
    active_path: Option<MenuPath>,
    submenu_hovers: Option<Vec<FloatingMenuHoverHandler>>,
    controlled_hover: bool,
    highlight: Option<FloatingMenuHighlight>,
    presence: &OverlayPresence,
    disclosure_icons: &DisclosureIcons,
    interaction: Option<&MenuInteraction>,
) -> Stateful<Div> {
    let (geometry, colors) = (style.geometry(), style.row_colors());
    let mut submenu = style.pane(div().id((item.id().clone(), 1usize)));

    let highlight_rect = pane_highlight(highlight, Some(index), controlled_hover, items, geometry);
    if let Some(rect) = highlight_rect {
        submenu = submenu.child(render_highlight(rect, style.item_radius(), colors.hover_background));
    }

    if let Some(interaction) = interaction {
        let active = match active_path {
            Some(MenuPath::Submenu { parent, child }) if parent == index => Some(child),
            _ => None,
        };
        submenu = accessibility::pane(
            submenu,
            &interaction.submenu_scroll,
            active,
            interaction.reveal_active,
            highlight_rect.is_some(),
        )
        .when(!item.label_text().is_empty(), |pane| pane.aria_label(item.label_text().clone()));
    }
    let open = interaction.is_none() || presence.is_logical_open();
    if !open {
        submenu = submenu.role(gpui::Role::Menu).a11y_synthetic_children(|tree| tree.parent_node().set_hidden());
    }
    let mut submenu_hovers = submenu_hovers.map(Vec::into_iter);
    for (submenu_index, submenu_item) in item.submenu_items().iter().enumerate() {
        let hover = submenu_hovers.as_mut().and_then(Iterator::next);
        if submenu_item.is_separator() {
            let separator = separator_template.render(submenu_item, style.separator());
            submenu = submenu.child(separator.when(interaction.is_some(), accessibility::separator));
            continue;
        }
        let enabled = submenu_item.is_enabled();
        let is_active = active_path.is_some_and(|path| path.is_submenu(index, submenu_index));
        let paint = row_paint(enabled, is_active, controlled_hover, highlight_rect.is_some(), colors);
        let mut row = style.menu_row(submenu_item, paint.foreground, disclosure_icons, 0.);

        if let Some(interaction) = interaction {
            row = accessibility::item(row, submenu_item, is_active, false, interaction);
        }
        if open && enabled && submenu_item.submenu_items().is_empty() {
            if let Some(hover) = hover {
                row = row.on_hover(hover);
            }
            if let Some(item_click) = item_clicks.next() {
                row = row.cursor_pointer();
                row = if interaction.is_some() {
                    accessibility::leaf(row, item_click)
                } else {
                    row.on_click(item_click)
                };
            }
        } else if !enabled {
            row = crate::style::fade(row, style.disabled_opacity());
        }

        submenu = submenu.child(apply_row_paint(row, paint));
    }

    submenu.opacity(presence.opacity())
}

#[derive(Clone, Copy, Debug)]
struct MenuRowPaint {
    foreground: gpui::Hsla,
    background: Option<gpui::Hsla>,
    hover: Option<(gpui::Hsla, gpui::Hsla)>,
}

// Static and animated panes share selected colors; only ownership of the fill differs.
fn row_paint(
    enabled: bool,
    active: bool,
    controlled_hover: bool,
    highlight_painted: bool,
    colors: RowColors,
) -> MenuRowPaint {
    MenuRowPaint {
        foreground: if !enabled {
            colors.disabled_foreground
        } else if active {
            colors.hover_foreground
        } else {
            colors.foreground
        },
        background: (enabled && active && !highlight_painted).then_some(colors.hover_background),
        hover: (enabled && !controlled_hover).then_some((colors.hover_background, colors.hover_foreground)),
    }
}

fn apply_row_paint(mut row: Stateful<Div>, paint: MenuRowPaint) -> Stateful<Div> {
    row = row.text_color(paint.foreground);
    if let Some(background) = paint.background {
        row = row.bg(background);
    }
    if let Some((background, foreground)) = paint.hover {
        row = row.hover(move |style| style.bg(background).text_color(foreground));
    }
    row
}

fn pane_highlight(
    highlight: Option<FloatingMenuHighlight>,
    parent: Option<usize>,
    controlled_hover: bool,
    items: &[MenuItem],
    geometry: MenuGeometry,
) -> Option<(f32, f32, f32, f32)> {
    if !controlled_hover {
        return None;
    }
    let highlight = highlight?;
    if let Some(parent) = parent {
        for path in [highlight.from, highlight.to] {
            if !matches!(path, MenuPath::Submenu { parent: actual, .. } if actual == parent) {
                return None;
            }
        }
    }
    highlight_rect(highlight, parent.is_some(), items, geometry)
}

fn render_highlight((left, top, right, height): (f32, f32, f32, f32), radius: f32, fill: gpui::Hsla) -> Div {
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .right(px(right))
        .h(px(height))
        .rounded(px(radius))
        .bg(fill)
}

fn highlight_rect(
    highlight: FloatingMenuHighlight,
    submenu: bool,
    items: &[MenuItem],
    geometry: MenuGeometry,
) -> Option<(f32, f32, f32, f32)> {
    let bounds = |path| {
        let (rows, index) = match (submenu, path) {
            (false, MenuPath::Root(index)) => (items, index),
            (true, MenuPath::Submenu { parent, child }) => (items.get(parent)?.submenu_items(), child),
            _ => return None,
        };
        let item = rows.get(index).filter(|item| item.is_enabled())?;
        Some((geometry.row_offset(rows, index), geometry.row_height(item)))
    };
    let (from_top, from_height) = bounds(highlight.from)?;
    let (to_top, to_height) = bounds(highlight.to)?;
    let progress = highlight.progress.clamp(0.0, 1.0);
    Some((
        geometry.padding,
        geometry.padding + from_top + (to_top - from_top) * progress,
        geometry.padding,
        from_height + (to_height - from_height) * progress,
    ))
}

fn render_item_icon(icon: Option<&MenuItemIcon>, color: gpui::Hsla, size: f32) -> AnyElement {
    if let Some(icon) = icon.and_then(MenuItemIcon::lucide) {
        svg().path(icon.asset_path()).size(px(size)).text_color(color).into_any_element()
    } else if let Some(path) = icon.and_then(MenuItemIcon::asset_path) {
        svg().path(path.clone()).size(px(size)).text_color(color).into_any_element()
    } else if let Some(path) = icon.and_then(MenuItemIcon::svg_path) {
        svg().external_path(path.clone()).size(px(size)).text_color(color).into_any_element()
    } else {
        div().size(px(size)).into_any_element()
    }
}

fn render_submenu_affordance(
    has_submenu: bool,
    color: gpui::Hsla,
    size: f32,
    icons: &DisclosureIcons,
    progress: f32,
    direction: LayoutDirection,
) -> AnyElement {
    if has_submenu {
        use crate::infra::icon::{IconSource, render_disclosure_icon};
        use lucide_svg_static::Icon;
        // A cascading menu remains beside its parent while open. Keep its default arrow horizontal.
        if icons.collapsed == IconSource::Lucide(Icon::ChevronRight)
            && icons.expanded == IconSource::Lucide(Icon::ChevronDown)
        {
            let icon = match direction {
                LayoutDirection::LeftToRight => Icon::ChevronRight,
                LayoutDirection::RightToLeft => Icon::ChevronLeft,
            };
            return crate::infra::icon::lucide_icon(icon, color, size);
        }
        render_disclosure_icon(icons, progress, color, size)
    } else {
        div().size(px(size)).into_any_element()
    }
}

fn submenu_transition_progress(index: usize, open_submenu: Option<usize>, transition: Option<(usize, f32)>) -> f32 {
    if let Some((transition_index, progress)) = transition
        && transition_index == index
    {
        return progress;
    }

    if open_submenu == Some(index) { 1.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> RowColors {
        RowColors {
            foreground: gpui::black(),
            hover_background: gpui::red(),
            hover_foreground: gpui::white(),
            disabled_foreground: gpui::blue(),
        }
    }

    fn sdk_geometry() -> MenuGeometry {
        MenuStyle::resolve(&StyleBinding::sdk("floating_menu")).geometry()
    }

    #[test]
    fn static_and_animated_panes_keep_matching_selected_colors() {
        let colors = colors();
        let items = [MenuItem::new("action").submenu([MenuItem::new("child")])];
        for (parent, path) in [(None, MenuPath::Root(0)), (Some(0), MenuPath::Submenu { parent: 0, child: 0 })] {
            for controlled in [false, true] {
                for progress in [0.0, 0.5, 1.0] {
                    let highlight = FloatingMenuHighlight { from: path, to: path, progress };
                    let rect = pane_highlight(Some(highlight), parent, controlled, &items, sdk_geometry());
                    let paint = row_paint(true, true, controlled, rect.is_some(), colors);
                    assert_eq!(paint.foreground, gpui::white());
                    assert_eq!(paint.background, (!controlled).then_some(colors.hover_background));
                    assert_eq!(
                        rect.map(|_| colors.hover_background).or(paint.background),
                        Some(colors.hover_background)
                    );
                    let idle = row_paint(true, false, controlled, rect.is_some(), colors);
                    assert_eq!(idle.foreground, gpui::black());
                    assert_eq!(idle.background, None);
                    let disabled = row_paint(false, true, controlled, rect.is_some(), colors);
                    assert_eq!(disabled.foreground, colors.disabled_foreground);
                    assert_eq!(disabled.background, None);
                    assert_eq!(disabled.hover, None);
                }
            }
        }
    }

    #[test]
    fn absent_or_unpaintable_highlights_keep_static_selected_fill() {
        let colors = colors();
        let items = [MenuItem::new("action").submenu([MenuItem::new("child")]), MenuItem::separator("separator")];
        for (parent, highlight) in [
            (None, None),
            (None, Some(FloatingMenuHighlight { from: MenuPath::Root(0), to: MenuPath::Root(1), progress: 1.0 })),
            (
                Some(0),
                Some(FloatingMenuHighlight { from: MenuPath::Root(0), to: MenuPath::Root(0), progress: 1.0 }),
            ),
            (
                None,
                Some(FloatingMenuHighlight {
                    from: MenuPath::Submenu { parent: 0, child: 0 },
                    to: MenuPath::Root(0),
                    progress: 0.5,
                }),
            ),
            (
                Some(0),
                Some(FloatingMenuHighlight {
                    from: MenuPath::Submenu { parent: 1, child: 0 },
                    to: MenuPath::Submenu { parent: 1, child: 0 },
                    progress: 1.0,
                }),
            ),
        ] {
            let rect = pane_highlight(highlight, parent, true, &items, sdk_geometry());
            assert!(rect.is_none());
            let paint = row_paint(true, true, true, rect.is_some(), colors);
            assert_eq!(paint.background, Some(colors.hover_background));
            assert_eq!(paint.foreground, colors.hover_foreground);
        }
    }

    #[test]
    fn mixed_rows_position_submenus_and_animated_highlights() {
        let geometry = MenuGeometry {
            padding: 4.0,
            min_width: 200.0,
            item_height: 30.0,
            described_height: 50.0,
            separator_height: 8.0,
        };
        let described = crate::infra::label::Label::new("Title").description("Details");
        let items = [
            MenuItem::new("first").label(described.clone()),
            MenuItem::separator("divider"),
            MenuItem::new("parent").submenu([
                MenuItem::new("child-first").label(described),
                MenuItem::separator("child-divider"),
                MenuItem::new("child-last"),
            ]),
        ];
        assert_eq!(geometry.row_offset(&items, 2), 58.0);
        assert_eq!(geometry.rows_height(&items), 88.0);
        for (submenu, from, to) in [
            (false, MenuPath::Root(0), MenuPath::Root(2)),
            (true, MenuPath::Submenu { parent: 2, child: 0 }, MenuPath::Submenu { parent: 2, child: 2 }),
        ] {
            for (progress, top, height) in [(0.0, 4.0, 50.0), (0.5, 33.0, 40.0), (1.0, 62.0, 30.0)] {
                let rect =
                    highlight_rect(FloatingMenuHighlight { from, to, progress }, submenu, &items, geometry).unwrap();
                assert_eq!(rect.1, top);
                assert_eq!(rect.3, height);
            }
        }
        assert!(
            highlight_rect(
                FloatingMenuHighlight { from: MenuPath::Root(0), to: MenuPath::Root(1), progress: 1.0 },
                false,
                &items,
                geometry,
            )
            .is_none()
        );
    }
}
