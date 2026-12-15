//! The Parley text field's chrome template (#105): a lab copy of the SDK's `ThemedTextFieldTemplate` that draws the
//! field's box, placeholder, prefix icon and focus ring, and leaves the text to a **content slot**.
//!
//! The SDK template draws the text itself, with a `shape_line` canvas inside its text viewport. The Parley control
//! lays its own paragraph out, so the template takes the finished text element as `content` and puts it where the
//! SDK puts its canvas: over the placeholder, which sizes the field, inside the clipped text viewport. The control no
//! longer repeats the template's padding, icon and focus-gap geometry to place an overlay (the previous design).
use std::sync::Arc;

use gpui::{
    AnyElement, App, Div, DragMoveEvent, MouseButton, MouseDownEvent, MouseUpEvent, SharedString, Stateful, Window,
    div, prelude::*, px, svg,
};
use xgpui_luma::{
    controls::{
        button::ControlIcon,
        text::resolve_text_field,
        textfield::{TextFieldState, TextFieldTheme},
    },
    infra::{
        focus_adorner::FocusAdorner,
        icon::{lucide_icon, render_icon_source},
    },
    theme::stylesheet::{CommonStylesheet, IconRole, SharedGeometry},
    style::{
        StyleBinding,
        lss::{Overrides, Resolved},
    },
};

use super::Face;

/// What the chrome draws: the field's box and placeholder in `state`, not its text, caret or scroll, which belong to
/// the content.
pub struct FieldChrome<'a> {
    pub id: &'a SharedString,
    pub placeholder: &'a SharedString,
    /// Whether the placeholder shows (an empty, unfocused field). It is always laid out, so it sizes the field.
    pub show_placeholder: bool,
    pub prefix_icon: Option<&'a ControlIcon>,
    pub enabled: bool,
    pub full_width: bool,
    pub state: TextFieldState,
    pub style: Arc<Resolved>,
}

/// What a text area's chrome draws: as [`FieldChrome`], with the visible rows (the area is `rows` lines tall) in place
/// of the one-line field's prefix icon.
pub struct AreaChrome<'a> {
    pub id: &'a SharedString,
    pub placeholder: &'a SharedString,
    /// Whether the placeholder shows (an empty, unfocused area).
    pub show_placeholder: bool,
    pub enabled: bool,
    pub full_width: bool,
    /// Lines the text viewport shows.
    pub rows: usize,
    pub state: TextFieldState,
    pub style: Arc<Resolved>,
}

/// Adjusts the template's root element, as `TextFieldBuilder::with_template_modifier`.
pub type TemplateModifier = Box<dyn Fn(Stateful<Div>, &FieldChrome<'_>) -> Stateful<Div> + Send + Sync + 'static>;

/// `text` as static content for a chrome drawn without a live control (a State matrix cell): one line in the field's
/// text colour and size, where the control's own paragraph would be.
pub fn static_content(style: &Resolved, text: SharedString) -> AnyElement {
    let look = Face::read(style);
    div()
        .size_full()
        .flex()
        .items_center()
        .text_color(look.foreground)
        .text_size(px(look.typography.size))
        .line_height(px(look.typography.line_height))
        .font_family(look.font_family.clone())
        .child(text)
        .into_any_element()
}

/// The drag that resizes a text area from its handle: it carries the area's id and draws nothing.
#[derive(Clone)]
pub struct AreaResizeDrag {
    pub id: SharedString,
}

impl gpui::Render for AreaResizeDrag {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

pub type MouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type MouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;
pub type ResizeDragHandler = Box<dyn Fn(&DragMoveEvent<AreaResizeDrag>, &mut Window, &mut App) + 'static>;

/// What a text area's chrome forwards to the control: the keyboard, and the resize handle's press, release and drag.
pub struct AreaHandlers {
    pub key_down: KeyDownHandler,
    pub resize_down: MouseDownHandler,
    pub resize_up: MouseUpHandler,
    pub resize_drag: ResizeDragHandler,
}

/// What the chrome's root forwards to the control. Pointer input is the control's own (it handles it on a wrapper and
/// captures drags window-wide), so only the keyboard comes through the template.
pub struct FieldHandlers {
    pub key_down: KeyDownHandler,
}

pub type KeyDownHandler = Box<dyn Fn(&gpui::KeyDownEvent, &mut Window, &mut App) + 'static>;

impl FieldHandlers {
    /// Handlers that do nothing, for a chrome drawn without a live control.
    pub fn inert() -> Self {
        Self { key_down: Box::new(|_, _, _| {}) }
    }
}

/// The drag a press in the field starts. It carries nothing and draws nothing: registering it claims the gesture, as the
/// SDK field's drag does, so a parent that pans or drags on a press (the Workshop's stage, a draggable tab) does not take
/// a drag that selects text.
#[derive(Clone)]
struct FieldDrag;

impl gpui::Render for FieldDrag {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Draws a one-line Parley field's chrome around `content`.
pub trait ParleyFieldTemplate: Send + Sync {
    /// The `textfield` binding the field draws from (#433).
    fn style(&self) -> StyleBinding;

    /// The field's resolved style in `state`, with `overrides` set over it: the field draws from its root.
    fn resolve_style(&self, state: TextFieldState, enabled: bool, overrides: &Overrides) -> Arc<Resolved> {
        resolve_text_field(&self.style().with_overrides(overrides), state, enabled)
    }

    /// The chrome with `content` in the text slot. The root carries `handlers` and the focus ring.
    fn render(
        &self,
        chrome: &FieldChrome<'_>,
        content: AnyElement,
        handlers: FieldHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;

    /// A text area's chrome with `content` in the text slot: the box, the focus ring and, while enabled, the resize
    /// handle at the bottom-right corner. `scrollbar` is the vertical bar while the text overflows: the box reserves a
    /// gutter for it at the right edge.
    fn render_area(
        &self,
        chrome: &AreaChrome<'_>,
        content: AnyElement,
        scrollbar: Option<AnyElement>,
        handlers: AreaHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

/// The chrome drawn from a [`TextFieldTheme`], with optional root modifiers.
pub struct ThemedParleyFieldTemplate {
    theme: Arc<dyn TextFieldTheme>,
    modifiers: Vec<TemplateModifier>,
}

impl ThemedParleyFieldTemplate {
    pub fn new(theme: Arc<dyn TextFieldTheme>) -> Self {
        Self { theme, modifiers: Vec::new() }
    }

    /// Adjust the root element after it is built, in registration order.
    pub fn with_modifiers(mut self, modifiers: Vec<TemplateModifier>) -> Self {
        self.modifiers = modifiers;
        self
    }
}

impl ParleyFieldTemplate for ThemedParleyFieldTemplate {
    fn style(&self) -> StyleBinding {
        self.theme.style()
    }

    fn render(
        &self,
        chrome: &FieldChrome<'_>,
        content: AnyElement,
        handlers: FieldHandlers,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Stateful<Div> {
        let look = Face::read(&chrome.style);
        let line_height = px(look.typography.line_height);

        // Keep intrinsic placeholder measurement independent of focus: the content paints over the same viewport
        // instead of replacing its layout subtree.
        let mut text_viewport = div()
            .relative()
            .min_w(px(0.0))
            .flex_1()
            .h(line_height)
            .overflow_hidden()
            .text_color(look.placeholder)
            .child(div().opacity(if chrome.show_placeholder { 1.0 } else { 0.0 }).child(chrome.placeholder.clone()))
            .child(div().absolute().inset_0().overflow_hidden().child(content));

        if let Some(icon) = chrome.prefix_icon {
            text_viewport = div()
                .min_w(px(0.0))
                .flex_1()
                .flex()
                .items_center()
                .gap(px(look.gap))
                .child(render_prefix_icon(icon, look.icon, look.icon_size))
                .child(text_viewport);
        }

        // Always fill the focus-ring root so a stretched ring cannot leave a content-sized entry box centered inside
        // it (for example fixed-width hosts without full_width).
        let focused = chrome.state.focused && chrome.state.focus_visible && chrome.enabled;
        let focus = FocusAdorner::new(self.theme.metrics().focus);
        let focus_extent = focus.extent();

        let mut control = div()
            .id("control")
            .relative()
            .w_full()
            .min_w(px(0.0))
            .h(px(look.min_height))
            .flex()
            .items_center()
            .px(px(look.padding_x))
            .py(px(look.padding_y))
            .bg(look.background)
            .border(px(look.border_width))
            .border_color(look.border)
            .rounded(px(look.radius))
            .text_size(px(look.typography.size))
            .line_height(px(look.typography.line_height))
            .font_family(look.font_family.clone())
            .font_weight(look.typography.weight)
            .when(chrome.enabled, |root| root.cursor_text())
            .when(!chrome.enabled, |root| root.cursor_not_allowed())
            .when(look.opacity < 1.0, |root| root.opacity(look.opacity))
            .child(text_viewport);

        if chrome.enabled
            && let Some(shadows) = look.shadow.clone().filter(|shadows| !shadows.is_empty())
        {
            control = control.shadow(shadows);
        }

        let adorned = div().id("adorned").relative().child(control);
        let mut root = div().id(chrome.id.clone()).relative();
        if focus_extent > 0.0 {
            root = root.p(px(focus_extent)).child(adorned);
        } else {
            root = root.child(adorned);
        }
        if chrome.full_width {
            root = root.w_full();
        }

        root = root.on_key_down(handlers.key_down).on_drag(FieldDrag, |drag, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| drag.clone())
        });

        root = root.child(focus.overlay(look.focus_border, focused, look.radius, false));

        self.modifiers.iter().fold(root, |root, modifier| modifier(root, chrome))
    }

    fn render_area(
        &self,
        chrome: &AreaChrome<'_>,
        content: AnyElement,
        scrollbar: Option<AnyElement>,
        handlers: AreaHandlers,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Stateful<Div> {
        let look = Face::read(&chrome.style);
        let geometry = SharedGeometry::sdk();
        let line_height = px(look.typography.line_height);
        let viewport_height = line_height * chrome.rows.max(1) as f32;
        let control_height = viewport_height + px(2.0 * (look.padding_y + look.border_width));

        // The placeholder fills the viewport while the area is empty; the content paints over the same viewport.
        let text_viewport = div()
            .relative()
            .min_w(px(0.0))
            .flex_1()
            .w_full()
            .h(viewport_height)
            .overflow_hidden()
            .when(chrome.show_placeholder, |viewport| {
                viewport.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .overflow_hidden()
                        .text_color(look.placeholder)
                        .child(chrome.placeholder.clone()),
                )
            })
            .child(div().absolute().inset_0().overflow_hidden().child(content));

        let scrollbar_width = px(geometry.textarea_scrollbar_width);
        let resize_color = look.border.opacity(geometry.textarea_resize_opacity);
        let resize_handle = div()
            .id("resize-handle")
            .absolute()
            .right(px(geometry.textarea_resize_inset))
            .bottom(px(geometry.textarea_resize_inset))
            .w(px(geometry.textarea_resize_hit_size))
            .h(px(geometry.textarea_resize_hit_size))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, handlers.resize_down)
            .on_mouse_up(MouseButton::Left, handlers.resize_up)
            .on_drag(AreaResizeDrag { id: chrome.id.clone() }, |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
            .on_drag_move(handlers.resize_drag)
            .child(
                div()
                    .size(px(geometry.textarea_resize_icon_size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(geometry.textarea_resize_icon_size))
                    .line_height(px(geometry.textarea_resize_icon_size))
                    .text_color(resize_color)
                    .child(render_icon_source(
                        &CommonStylesheet::sdk_default().icons.resolve(IconRole::TextareaResize),
                        resize_color,
                        geometry.textarea_resize_icon_size,
                    )),
            );

        let mut control = div()
            .id("control")
            .relative()
            .w_full()
            .h(control_height)
            .flex()
            .items_start()
            .pl(px(look.padding_x))
            .pr(px(look.padding_x) + if scrollbar.is_some() { scrollbar_width } else { px(0.0) })
            .py(px(look.padding_y))
            .bg(look.background)
            .border(px(look.border_width))
            .border_color(look.border)
            .rounded(px(look.radius))
            .font_family(look.font_family.clone())
            .text_size(px(look.typography.size))
            .line_height(line_height)
            .when(chrome.enabled, |control| control.cursor_text())
            .when(!chrome.enabled, |control| control.cursor_not_allowed())
            .when(look.opacity < 1.0, |control| control.opacity(look.opacity))
            .child(text_viewport)
            .when_some(scrollbar, |control, bar| {
                control.child(
                    div()
                        .absolute()
                        .top(px(geometry.textarea_scrollbar_inset))
                        .right(px(geometry.textarea_scrollbar_inset))
                        .bottom(px(geometry.textarea_scrollbar_inset))
                        .w(scrollbar_width)
                        .flex()
                        .justify_center()
                        .child(bar),
                )
            })
            .when(chrome.enabled, |control| control.child(resize_handle));

        if chrome.enabled
            && let Some(shadows) = look.shadow.clone().filter(|shadows| !shadows.is_empty())
        {
            control = control.shadow(shadows);
        }

        let focused = chrome.state.focused && chrome.state.focus_visible && chrome.enabled;
        let focus = FocusAdorner::new(self.theme.metrics().focus);
        let focus_extent = focus.extent();
        let adorned = div().id("adorned").relative().child(control);
        let mut root = div().id(chrome.id.clone()).relative();
        if focus_extent > 0.0 {
            root = root.p(px(focus_extent)).child(adorned);
        } else {
            root = root.child(adorned);
        }
        if chrome.full_width {
            root = root.w_full();
        }
        root = root.on_key_down(handlers.key_down).on_drag(FieldDrag, |drag, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| drag.clone())
        });
        root = root.child(focus.overlay(look.focus_border, focused, look.radius, false));

        // The modifiers take the field's chrome; an area has no prefix icon.
        let as_field = FieldChrome {
            id: chrome.id,
            placeholder: chrome.placeholder,
            show_placeholder: chrome.show_placeholder,
            prefix_icon: None,
            enabled: chrome.enabled,
            full_width: chrome.full_width,
            state: chrome.state,
            style: chrome.style.clone(),
        };
        self.modifiers.iter().fold(root, |root, modifier| modifier(root, &as_field))
    }
}

fn render_prefix_icon(icon: &ControlIcon, color: gpui::Hsla, size: f32) -> AnyElement {
    match icon {
        ControlIcon::Lucide(icon) => div()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size))
            .line_height(px(size))
            .text_color(color)
            .child(lucide_icon(*icon, color, size))
            .into_any_element(),
        ControlIcon::SvgPath(path) => svg().size(px(size)).text_color(color).path(path.clone()).into_any_element(),
    }
}
