use crate::controls::text::paragraph_layout::{TextDirection};
use crate::infra::template::RootModifiers;
use crate::infra::template::{ModifiedTemplate, RenderModel};
use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, App, AppContext as _, Div, DragMoveEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Stateful,
    Window, div, px, prelude::*,
};

use super::{TextAreaDrag, TextAreaRenderModel};
use crate::controls::textarea::{TextAreaTheme, default_textarea_theme};
use super::values::AreaValues;

// Preview fixtures have no entity to own input or cache the layout.
fn static_editor(model: &TextAreaRenderModel<'_>, look: &AreaValues) -> AnyElement {
    use crate::controls::text::{
        paragraph::{Geometry, at},
        stacked::StackedLayout,
    };
    let value = model.value.clone();
    let position = |index| at(value.char_indices().nth(index).map_or(value.len(), |(byte, _)| byte));
    let caret = position(model.state.cursor);
    let anchor = model.state.selection_anchor.map_or(caret, position);
    let visible = model.enabled && model.caret_visible;
    let mut scroll = px(model.vertical_scroll);
    let mut font = gpui::font(look.font_family.clone());
    font.weight = look.typography.weight;
    let size = px(look.typography.size);
    let paint = look.paint;
    gpui::canvas(
        move |viewport, window, cx| {
            let font_id = window.text_system().resolve_font(&font);
            let layout = StackedLayout::shape(
                &value,
                font_id,
                size,
                viewport.size.width,
                TextDirection::Auto,
                window,
                cx,
                &mut Default::default(),
            )
            .ok()?;
            Some(Geometry::prepare(layout, viewport, &mut scroll, None, true).0)
        },
        move |_, geometry, window, _| {
            if let Some(geometry) = geometry {
                paint.draw(&geometry, anchor, caret, None, visible, window);
            }
        },
    )
    .size_full()
    .into_any_element()
}

pub type TextAreaHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;
pub type TextAreaMouseDownHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
pub type TextAreaMouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static>;
pub type TextAreaMouseUpHandler = Box<dyn Fn(&MouseUpEvent, &mut Window, &mut App) + 'static>;
pub type TextAreaKeyDownHandler = Box<dyn Fn(&gpui::KeyDownEvent, &mut Window, &mut App) + 'static>;
pub type TextAreaClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static>;
pub type TextAreaDragMoveHandler = Box<dyn Fn(&DragMoveEvent<TextAreaDrag>, &mut Window, &mut App) + 'static>;

/// Live elements for a custom area template. Put the editor inside the clipped text viewport.
pub struct TextAreaContent {
    pub style: Arc<crate::style::lss::Resolved>,
    pub editor: AnyElement,
    pub scrollbar: Option<AnyElement>,
    pub resize_handle: Stateful<Div>,
}

pub struct TextAreaTemplateHandlers {
    /// Static previews have no input or scrolling to host.
    pub content: Option<TextAreaContent>,
    pub hover: TextAreaHoverHandler,
    pub mouse_down: TextAreaMouseDownHandler,
    pub mouse_move: TextAreaMouseMoveHandler,
    pub mouse_up: TextAreaMouseUpHandler,
    pub mouse_up_out: TextAreaMouseUpHandler,
    pub click: TextAreaClickHandler,
    pub key_down: TextAreaKeyDownHandler,
    pub drag_move: TextAreaDragMoveHandler,
}

pub trait TextAreaTemplate: Send + Sync {
    fn theme(&self) -> Option<Arc<dyn TextAreaTheme>> {
        None
    }

    fn render(
        &self,
        model: &TextAreaRenderModel<'_>,
        handlers: TextAreaTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div>;
}

impl RenderModel for dyn TextAreaTemplate {
    type Model<'a> = TextAreaRenderModel<'a>;
}

pub struct ThemedTextAreaTemplate {
    theme: Arc<dyn TextAreaTheme>,
    modifiers: RootModifiers<dyn TextAreaTemplate>,
}

impl ThemedTextAreaTemplate {
    pub fn new(theme: Arc<dyn TextAreaTheme>) -> Self {
        Self { theme, modifiers: RootModifiers::default() }
    }

    pub fn with_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &TextAreaRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }
}

pub fn default_textarea_template() -> Arc<dyn TextAreaTemplate> {
    static TEMPLATE: OnceLock<Arc<dyn TextAreaTemplate>> = OnceLock::new();

    TEMPLATE.get_or_init(|| Arc::new(ThemedTextAreaTemplate::new(default_textarea_theme()))).clone()
}

pub(super) fn template_with_modifier<F>(template: Arc<dyn TextAreaTemplate>, modifier: F) -> Arc<dyn TextAreaTemplate>
where
    F: Fn(Stateful<Div>, &TextAreaRenderModel<'_>) -> Stateful<Div> + Send + Sync + 'static,
{
    Arc::new(ModifiedTemplate::new(template, Box::new(modifier)))
}

impl TextAreaTemplate for ModifiedTemplate<dyn TextAreaTemplate> {
    fn theme(&self) -> Option<Arc<dyn TextAreaTheme>> {
        self.base.theme()
    }

    fn render(
        &self,
        model: &TextAreaRenderModel<'_>,
        handlers: TextAreaTemplateHandlers,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let root = self.base.render(model, handlers, window, cx);
        self.apply(root, model)
    }
}

impl TextAreaTemplate for ThemedTextAreaTemplate {
    fn theme(&self) -> Option<Arc<dyn TextAreaTheme>> {
        Some(Arc::clone(&self.theme))
    }

    fn render(
        &self,
        model: &TextAreaRenderModel<'_>,
        handlers: TextAreaTemplateHandlers,
        _window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let style = handlers
            .content
            .as_ref()
            .map_or_else(|| self.theme.resolve_style(model.state, model.enabled), |content| content.style.clone());
        let mut look = AreaValues::read(&style);
        let (editor, bar, grip) = match handlers.content {
            Some(content) => (content.editor, content.scrollbar, model.enabled.then_some(content.resize_handle)),
            None => (static_editor(model, &look), None, None),
        };
        let viewport_height = look.typography.line_height * model.rows.max(1) as f32;
        let text_viewport = super::super::field::area_viewport(
            px(viewport_height),
            editor,
            model.placeholder,
            model.value.is_empty() && !model.state.focused,
            look.placeholder,
            cx,
        );
        let placement = super::super::field::AreaPlacement::read(&style);

        let mut control = div()
            .id("control")
            .relative()
            .w_full()
            .h(px((look.padding_y + look.border_width) * 2.0 + viewport_height))
            .flex()
            .items_start()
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
        control = placement.decorate(control, look.padding_x, bar, grip);

        if model.enabled
            && let Some(shadows) = look.shadow.take().filter(|shadows| !shadows.is_empty())
        {
            control = control.shadow(shadows);
        }

        let focused = model.state.focused && model.state.focus_visible && model.enabled;
        let focus = crate::infra::focus_adorner::FocusAdorner::new(self.theme.metrics().focus);
        let focus_extent = focus.extent();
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

        root = root.child(focus.overlay(look.focus_border, focused, look.radius, false));

        self.modifiers
            .apply(root, model)
            .on_hover(handlers.hover)
            .on_mouse_down(gpui::MouseButton::Left, handlers.mouse_down)
            .on_mouse_move(handlers.mouse_move)
            .on_mouse_up(gpui::MouseButton::Left, handlers.mouse_up)
            .on_mouse_up_out(gpui::MouseButton::Left, handlers.mouse_up_out)
            .on_click(handlers.click)
            .on_key_down(handlers.key_down)
            .on_drag(TextAreaDrag::new(model.id.clone()), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
            .on_drag_move(handlers.drag_move)
    }
}
