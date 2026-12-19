use crate::infra::template::ElementModifiers;
use crate::infra::template::ModifiedElementTemplate;
use std::{
    rc::Rc,
    sync::{Arc, OnceLock},
};

use gpui::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Div, FocusHandle, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    SharedString, Stateful, Window, anchored, deferred, div, point, prelude::*, px,
};
use lucide_svg_static::Icon as LucideIcon;

use super::{NavNodeKind, SidebarPanelEngineRenderModel, RenderedNavNode, RenderedRailSubmenu};
use crate::infra::label::{ReadingDirection, ResolvedLabel};
use crate::infra::state::MenuPath;
use crate::infra::menu_item::MenuItem;
use gpui::accesskit::{AriaCurrent, HasPopup, Node};
use crate::infra::popup_placement::{LayoutDirection, PopupPlacementRequest, PopupSide, PopupSpace};
use crate::controls::floating_menu::{
    FloatingMenuClickHandler, FloatingMenuHoverHandler, FloatingMenuRenderModel, FloatingMenuTemplateHandlers,
    ThemedFloatingMenuTemplate,
};
use crate::controls::scroll_container::ScrollContainer;
use crate::theme::{InteractionState, LumaTextStyle, LumaTypography};
use crate::controls::floating_menu::{FloatingMenuTheme, default_floating_menu_theme};
use crate::infra::icon::{DisclosureIcons, render_disclosure_icon, render_icon_source};
use crate::infra::ElementExt;
use super::{SidebarTheme, default_sidebar_theme};
use crate::style::PartRead;
use crate::style::lss::PartId;

const CHILD_DEPTH_INDENT_MULTIPLIER: f32 = 1.0;
const SCROLL_REGION_MIN_HEIGHT: f32 = 0.0;

/// Shared callback retained across redraws; custom handlers use `Rc::new`.
pub type SidebarPanelBoundsHandler = Rc<dyn Fn(&Bounds<Pixels>, &mut Window, &mut App) + 'static>;
/// Shared callback retained across redraws; custom handlers use `Rc::new`.
pub type SidebarPanelClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
/// Shared callback retained across redraws; custom handlers use `Rc::new`.
pub type SidebarPanelHoverHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
/// Shared callback retained across redraws; custom handlers use `Rc::new`.
pub type SidebarPanelMouseDownHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
/// Shared callback retained across redraws; custom handlers use `Rc::new`.
pub type SidebarPanelMouseUpHandler = Rc<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;
/// Shared callback retained across redraws; custom handlers use `Rc::new`.
pub type SidebarPanelChildrenHeightHandler = Rc<dyn Fn(&f32, &mut Window, &mut App) + 'static>;

/// Row callbacks are shared across redraws. Custom templates bind a callback through a
/// forwarding closure such as `.on_hover(move |event, window, cx| hover(event, window, cx))`.
/// Row containers use `Rc` too: custom templates iterate with `.iter().cloned()`;
/// custom construction converts vectors/maps with `.into()`. This keeps cache hits allocation-free.
#[derive(Default)]
pub struct SidebarPanelTemplateHandlers {
    pub row_bounds: Rc<Vec<SidebarPanelBoundsHandler>>,
    pub row_hovers: Rc<Vec<SidebarPanelHoverHandler>>,
    pub row_mouse_downs: Rc<Vec<SidebarPanelMouseDownHandler>>,
    pub row_mouse_ups: Rc<Vec<SidebarPanelMouseUpHandler>>,
    pub row_mouse_up_outs: Rc<Vec<SidebarPanelMouseUpHandler>>,
    pub row_clicks: Rc<Vec<SidebarPanelClickHandler>>,
    pub children_height_reports: Rc<std::collections::HashMap<SharedString, SidebarPanelChildrenHeightHandler>>,
    pub rail_submenu_mouse_down_out: Option<SidebarPanelMouseDownHandler>,
    /// A secondary press inside the rail submenu.
    pub rail_submenu_context: Option<SidebarPanelMouseDownHandler>,
    pub rail_submenu_item_hovers: Vec<FloatingMenuHoverHandler>,
    /// Hover callbacks for each child of an open rail menu branch.
    pub rail_submenu_child_hovers: Vec<Vec<FloatingMenuHoverHandler>>,
    pub rail_submenu_item_clicks: Vec<FloatingMenuClickHandler>,
    pub rail_submenu_bounds: Option<SidebarPanelBoundsHandler>,
}

pub type SidebarPanelTemplateModifier = Box<dyn Fn(Stateful<Div>) -> Stateful<Div> + Send + Sync + 'static>;

pub trait SidebarPanelTemplate: Send + Sync {
    fn render(
        &self,
        model: SidebarPanelEngineRenderModel,
        main_scroll: &ScrollContainer,
        handlers: SidebarPanelTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

pub struct ThemedSidebarPanelTemplate {
    theme: Arc<dyn SidebarTheme>,
    floating_menu_theme: Arc<dyn FloatingMenuTheme>,
    modifiers: ElementModifiers<Stateful<Div>>,
}

impl ThemedSidebarPanelTemplate {
    pub fn new(theme: Arc<dyn SidebarTheme>) -> Self {
        Self { theme, floating_menu_theme: default_floating_menu_theme(), modifiers: ElementModifiers::default() }
    }

    pub fn new_with_floating_menu_theme(
        theme: Arc<dyn SidebarTheme>,
        floating_menu_theme: Arc<dyn FloatingMenuTheme>,
    ) -> Self {
        Self { theme, floating_menu_theme, modifiers: ElementModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(move |root, _: &mut App| modifier(root)));
        self
    }
}

impl Default for ThemedSidebarPanelTemplate {
    fn default() -> Self {
        Self::new(default_sidebar_theme())
    }
}

pub fn default_sidebar_panel_template() -> Arc<dyn SidebarPanelTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn SidebarPanelTemplate>> = OnceLock::new();

    TEMPLATE.get_or_init(|| Arc::new(ThemedSidebarPanelTemplate::default())).clone()
}

pub(crate) fn modified_sidebar_panel_template<F>(
    template: Arc<dyn SidebarPanelTemplate>,
    modifier: F,
) -> Arc<dyn SidebarPanelTemplate>
where
    F: Fn(Stateful<Div>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedElementTemplate::new(template, Box::new(move |root, _: &mut App| modifier(root))))
}

impl SidebarPanelTemplate for ModifiedElementTemplate<dyn SidebarPanelTemplate, Stateful<Div>> {
    fn render(
        &self,
        model: SidebarPanelEngineRenderModel,
        main_scroll: &ScrollContainer,
        handlers: SidebarPanelTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, main_scroll, handlers, window, cx);
        self.apply(root, cx)
    }
}

impl SidebarPanelTemplate for ThemedSidebarPanelTemplate {
    fn render(
        &self,
        model: SidebarPanelEngineRenderModel,
        main_scroll: &ScrollContainer,
        handlers: SidebarPanelTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let direction = ReadingDirection::of(cx);
        let rtl = direction == LayoutDirection::RightToLeft;
        let mut icons = model.disclosure_icons;
        if rtl && icons.collapsed == crate::infra::icon::IconSource::Lucide(LucideIcon::ChevronRight) {
            icons.collapsed = crate::infra::icon::IconSource::Lucide(LucideIcon::ChevronLeft);
        }
        let SidebarPanelTemplateHandlers {
            row_bounds,
            row_hovers,
            row_mouse_downs,
            row_mouse_ups,
            row_mouse_up_outs,
            row_clicks,
            children_height_reports,
            rail_submenu_mouse_down_out,
            rail_submenu_context,
            rail_submenu_item_hovers,
            rail_submenu_child_hovers,
            rail_submenu_item_clicks,
            rail_submenu_bounds,
        } = handlers;
        let mut row_bounds = row_bounds.iter().cloned();
        let mut row_hovers = row_hovers.iter().cloned();
        let mut row_mouse_downs = row_mouse_downs.iter().cloned();
        let mut row_mouse_ups = row_mouse_ups.iter().cloned();
        let mut row_mouse_up_outs = row_mouse_up_outs.iter().cloned();
        let mut row_clicks = row_clicks.iter().cloned();
        let mut root = div()
            .id(model.id)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(theme.geometry().container_gap))
            .text_color(self.theme.foreground());

        if model.collapsed {
            let menu_name = model.rail_submenu.as_ref().and_then(|menu| {
                model
                    .rail_nodes
                    .iter()
                    .chain(&model.rail_footer_nodes)
                    .find(|node| node.id == menu.parent_node_id)
                    .and_then(|node| node.label.clone())
            });
            root = root.child(
                render_collapsed_rail_region(
                    model.rail_nodes,
                    &self.theme,
                    &mut row_bounds,
                    &mut row_hovers,
                    &mut row_mouse_downs,
                    &mut row_mouse_ups,
                    &mut row_mouse_up_outs,
                    &mut row_clicks,
                    &icons,
                    cx,
                )
                .flex_1(),
            );

            if !model.rail_footer_nodes.is_empty() {
                root = root.child(
                    render_collapsed_rail_region(
                        model.rail_footer_nodes,
                        &self.theme,
                        &mut row_bounds,
                        &mut row_hovers,
                        &mut row_mouse_downs,
                        &mut row_mouse_ups,
                        &mut row_mouse_up_outs,
                        &mut row_clicks,
                        &icons,
                        cx,
                    )
                    .pt(px(theme.geometry().footer_padding_top)),
                );
            }

            if let Some(rail_submenu) = model.rail_submenu {
                root = root.child(
                    deferred(render_rail_submenu_overlay(
                        rail_submenu,
                        menu_name,
                        model.selected_id,
                        self.floating_menu_theme.style().reading_direction(direction),
                        self.theme.geometry(),
                        rail_submenu_item_hovers,
                        rail_submenu_child_hovers,
                        rail_submenu_item_clicks,
                        rail_submenu_bounds,
                        rail_submenu_mouse_down_out.expect("rail submenu should have outside click handler"),
                        rail_submenu_context,
                        PopupSpace { viewport: window.viewport_size(), direction },
                    ))
                    .with_priority(1),
                );
            }

            return root;
        }

        if model.title.is_some() || model.subtitle.is_some() {
            root = root.child(render_title(model.title, model.subtitle, &self.theme, rtl));
        }

        if !model.header_nodes.is_empty() {
            root = root.child(
                render_region(
                    model.header_nodes,
                    &self.theme,
                    &mut row_bounds,
                    &mut row_hovers,
                    &mut row_mouse_downs,
                    &mut row_mouse_ups,
                    &mut row_mouse_up_outs,
                    &mut row_clicks,
                    &children_height_reports,
                    &icons,
                    cx,
                )
                .pb(px(theme.geometry().header_padding_bottom)),
            );
        }

        root = root.child(
            main_scroll
                .render(
                    render_region(
                        model.nodes,
                        &self.theme,
                        &mut row_bounds,
                        &mut row_hovers,
                        &mut row_mouse_downs,
                        &mut row_mouse_ups,
                        &mut row_mouse_up_outs,
                        &mut row_clicks,
                        &children_height_reports,
                        &icons,
                        cx,
                    )
                    .into_any_element(),
                )
                .flex_1()
                .min_h(px(SCROLL_REGION_MIN_HEIGHT)),
        );

        if !model.footer_nodes.is_empty() {
            root = root.child(
                render_region(
                    model.footer_nodes,
                    &self.theme,
                    &mut row_bounds,
                    &mut row_hovers,
                    &mut row_mouse_downs,
                    &mut row_mouse_ups,
                    &mut row_mouse_up_outs,
                    &mut row_clicks,
                    &children_height_reports,
                    &icons,
                    cx,
                )
                .pt(px(theme.geometry().footer_padding_top)),
            );
        }

        self.modifiers.apply(root, cx)
    }
}

fn sidebar_title_style(typography: &LumaTypography) -> LumaTextStyle {
    typography.text.label
}

/// Label metrics at body weight.
fn sidebar_subtitle_style(typography: &LumaTypography) -> LumaTextStyle {
    LumaTextStyle { weight: typography.text.body.weight, ..typography.text.label }
}

fn render_title(
    title: Option<SharedString>,
    subtitle: Option<SharedString>,
    theme: &Arc<dyn SidebarTheme>,
    rtl: bool,
) -> Div {
    let typography = theme.typography();
    let title_style = sidebar_title_style(&typography);
    let subtitle_style = sidebar_subtitle_style(&typography);
    let mut header = div()
        .flex()
        .flex_col()
        .gap(px(theme.geometry().title_gap))
        .pb(px(theme.geometry().title_padding_bottom))
        .when(rtl, |header| header.items_end().text_right());

    if let Some(title) = title {
        header = header.child(
            div()
                .flex()
                .items_center()
                .text_size(px(title_style.size))
                .line_height(px(title_style.line_height))
                .font_weight(title_style.weight)
                .child(title),
        );
    }

    if let Some(subtitle) = subtitle {
        header = header.child(
            div()
                .text_size(px(subtitle_style.size))
                .line_height(px(subtitle_style.line_height))
                .font_weight(subtitle_style.weight)
                .opacity(theme.geometry().subtitle_opacity)
                .child(subtitle),
        );
    }

    header
}

#[allow(clippy::too_many_arguments)]
fn render_region(
    nodes: Vec<RenderedNavNode>,
    theme: &Arc<dyn SidebarTheme>,
    row_bounds: &mut impl Iterator<Item = SidebarPanelBoundsHandler>,
    row_hovers: &mut impl Iterator<Item = SidebarPanelHoverHandler>,
    row_mouse_downs: &mut impl Iterator<Item = SidebarPanelMouseDownHandler>,
    row_mouse_ups: &mut impl Iterator<Item = SidebarPanelMouseUpHandler>,
    row_mouse_up_outs: &mut impl Iterator<Item = SidebarPanelMouseUpHandler>,
    row_clicks: &mut impl Iterator<Item = SidebarPanelClickHandler>,
    children_height_reports: &std::collections::HashMap<SharedString, SidebarPanelChildrenHeightHandler>,
    disclosure_icons: &DisclosureIcons,
    cx: &mut App,
) -> Div {
    let mut region = div().w_full().min_w(px(0.0)).flex().flex_col().gap(px(theme.geometry().region_gap));

    for node in nodes {
        region = region.child(render_node(
            node,
            theme,
            row_bounds,
            row_hovers,
            row_mouse_downs,
            row_mouse_ups,
            row_mouse_up_outs,
            row_clicks,
            children_height_reports,
            disclosure_icons,
            cx,
        ));
    }

    region
}

#[allow(clippy::too_many_arguments)]
fn render_collapsed_rail_region(
    nodes: Vec<RenderedNavNode>,
    theme: &Arc<dyn SidebarTheme>,
    row_bounds: &mut impl Iterator<Item = SidebarPanelBoundsHandler>,
    row_hovers: &mut impl Iterator<Item = SidebarPanelHoverHandler>,
    row_mouse_downs: &mut impl Iterator<Item = SidebarPanelMouseDownHandler>,
    row_mouse_ups: &mut impl Iterator<Item = SidebarPanelMouseUpHandler>,
    row_mouse_up_outs: &mut impl Iterator<Item = SidebarPanelMouseUpHandler>,
    row_clicks: &mut impl Iterator<Item = SidebarPanelClickHandler>,
    disclosure_icons: &DisclosureIcons,
    cx: &mut App,
) -> Div {
    let mut region = div().flex().flex_col().items_center().gap(px(theme.geometry().region_gap));

    for node in nodes {
        region = region.child(render_collapsed_rail_node(
            node,
            RowHandlers {
                bounds: row_bounds.next(),
                hover: row_hovers.next(),
                mouse_down: row_mouse_downs.next(),
                mouse_up: row_mouse_ups.next(),
                mouse_up_out: row_mouse_up_outs.next(),
                click: row_clicks.next(),
            },
            theme,
            disclosure_icons,
            cx,
        ));
    }

    region
}

#[allow(clippy::too_many_arguments)]
fn render_node(
    node: RenderedNavNode,
    theme: &Arc<dyn SidebarTheme>,
    row_bounds: &mut impl Iterator<Item = SidebarPanelBoundsHandler>,
    row_hovers: &mut impl Iterator<Item = SidebarPanelHoverHandler>,
    row_mouse_downs: &mut impl Iterator<Item = SidebarPanelMouseDownHandler>,
    row_mouse_ups: &mut impl Iterator<Item = SidebarPanelMouseUpHandler>,
    row_mouse_up_outs: &mut impl Iterator<Item = SidebarPanelMouseUpHandler>,
    row_clicks: &mut impl Iterator<Item = SidebarPanelClickHandler>,
    children_height_reports: &std::collections::HashMap<SharedString, SidebarPanelChildrenHeightHandler>,
    disclosure_icons: &DisclosureIcons,
    cx: &mut App,
) -> AnyElement {
    let RenderedNavNode {
        drop_layout,
        drag_drop,
        id,
        kind,
        label,
        description,
        icon,
        state,
        custom_element,
        focus_handle,
        has_children,
        expansion_progress,
        children_height_px,
        children,
        tooltip,
        ..
    } = node;
    let row = render_row(
        RowRenderInput {
            id: id.clone(),
            tooltip,
            kind,
            label,
            description,
            icon,
            state,
            custom_element,
            focus_handle,
            has_children,
            expansion_progress,
            disclosure_icons: disclosure_icons.clone(),
        },
        RowHandlers {
            bounds: row_bounds.next(),
            hover: row_hovers.next(),
            mouse_down: row_mouse_downs.next(),
            mouse_up: row_mouse_ups.next(),
            mouse_up_out: row_mouse_up_outs.next(),
            click: row_clicks.next(),
        },
        theme,
        cx,
    );
    let row = if let Some(binding) = drag_drop {
        binding
            .bind(
                div().id(gpui::SharedString::from(format!("{id}-drag-row"))).w_full().child(row),
                theme.drag_style(),
                cx,
            )
            .into_any_element()
    } else {
        row
    };
    let row = if let Some(motion) = drop_layout {
        motion.item(id.clone(), row)
    } else {
        row
    };
    let mut root = div()
        .id(id.clone())
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(theme.geometry().region_gap))
        .child(row);

    if !children.is_empty() {
        let height_report = children_height_reports.get(&id).cloned();
        let mut children_region = div().w_full().min_w(px(0.0)).flex().flex_col().gap(px(theme.geometry().region_gap));
        for child in children {
            children_region = children_region.child(render_node(
                child,
                theme,
                row_bounds,
                row_hovers,
                row_mouse_downs,
                row_mouse_ups,
                row_mouse_up_outs,
                row_clicks,
                children_height_reports,
                disclosure_icons,
                cx,
            ));
        }

        let mut clip = div().w_full().overflow_hidden().opacity(expansion_progress).flex_shrink_0();
        if children_height_px > f32::EPSILON {
            clip = clip.h(px(children_height_px * expansion_progress));
        } else if expansion_progress < 1.0 - f32::EPSILON {
            clip = clip.h(px(0.0));
        }
        if let Some(height_report) = height_report {
            let clip = clip.on_children_prepainted(move |bounds, window, cx| {
                let height = bounds.iter().map(|child| child.size.height.as_f32()).fold(0.0_f32, f32::max);
                if height > f32::EPSILON {
                    height_report(&height, window, cx);
                }
            });
            root = root.child(clip.child(children_region));
        } else {
            root = root.child(clip.child(children_region));
        }
    }

    root.into_any_element()
}

struct RowRenderInput {
    tooltip: Option<crate::infra::attachments::TooltipHandle>,
    id: SharedString,
    kind: NavNodeKind,
    label: Option<SharedString>,
    description: Option<SharedString>,
    icon: Option<LucideIcon>,
    state: super::NavNodeState,
    custom_element: Option<AnyElement>,
    focus_handle: Option<FocusHandle>,
    has_children: bool,
    expansion_progress: f32,
    disclosure_icons: DisclosureIcons,
}

struct RowHandlers {
    bounds: Option<SidebarPanelBoundsHandler>,
    hover: Option<SidebarPanelHoverHandler>,
    mouse_down: Option<SidebarPanelMouseDownHandler>,
    mouse_up: Option<SidebarPanelMouseUpHandler>,
    mouse_up_out: Option<SidebarPanelMouseUpHandler>,
    click: Option<SidebarPanelClickHandler>,
}

fn render_row(input: RowRenderInput, handlers: RowHandlers, theme: &Arc<dyn SidebarTheme>, cx: &mut App) -> AnyElement {
    if let Some(element) = input.custom_element {
        return div().w_full().child(element).into_any_element();
    }

    match input.kind {
        NavNodeKind::Section => render_section_row(
            input.label.unwrap_or_default(),
            theme,
            ReadingDirection::of(cx) == LayoutDirection::RightToLeft,
        )
        .into_any_element(),
        NavNodeKind::Item => render_item_row(input, handlers, theme, cx),
    }
}

fn render_section_row(label: SharedString, theme: &Arc<dyn SidebarTheme>, rtl: bool) -> Div {
    let resolved = super::resolve_sidebar_row(&theme.style(), false, InteractionState::default());
    let look = resolved.part(PartId::new("section"));
    let typography = look.typography(12.5, 18.0);

    div()
        .min_h(px(look.number("height")))
        .pt(px(theme.geometry().section_padding_top))
        .when(rtl, |row| row.text_right())
        .text_size(px(typography.size))
        .line_height(px(typography.line_height))
        .font_weight(typography.weight)
        .font_features(theme.section_font_features())
        .text_color(look.color("foreground"))
        .child(label)
}

fn navigation_state(node: &mut Node, current: bool, disabled: bool, popup: bool) {
    if current {
        node.set_aria_current(AriaCurrent::Page);
    }
    if disabled {
        node.set_disabled();
    }
    if popup {
        node.set_has_popup(HasPopup::Menu);
    }
}

fn accessible_row(
    row: Stateful<Div>,
    label: Option<SharedString>,
    description: Option<SharedString>,
    state: &super::NavNodeState,
    branch: bool,
) -> Stateful<Div> {
    let current = state.selected && !branch;
    let disabled = !state.enabled;
    let popup = branch && state.sidebar_collapsed;
    row.role(gpui::Role::Button)
        .debug_selector(|| format!("sidebar-row-{}", state.id))
        .when_some(label, |row, name| row.aria_label(name))
        .when_some(description, |row, text| row.aria_description(text))
        .when(branch, |row| row.aria_expanded(state.expanded))
        .a11y_synthetic_children(move |tree| navigation_state(tree.parent_node(), current, disabled, popup))
}

fn render_item_row(
    input: RowRenderInput,
    handlers: RowHandlers,
    theme: &Arc<dyn SidebarTheme>,
    cx: &mut App,
) -> AnyElement {
    let RowRenderInput {
        id,
        label,
        description,
        icon,
        state,
        focus_handle,
        has_children,
        expansion_progress,
        disclosure_icons,
        tooltip,
        ..
    } = input;
    let interaction = InteractionState {
        hovered: state.hovered,
        pressed: state.pressed,
        focused: state.focused,
        disabled: state.disabled,
        invalid: false,
    };
    // A branch row is never the current page.
    let resolved = super::resolve_sidebar_row(&theme.style(), !has_children && state.selected, interaction);
    let (root, look) = (resolved.root(), resolved.part(PartId::new("item")));
    let depth_indent = (root.number("item_icon_size") + look.number("gap")) * CHILD_DEPTH_INDENT_MULTIPLIER;
    let padding = look.number("padding_x");
    let indent = padding + state.depth as f32 * depth_indent;
    let direction = ReadingDirection::of(cx);
    let rtl = direction == LayoutDirection::RightToLeft;
    let mut row =
        accessible_row(div().id((id.clone(), 0usize)), label.clone(), description.clone(), &state, has_children)
            .w_full()
            .min_h(px(look.number("height")))
            .flex()
            .items_center()
            .gap(px(look.number("gap")))
            .when(rtl, |row| row.flex_row_reverse().text_right())
            .pl(px(if rtl { padding } else { indent }))
            .pr(px(if rtl { indent } else { padding }))
            .rounded(px(look.number("radius")))
            .text_size(px(look.typography(12.5, 18.0).size))
            .line_height(px(look.typography(12.5, 18.0).line_height))
            .text_color(look.color("foreground"))
            .font_weight(look.typography(12.5, 18.0).weight);

    if let Some(icon) = icon {
        row = row.child(render_lucide_icon(icon, look.color("foreground"), root.number("item_icon_size")));
    }

    let label = ResolvedLabel { title: label.unwrap_or_default(), description, direction };
    row = row.child(label.block(div(), 0.).flex_1().debug_selector(|| format!("sidebar-label-{id}")));

    if has_children {
        row = row.child(render_disclosure_icon(
            &disclosure_icons,
            expansion_progress,
            look.color("foreground"),
            theme.geometry().disclosure_icon_size,
        ));
    }

    if let Some(background) = look.painted("background") {
        row = row.bg(background);
    }

    row = row.relative().child(crate::infra::focus_adorner::FocusAdorner::new(theme.metrics().focus).overlay(
        look.painted("focus_border").unwrap_or_else(gpui::transparent_black),
        !interaction.disabled,
        look.number("radius"),
        true,
    ));

    if state.enabled {
        row = row.cursor_pointer();
    }
    // The fade follows the drawn state, which a state override can change; input follows `enabled`.
    row = crate::style::fade(row, look.opacity());

    let RowHandlers { bounds, hover, mouse_down, mouse_up, mouse_up_out, click } = handlers;
    let mut row = row;
    if state.focused
        && let Some(report) = bounds
    {
        row = row.on_prepaint(move |rect, window, cx| report(&rect, window, cx));
    }
    if state.enabled {
        if let Some(focus_handle) = focus_handle.as_ref() {
            row = row.track_focus(focus_handle);
        }
        if let Some(hover) = hover {
            row = row.on_hover(move |event, window, cx| hover(event, window, cx));
        }
        if let Some(mouse_down) = mouse_down {
            row = row.on_any_mouse_down(move |event, window, cx| mouse_down(event, window, cx));
        }
        if let Some(mouse_up) = mouse_up {
            row = row.on_mouse_up(MouseButton::Left, move |event, window, cx| mouse_up(event, window, cx));
        }
        if let Some(mouse_up_out) = mouse_up_out {
            row = row.on_mouse_up_out(MouseButton::Left, move |event, window, cx| mouse_up_out(event, window, cx));
        }
        if let Some(click) = click {
            row = row.on_click(move |event, window, cx| click(event, window, cx));
        }
    }

    if let Some(tip) = tooltip {
        row = tip.render(row, interaction, cx);
    }
    row.into_any_element()
}

fn render_collapsed_rail_node(
    node: RenderedNavNode,
    handlers: RowHandlers,
    theme: &Arc<dyn SidebarTheme>,
    disclosure_icons: &DisclosureIcons,
    cx: &mut App,
) -> AnyElement {
    let RenderedNavNode { id, label, description, icon, state, focus_handle, has_children, tooltip, .. } = node;
    let interaction = InteractionState {
        hovered: state.hovered,
        pressed: state.pressed,
        focused: state.focused,
        disabled: state.disabled,
        invalid: false,
    };
    // A branch row is never the current page.
    let resolved = super::resolve_sidebar_row(&theme.style(), !has_children && state.selected, interaction);
    let (root, look) = (resolved.root(), resolved.part(PartId::new("item")));
    let row_width = if has_children {
        rail_branch_button_width(look.number("height"), &theme.geometry())
    } else {
        look.number("height")
    };
    let rtl = ReadingDirection::of(cx) == LayoutDirection::RightToLeft;
    let mut row = accessible_row(div().id((id.clone(), 1usize)), label, description, &state, has_children)
        .w(px(row_width))
        .h(px(look.number("height")))
        .flex_none()
        .flex()
        .relative()
        .items_center()
        .justify_center()
        .rounded(px(look.number("radius")))
        .text_color(look.color("foreground"));

    if has_children {
        row = row.child(
            div()
                .absolute()
                .map(|icon| {
                    let inset = px(centered_icon_left(look.number("height"), root.number("item_icon_size")));
                    if rtl { icon.right(inset) } else { icon.left(inset) }
                })
                .top(px(centered_icon_left(look.number("height"), root.number("item_icon_size"))))
                .child(render_lucide_icon(
                    icon.expect("collapsed rail nodes always have icons"),
                    look.color("foreground"),
                    root.number("item_icon_size"),
                )),
        );
        row = row.child(
            div()
                .absolute()
                .map(|marker| {
                    let inset = px(rail_branch_indicator_left(look.number("height"), &theme.geometry()));
                    if rtl { marker.right(inset) } else { marker.left(inset) }
                })
                .top(px(centered_icon_left(look.number("height"), theme.geometry().rail_branch_indicator_size)))
                .child(render_icon_source(
                    &disclosure_icons.collapsed,
                    look.color("foreground"),
                    theme.geometry().rail_branch_indicator_size,
                )),
        );
    } else {
        row = row.child(render_lucide_icon(
            icon.expect("collapsed rail nodes always have icons"),
            look.color("foreground"),
            root.number("item_icon_size"),
        ));
    }

    if let Some(background) = look.painted("background") {
        row = row.bg(background);
    }

    row = row.relative().child(crate::infra::focus_adorner::FocusAdorner::new(theme.metrics().focus).overlay(
        look.painted("focus_border").unwrap_or_else(gpui::transparent_black),
        !interaction.disabled,
        look.number("radius"),
        true,
    ));

    if state.enabled {
        row = row.cursor_pointer();
    }
    // The fade follows the drawn state, which a state override can change; input follows `enabled`.
    row = crate::style::fade(row, look.opacity());

    let RowHandlers { bounds, hover, mouse_down, mouse_up, mouse_up_out, click } = handlers;
    if state.enabled {
        if let Some(focus_handle) = focus_handle.as_ref() {
            row = row.track_focus(focus_handle);
        }
        if let Some(hover) = hover {
            row = row.on_hover(move |event, window, cx| hover(event, window, cx));
        }
        if let Some(mouse_down) = mouse_down {
            row = row.on_any_mouse_down(move |event, window, cx| mouse_down(event, window, cx));
        }
        if let Some(mouse_up) = mouse_up {
            row = row.on_mouse_up(MouseButton::Left, move |event, window, cx| mouse_up(event, window, cx));
        }
        if let Some(mouse_up_out) = mouse_up_out {
            row = row.on_mouse_up_out(MouseButton::Left, move |event, window, cx| mouse_up_out(event, window, cx));
        }
        if let Some(click) = click {
            row = row.on_click(move |event, window, cx| click(event, window, cx));
        }
    }

    if let Some(tip) = tooltip {
        row = tip.render(row, interaction, cx);
    }
    if let Some(bounds) = bounds {
        div()
            .on_children_prepainted(move |child_bounds, window, cx| {
                if let Some(child_bounds) = child_bounds.first() {
                    bounds(child_bounds, window, cx);
                }
            })
            .child(row)
            .into_any_element()
    } else {
        row.into_any_element()
    }
}

fn menu_item_node(item: &MenuItem, expanded: bool, current: bool) -> Node {
    let mut node = Node::new(gpui::Role::MenuItem);
    node.set_label(item.label_text().to_string());
    if let Some(description) = item.description_text() {
        node.set_description(description.to_string());
    }
    let branch = !item.submenu_items().is_empty();
    navigation_state(&mut node, current && !branch, !item.is_enabled(), branch);
    if branch {
        node.set_expanded(expanded);
    }
    node
}

#[allow(clippy::too_many_arguments)]
fn render_rail_submenu_overlay(
    submenu: RenderedRailSubmenu,
    name: Option<SharedString>,
    current: Option<SharedString>,
    menu_style: crate::style::StyleBinding,
    geometry: crate::theme::stylesheet::SidebarGeometry,
    item_hovers: Vec<FloatingMenuHoverHandler>,
    submenu_hovers: Vec<Vec<FloatingMenuHoverHandler>>,
    item_clicks: Vec<FloatingMenuClickHandler>,
    bounds_handler: Option<SidebarPanelBoundsHandler>,
    mouse_down_out: SidebarPanelMouseDownHandler,
    context: Option<SidebarPanelMouseDownHandler>,
    viewport: PopupSpace,
) -> impl IntoElement {
    let menu = ThemedFloatingMenuTemplate::shared()
        .render_panes(
            &FloatingMenuRenderModel {
                id: &submenu.id,
                items: &submenu.items,
                open_submenu: submenu.open_submenu,
                active_path: submenu.active_path,
                highlight: None,
                submenu_presence: crate::motion::overlay_presence::OverlayPresence::new(true, false),
                style: menu_style,
                disclosure_icons: &DisclosureIcons::default(),
                submenu_transition: None,
            },
            FloatingMenuTemplateHandlers { item_hovers, submenu_hovers, controlled_hover: false, item_clicks },
            Some(Box::new(move |event, window, cx| mouse_down_out(event, window, cx))),
        )
        .debug_selector(|| "sidebar-rail-menu".into());

    // Beside the rail row, flipping to the other side at the window edge (#433).
    let placement = PopupPlacementRequest::new(submenu.parent_bounds, PopupSide::End, viewport)
        .flip(true)
        .gap(px(geometry.rail_submenu_offset_x))
        .content_size(submenu.content_size)
        .window_margin(px(geometry.window_margin))
        .resolve();
    let content_size = submenu.content_size.unwrap_or_default();
    let offset = submenu.presence.adjust_offset(placement.offset, content_size);
    let open = submenu.presence.is_logical_open();
    let menu = menu
        .role(gpui::Role::Menu)
        .when_some(name, |menu, name| menu.aria_label(name))
        .a11y_synthetic_children(move |tree| {
            if !open {
                tree.parent_node().set_hidden();
                return;
            }
            // Both panes are deferred. Publish only the displayed items, with stable keys.
            let mut push = |item: &MenuItem, path: MenuPath, expanded: bool| {
                let id = tree.synthetic_node_id(item.id());
                let node = menu_item_node(item, expanded, current.as_ref() == Some(item.id()));
                if tree.push_child(id, node) && submenu.active_path == Some(path) {
                    tree.parent_node().set_active_descendant(id);
                }
            };
            for (index, item) in submenu.items.iter().enumerate() {
                let open = submenu.open_submenu == Some(index);
                push(item, MenuPath::Root(index), open);
                if open {
                    for (child, item) in item.submenu_items().iter().enumerate() {
                        push(item, MenuPath::Submenu { parent: index, child }, false);
                    }
                }
            }
        });
    let content = if let Some(bounds_handler) = bounds_handler {
        div()
            .on_prepaint(move |bounds, window, cx| {
                bounds_handler(&bounds, window, cx);
            })
            .when_some(context, |content, context| {
                content.on_mouse_down(MouseButton::Right, move |event, window, cx| context(event, window, cx))
            })
            .opacity(submenu.presence.opacity())
            .child(menu)
    } else {
        div().opacity(submenu.presence.opacity()).child(menu)
    };

    anchored()
        .snap_to_window_with_margin(px(geometry.window_margin))
        .anchor(placement.anchor)
        .position(placement.position)
        .offset(offset)
        .child(content)
}

fn rail_branch_indicator_left(button_height: f32, geometry: &crate::theme::stylesheet::SidebarGeometry) -> f32 {
    button_height + geometry.rail_branch_overhang - geometry.rail_branch_indicator_size
}

fn rail_branch_button_width(button_height: f32, geometry: &crate::theme::stylesheet::SidebarGeometry) -> f32 {
    button_height.max(rail_branch_indicator_left(button_height, geometry) + geometry.rail_branch_indicator_size)
}

fn centered_icon_left(button_height: f32, icon_size: f32) -> f32 {
    (button_height - icon_size) * 0.5
}

fn render_lucide_icon(icon: LucideIcon, color: gpui::Hsla, size: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .child(crate::infra::icon::lucide_icon(icon, color, size))
        .into_any_element()
}

#[cfg(all(test, feature = "test-support"))]
mod focus_tests {
    use super::*;

    #[test]
    fn rail_and_expanded_rows_share_localized_names_and_never_expose_ids() {
        use gpui::Element;
        use crate::infra::label::{Label, UiText};
        use crate::controls::sidebar::engine::{NavNode, SidebarPanelEngine, SidebarPanelEngineBuilder};
        use crate::infra::popup_placement::set_layout_direction;
        let localized = |english: &'static str, arabic: &'static str| {
            UiText::localized(move |cx| {
                if ReadingDirection::of(cx) == LayoutDirection::RightToLeft {
                    arabic.into()
                } else {
                    english.into()
                }
            })
        };
        let mut app = gpui::TestAppContext::single();
        let (engine, cx) =
            app.add_window_view(|_, cx| {
                SidebarPanelEngine::from_builder(
                    SidebarPanelEngineBuilder::new("sidebar")
                        .title(localized("Pages", "الصفحات"))
                        .selected_id("internal-id")
                        .item(NavNode::new("internal-id").icon(LucideIcon::Folder).label(
                            Label::new(localized("Files", "الملفات")).description(localized("Recent", "الأخيرة")),
                        ))
                        .item(NavNode::new("internal-only").icon(LucideIcon::Settings)),
                    cx,
                )
            });
        for (collapsed, direction, title, name, description) in [
            (false, LayoutDirection::LeftToRight, "Pages", "Files", "Recent"),
            (false, LayoutDirection::RightToLeft, "الصفحات", "الملفات", "الأخيرة"),
            (true, LayoutDirection::RightToLeft, "الصفحات", "الملفات", "الأخيرة"),
        ] {
            cx.update(|window, app| {
                set_layout_direction(direction, app);
                engine.update(app, |view, cx| {
                    view.set_collapsed(collapsed, cx);
                    let model = view.render_model(window, cx);
                    assert_eq!(model.title.as_deref(), Some(title));
                    let rows = if collapsed { model.rail_nodes } else { model.nodes };
                    for (index, row) in rows.into_iter().enumerate() {
                        let element = accessible_row(div().id("row"), row.label, row.description, &row.state, false);
                        let mut node = Node::new(element.a11y_role().unwrap());
                        element.write_a11y_info(&mut node);
                        assert_eq!(node.label(), (index == 0).then_some(name));
                        assert_eq!(node.description(), (index == 0).then_some(description));
                        assert_eq!(row.state.selected, index == 0);
                    }
                });
            });
        }
        let item = MenuItem::new("private").label(Label::new("الصفحات").description("الأخيرة"));
        let current = menu_item_node(&item, false, true);
        assert_eq!(current.aria_current(), Some(AriaCurrent::Page));
        assert_eq!(current.label(), Some("الصفحات"));
        assert_eq!(current.description(), Some("الأخيرة"));
        let branch = menu_item_node(&item.enabled(false).submenu([MenuItem::new("child")]), true, true);
        assert!(branch.is_disabled());
        assert_eq!(branch.is_expanded(), Some(true));
        assert_eq!(branch.has_popup(), Some(HasPopup::Menu));
        assert_eq!(branch.aria_current(), None);
    }

    #[test]
    fn sidebar_rows_keep_bounds_when_the_focus_border_appears() {
        for collapsed in [false, true] {
            for has_children in [false, true] {
                let theme = default_sidebar_theme();
                crate::infra::focus_adorner::testing::assert_stable_layout(move |interaction, selected, _, cx| {
                    let id: SharedString = "node".into();
                    let state = super::super::NavNodeState {
                        id: id.clone(),
                        depth: 0,
                        sidebar_collapsed: collapsed,
                        index: 0,
                        sibling_count: 1,
                        selected,
                        hovered: interaction.hovered,
                        pressed: interaction.pressed,
                        focused: interaction.focused,
                        expanded: false,
                        enabled: !interaction.disabled,
                        disabled: interaction.disabled,
                    };
                    let handlers = RowHandlers {
                        bounds: None,
                        hover: None,
                        mouse_down: None,
                        mouse_up: None,
                        mouse_up_out: None,
                        click: None,
                    };
                    if collapsed {
                        render_collapsed_rail_node(
                            RenderedNavNode {
                                drop_layout: None,
                                drag_drop: None,
                                tooltip: None,
                                id,
                                kind: NavNodeKind::Item,
                                label: Some("Node".into()),
                                description: None,
                                icon: Some(LucideIcon::Folder),
                                badge: None,
                                action_label: None,
                                state,
                                custom_element: None,
                                focus_handle: None,
                                has_children,
                                expansion_progress: 0.,
                                children_height_px: 0.,
                                children: Vec::new(),
                            },
                            handlers,
                            &theme,
                            &DisclosureIcons::default(),
                            cx,
                        )
                    } else {
                        render_item_row(
                            RowRenderInput {
                                tooltip: None,
                                id,
                                kind: NavNodeKind::Item,
                                label: Some("Node".into()),
                                description: None,
                                icon: None,
                                state,
                                custom_element: None,
                                focus_handle: None,
                                has_children,
                                expansion_progress: 0.,
                                disclosure_icons: DisclosureIcons::default(),
                            },
                            handlers,
                            &theme,
                            cx,
                        )
                    }
                });
            }
        }
    }
}
