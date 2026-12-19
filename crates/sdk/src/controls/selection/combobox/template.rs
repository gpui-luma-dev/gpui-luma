use crate::infra::template::ModifiedElementTemplate;
use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, ScrollEvent,
    SharedString, Stateful, Window, div, prelude::*, px,
};

use crate::motion::overlay_presence::OverlayPresence;

pub type ComboBoxKeyDownHandler = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App) + 'static>;
pub type ComboBoxScrollWheelHandler = Box<dyn Fn(&ScrollEvent, &mut Window, &mut App) + 'static>;
pub type ComboBoxClearClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type ComboBoxTriggerClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type ComboBoxTriggerMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type ComboBoxTriggerBoundsHandler = Box<dyn Fn(&Bounds<Pixels>, &mut Window, &mut App) + 'static>;
pub type ComboBoxTemplateModifier = Box<dyn Fn(AnyElement, &mut App) -> AnyElement + Send + Sync + 'static>;

pub type ComboBoxClearAccessibility = Box<dyn FnOnce(Stateful<gpui::Div>) -> Stateful<gpui::Div>>;

pub struct ComboBoxTemplateHandlers {
    /// Apply the optional accessible name and activation to the clear button.
    pub clear_button_accessibility: ComboBoxClearAccessibility,
    pub key_down: ComboBoxKeyDownHandler,
    pub scroll_wheel: ComboBoxScrollWheelHandler,
    pub clear_click: ComboBoxClearClickHandler,
    pub trigger_click: ComboBoxTriggerClickHandler,
    pub trigger_mouse_down: ComboBoxTriggerMouseDownHandler,
    pub trigger_bounds: ComboBoxTriggerBoundsHandler,
}

fn noop_key_down(_: &KeyDownEvent, _: &mut Window, _: &mut App) {}
fn noop_scroll_wheel(_: &ScrollEvent, _: &mut Window, _: &mut App) {}
fn noop_click(_: &ClickEvent, _: &mut Window, _: &mut App) {}
fn noop_mouse_down(_: &MouseDownEvent, _: &mut Window, _: &mut App) {}
fn noop_bounds(_: &Bounds<Pixels>, _: &mut Window, _: &mut App) {}

impl Default for ComboBoxTemplateHandlers {
    fn default() -> Self {
        Self {
            key_down: Box::new(noop_key_down),
            scroll_wheel: Box::new(noop_scroll_wheel),
            clear_button_accessibility: Box::new(std::convert::identity),
            clear_click: Box::new(noop_click),
            trigger_click: Box::new(noop_click),
            trigger_mouse_down: Box::new(noop_mouse_down),
            trigger_bounds: Box::new(noop_bounds),
        }
    }
}

pub struct ComboBoxRenderModel {
    /// Captured shared default glyph choices.
    pub icons: crate::theme::stylesheet::IconsStylesheet,
    /// Captured and size-resolved affordance geometry.
    pub geometry: crate::theme::stylesheet::ComboBoxGeometry,
    pub textfield: AnyElement,
    pub query_is_empty: bool,
    pub show_down_arrow: bool,
    pub show_clear_button: bool,
    pub full_width: bool,
    pub minimum_trigger_width: Pixels,
    pub status_label: SharedString,
    pub status_detail: SharedString,
    pub status_color: Hsla,
    pub muted_text_color: Hsla,
    pub popup_bounds: Option<Bounds<Pixels>>,
    /// The popup panel's style (a `floating_menu` binding, #433).
    pub popup_menu: crate::style::StyleBinding,
    pub popup_content: Option<AnyElement>,
    pub presence: OverlayPresence,
}

pub trait ComboBoxTemplate: Send + Sync {
    fn render(
        &self,
        model: ComboBoxRenderModel,
        handlers: ComboBoxTemplateHandlers,
        _window: &mut Window,
        _cx: &mut App,
    ) -> AnyElement;
}

/// The buttons overlay the field. Reserve the same space for text and hit testing.
#[derive(Clone, Copy)]
pub(super) struct ButtonLayout {
    arrow_left: bool,
    clear_left: bool,
    clear_inset: f32,
    pub(super) text_insets: (f32, f32),
}

impl ButtonLayout {
    pub(super) fn resolve(
        menu: &crate::style::StyleBinding,
        geometry: &crate::theme::stylesheet::ComboBoxGeometry,
        arrow: bool,
        clear: bool,
        cx: &App,
    ) -> Self {
        use crate::style::{StyleBinding, ThemeSource};
        use crate::style::lss::{InlinePosition, Prop};

        let style = StyleBinding::new("combobox", ThemeSource::Fixed(menu.theme()))
            .reading_direction(crate::infra::label::ReadingDirection::of(cx))
            .resolve(&[], 1.);
        let left = |name| style.root().get(Prop::new(name)) == Some(InlinePosition::Left);
        let arrow_left = left("arrow_position");
        let clear_left = left("clear_button_position");
        let width = geometry.affordance_width;
        let inset = geometry.affordance_inset;
        let clear_inset = if arrow && arrow_left == clear_left {
            inset + width + geometry.affordance_gap
        } else {
            inset
        };
        let text_inset = |side| {
            if clear && clear_left == side {
                clear_inset + width
            } else if arrow && arrow_left == side {
                inset + width
            } else {
                0.
            }
        };
        Self { arrow_left, clear_left, clear_inset, text_insets: (text_inset(true), text_inset(false)) }
    }
}

pub struct DefaultComboBoxTemplate;

pub fn default_combobox_template() -> Arc<dyn ComboBoxTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn ComboBoxTemplate>> = OnceLock::new();
    TEMPLATE.get_or_init(|| Arc::new(DefaultComboBoxTemplate)).clone()
}

impl ComboBoxTemplate for DefaultComboBoxTemplate {
    fn render(
        &self,
        model: ComboBoxRenderModel,
        handlers: ComboBoxTemplateHandlers,
        _window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let layout = ButtonLayout::resolve(
            &model.popup_menu,
            &model.geometry,
            model.show_down_arrow,
            model.show_clear_button,
            cx,
        );
        let ComboBoxTemplateHandlers {
            key_down,
            scroll_wheel,
            clear_click,
            clear_button_accessibility,
            trigger_click,
            trigger_mouse_down,
            trigger_bounds,
        } = handlers;

        let button = |id: &'static str, left: bool, inset: f32, role| {
            let button = div()
                .id(id)
                .debug_selector(|| id.into())
                .absolute()
                .top(px(0.))
                .h_full()
                .w(px(model.geometry.affordance_width))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(model.muted_text_color)
                .hover(|style| style.text_color(model.status_color))
                .child(crate::infra::icon::render_icon_source(
                    &model.icons.resolve(role),
                    model.muted_text_color,
                    model.geometry.affordance_icon_size,
                ));
            if left {
                button.left(px(inset))
            } else {
                button.right(px(inset))
            }
        };

        div()
            .when(model.full_width, |root| root.w_full())
            .flex()
            .flex_col()
            .on_key_down(key_down)
            .on_scroll(scroll_wheel)
            .child(
                div()
                    .on_children_prepainted(move |bounds, window, cx| {
                        if let Some(bounds) = bounds.first() {
                            trigger_bounds(bounds, window, cx);
                        }
                    })
                    .on_mouse_down(MouseButton::Left, trigger_mouse_down)
                    .min_w(model.minimum_trigger_width)
                    .when(model.full_width, |row| row.w_full())
                    .relative()
                    .child(model.textfield)
                    .when(model.show_down_arrow, |row| {
                        row.child(
                            button(
                                "combobox-arrow",
                                layout.arrow_left,
                                model.geometry.affordance_inset,
                                crate::theme::stylesheet::IconRole::MenuCollapsed,
                            )
                            .on_click(trigger_click),
                        )
                    })
                    .when(model.show_clear_button && !model.query_is_empty, |row| {
                        row.child(
                            clear_button_accessibility(button(
                                "combobox-clear",
                                layout.clear_left,
                                layout.clear_inset,
                                crate::theme::stylesheet::IconRole::Clear,
                            ))
                            .on_click(clear_click),
                        )
                    }),
            )
            .when_some(model.popup_content, |root, popup_content| {
                root.child(div().opacity(model.presence.opacity()).child(popup_content))
            })
            .into_any_element()
    }
}

impl ComboBoxTemplate for ModifiedElementTemplate<dyn ComboBoxTemplate, AnyElement> {
    fn render(
        &self,
        model: ComboBoxRenderModel,
        handlers: ComboBoxTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let element = self.base.render(model, handlers, window, cx);

        self.apply(element, cx)
    }
}

pub(super) fn template_with_modifier<F>(template: Arc<dyn ComboBoxTemplate>, modifier: F) -> Arc<dyn ComboBoxTemplate>
where
    F: Fn(AnyElement, &mut App) -> AnyElement + Send + Sync + 'static,
{
    Arc::new(ModifiedElementTemplate::new(template, Box::new(modifier)))
}

pub use super::items_template::{
    ComboBoxItemsRenderModel, ComboBoxItemsTemplate, ComboBoxItemsTemplateHandlers, default_combobox_items_template,
};
