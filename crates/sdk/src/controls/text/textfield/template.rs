use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, App, Div, DragMoveEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Stateful, Window, div, px,
    prelude::*,
};

use super::{TextFieldDrag, TextFieldRenderModel, TextFieldState};
use crate::controls::text::{input_metrics, input_typography, resolve_text_field};
use crate::style::{PartRead, StyleBinding};
use crate::style::lss::Overrides;
use crate::style::lss::Resolved;
use crate::controls::textfield::{TextFieldTheme, default_textfield_theme};

/// The values a text field draws, read from its resolved style (#433).
#[derive(Clone)]
pub(super) struct FieldValues {
    pub opacity: f32,
    pub background: gpui::Hsla,
    pub paint: crate::controls::text::paragraph::TextPaint,
    pub border: gpui::Hsla,
    pub focus_border: gpui::Hsla,
    pub shadow: Option<Vec<gpui::BoxShadow>>,
    pub typography: crate::theme::LumaTextStyle,
    pub font_family: gpui::SharedString,
    pub min_height: f32,
    pub padding_left: f32,
    pub padding_right: f32,
    pub padding_y: f32,
    pub radius: f32,
    pub border_width: f32,
    pub focus: crate::theme::FocusMetricTokens,
}

impl FieldValues {
    pub(super) fn read(resolved: &Resolved) -> Self {
        let root = resolved.root();
        Self {
            opacity: root.opacity(),
            background: root.color("background"),
            paint: crate::controls::text::paragraph::TextPaint::read(resolved),
            border: root.color("border"),
            focus_border: root.color("focus_border"),
            shadow: root.box_shadow_opt(),
            typography: input_typography(root),
            font_family: root.font_family_name(),
            min_height: root.height().unwrap_or(0.0),
            padding_left: root.number("padding_x") + root.number("content_inset_left"),
            padding_right: root.number("padding_x") + root.number("content_inset_right"),
            padding_y: root.number("padding_y"),
            radius: root.radius().unwrap_or(0.0),
            border_width: root.number("border_width"),
            focus: input_metrics(root).focus,
        }
    }
}

pub type TextFieldHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
pub type TextFieldMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type TextFieldMouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static>;
pub type TextFieldMouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;
pub type TextFieldKeyDownHandler = Box<dyn Fn(&gpui::KeyDownEvent, &mut Window, &mut App) + 'static>;
pub type TextFieldClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static>;
pub type TextFieldDragMoveHandler = Box<dyn Fn(&DragMoveEvent<TextFieldDrag>, &mut Window, &mut App) + 'static>;

pub struct TextFieldTemplateHandlers {
    /// Place this in the template's text viewport. Static previews may supply None.
    pub editor: Option<AnyElement>,
    pub hover: TextFieldHoverHandler,
    pub mouse_down: TextFieldMouseDownHandler,
    pub mouse_move: TextFieldMouseMoveHandler,
    pub mouse_up: TextFieldMouseUpHandler,
    pub mouse_up_out: TextFieldMouseUpHandler,
    pub click: TextFieldClickHandler,
    pub key_down: TextFieldKeyDownHandler,
    pub drag_move: TextFieldDragMoveHandler,
}

pub trait TextFieldTemplate: Send + Sync {
    /// The `textfield` binding the field draws from (#433).
    fn style(&self) -> StyleBinding {
        default_textfield_theme().style()
    }

    /// The field's resolved style in `state`, with `overrides` set over it (#433): the field draws from its root.
    fn resolve_style(&self, state: TextFieldState, enabled: bool, overrides: &Overrides) -> Arc<Resolved> {
        resolve_text_field(&self.style().with_overrides(overrides), state, enabled)
    }

    fn render(
        &self,
        model: &TextFieldRenderModel<'_>,
        handlers: TextFieldTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

impl RenderModel for dyn TextFieldTemplate {
    type Model<'a> = TextFieldRenderModel<'a>;
}

pub struct ThemedTextFieldTemplate {
    theme: Arc<dyn TextFieldTheme>,
    modifiers: RootModifiers<dyn TextFieldTemplate>,
}

impl ThemedTextFieldTemplate {
    pub fn new(theme: Arc<dyn TextFieldTheme>) -> Self {
        Self { theme, modifiers: RootModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &TextFieldRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

pub fn default_textfield_template() -> Arc<dyn TextFieldTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn TextFieldTemplate>> = OnceLock::new();

    TEMPLATE.get_or_init(|| Arc::new(ThemedTextFieldTemplate::new(default_textfield_theme()))).clone()
}

pub(super) fn template_with_modifier<F>(template: Arc<dyn TextFieldTemplate>, modifier: F) -> Arc<dyn TextFieldTemplate>
where
    F: Fn(Stateful<Div>, &TextFieldRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl TextFieldTemplate for ModifiedTemplate<dyn TextFieldTemplate> {
    fn style(&self) -> StyleBinding {
        self.base.style()
    }

    fn resolve_style(&self, state: TextFieldState, enabled: bool, overrides: &Overrides) -> Arc<Resolved> {
        self.base.resolve_style(state, enabled, overrides)
    }

    fn render(
        &self,
        model: &TextFieldRenderModel<'_>,
        handlers: TextFieldTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, handlers, window, cx);
        self.apply(root, model)
    }
}

impl TextFieldTemplate for ThemedTextFieldTemplate {
    fn style(&self) -> StyleBinding {
        self.theme.style()
    }

    fn render(
        &self,
        model: &TextFieldRenderModel<'_>,
        handlers: TextFieldTemplateHandlers,
        _window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let mut look = FieldValues::read(&model.style);
        let placeholder_opacity = if !model.value.is_empty() {
            0.
        } else if model.state.focused {
            model.style.root().number("focused_placeholder_opacity").clamp(0., 1.)
        } else {
            1.
        };
        let editor = handlers
            .editor
            .unwrap_or_else(|| div().text_color(look.paint.foreground).child(model.value.clone()).into_any_element());

        let text_viewport = super::super::field::content(
            &model.style,
            model.placeholder,
            placeholder_opacity,
            model.prefix_icon,
            editor,
            cx,
        );

        // Always fill the focus-ring root so a stretched ring cannot leave a content-sized
        // entry box centered inside it (e.g. fixed-width hosts without full_width).
        let focused = model.state.focused && model.state.focus_visible && model.enabled;
        let focus = crate::infra::focus_adorner::FocusAdorner::new(look.focus);
        let focus_extent = focus.extent();

        let mut control = div()
            .id("control")
            .relative()
            .w_full()
            .min_w(px(0.0))
            .h(px(look.min_height))
            .flex()
            .items_center()
            .pl(px(look.padding_left))
            .pr(px(look.padding_right))
            .py(px(look.padding_y))
            .bg(look.background)
            .border(px(look.border_width))
            .border_color(look.border)
            .rounded(px(look.radius))
            .text_size(px(look.typography.size))
            .line_height(px(look.typography.line_height))
            .font_family(look.font_family.clone())
            .font_weight(look.typography.weight)
            .when(model.enabled, |root| root.cursor_text())
            .when(!model.enabled, |root| root.cursor_not_allowed())
            .map(|root| crate::style::fade(root, look.opacity))
            .child(text_viewport);

        if model.enabled
            && let Some(shadows) = look.shadow.take().filter(|shadows| !shadows.is_empty())
        {
            control = control.shadow(shadows);
        }

        let adorned = div().id("adorned").relative().child(control);
        let mut root = div().id(model.id.clone()).relative();
        if focus_extent > 0.0 {
            root = root.p(px(focus_extent)).child(adorned);
        } else {
            root = root.child(adorned);
        }

        if model.full_width {
            root = root.w_full();
        }

        root = root
            .on_hover(handlers.hover)
            .on_mouse_down(gpui::MouseButton::Left, handlers.mouse_down)
            .on_mouse_move(handlers.mouse_move)
            .on_mouse_up(gpui::MouseButton::Left, handlers.mouse_up)
            .on_mouse_up_out(gpui::MouseButton::Left, handlers.mouse_up_out)
            .on_click(handlers.click)
            .on_key_down(handlers.key_down)
            .on_drag(TextFieldDrag::new(model.id.clone()), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
            .on_drag_move(handlers.drag_move);

        root = root.child(focus.overlay(look.focus_border, focused, look.radius, false));

        self.modifiers.apply(root, model)
    }
}
