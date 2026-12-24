//! Shadcn Parley text fields: the SDK's Parley text field (`xgpui_luma::controls::parley_text`) drawn with this
//! look's text field theme.
//!
//! Styles match [`ShadcnTextFieldStyle`]: `outline` | `input` | `primary` | `surface`, at a Shadcn size. The look
//! resolves as Shadcn's own builders do: an explicit [`look`](ParleyTextField::look), else the ambient
//! [`ShadcnLook`] global, else `ShadcnLook::built_in()`.
use std::sync::Arc;

use gpui::{App, Context, Div, Entity, Font, SharedString, Stateful, TextDirection};
use xgpui_luma::{
    controls::{
        button::ControlIcon,
        parley_text as sdk,
        textfield::{TextFieldTheme, Validator},
    },
    infra::attachments::TooltipEntityExt as _,
    interaction::{PointerFocusPolicy, ScrollBoundaryPolicy, WheelFocusScope, WheelScrollPolicy},
};

use super::textfield::ShadcnTextFieldStyle;
use crate::{look::ShadcnLook, size::ShadcnSize};

#[derive(Clone, Default)]
struct Axes {
    look: Option<ShadcnLook>,
    style: ShadcnTextFieldStyle,
    size: ShadcnSize,
}

impl Axes {
    /// The explicit, ambient or built-in look, at these axes' size.
    fn resolve_look(&self, cx: &App) -> ShadcnLook {
        self.look
            .clone()
            .or_else(|| cx.try_global::<ShadcnLook>().cloned())
            .unwrap_or_else(ShadcnLook::built_in)
            .with_size(self.size)
    }

    /// The theme for these axes, resolved when the control is built.
    fn theme(&self, cx: &App) -> Arc<dyn TextFieldTheme> {
        let look = self.resolve_look(cx);
        match self.style {
            ShadcnTextFieldStyle::Outline => look.textfield_theme(),
            ShadcnTextFieldStyle::Input => look.input_textfield_theme(),
            ShadcnTextFieldStyle::Primary => look.primary_textfield_theme(),
            ShadcnTextFieldStyle::Surface => look.surface_textfield_theme(),
        }
    }
}

/// Builder in the guise of the Shadcn Parley text field: Shadcn axes plus every option of the SDK builder, until
/// `.spawn(cx)`. Set `.rows(n)` for a text area.
pub struct ParleyTextField {
    axes: Axes,
    inner: sdk::ParleyTextFieldBuilder,
}

impl ParleyTextField {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { axes: Axes::default(), inner: sdk::ParleyTextFieldBuilder::new(id) }
    }

    /// The Shadcn look to draw with, instead of the ambient or built-in one.
    pub fn look(mut self, look: &ShadcnLook) -> Self {
        self.axes.look = Some(look.clone());
        self
    }

    pub fn style(mut self, style: ShadcnTextFieldStyle) -> Self {
        self.axes.style = style;
        self
    }

    pub fn size(mut self, size: ShadcnSize) -> Self {
        self.axes.size = size;
        self
    }

    /// The SDK builder that draws with the theme this look's axes resolve when the control is built.
    pub fn into_sdk_builder(self) -> sdk::ParleyTextFieldBuilder {
        let axes = self.axes;
        self.inner.theme_from(move |cx| axes.theme(cx))
    }

    /// Spawn the control, with this look's tooltip theme bound for help attached to it.
    pub fn spawn(self, cx: &mut App) -> Entity<sdk::ParleyTextField> {
        let tooltip = crate::tooltip_theme(&self.axes.resolve_look(cx));
        self.into_sdk_builder().spawn(cx).with_tooltip_theme(tooltip, cx)
    }

    /// Adjust the SDK builder, for an option not forwarded here.
    pub fn configure(
        mut self,
        configure: impl FnOnce(sdk::ParleyTextFieldBuilder) -> sdk::ParleyTextFieldBuilder,
    ) -> Self {
        self.inner = configure(self.inner);
        self
    }

    pub fn overrides(self, overrides: xgpui_luma::style::lss::Overrides) -> Self {
        self.configure(|inner| inner.overrides(overrides))
    }

    pub fn with_template_modifier<F>(self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &sdk::FieldChrome<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.configure(|inner| inner.with_template_modifier(modifier))
    }

    pub fn value(self, value: impl Into<String>) -> Self {
        self.configure(|inner| inner.value(value))
    }

    pub fn placeholder(self, placeholder: impl Into<xgpui_luma::prelude::UiText>) -> Self {
        self.configure(|inner| inner.placeholder(placeholder))
    }

    pub fn enabled(self, enabled: bool) -> Self {
        self.configure(|inner| inner.enabled(enabled))
    }

    pub fn prefix_icon(self, icon: impl Into<ControlIcon>) -> Self {
        self.configure(|inner| inner.prefix_icon(icon))
    }

    pub fn tab_stop(self, tab_stop: bool) -> Self {
        self.configure(|inner| inner.tab_stop(tab_stop))
    }

    pub fn invert_colors(self, invert: bool) -> Self {
        self.configure(|inner| inner.invert_colors(invert))
    }

    pub fn compact(self) -> Self {
        self.configure(|inner| inner.compact())
    }

    pub fn full_width(self, full_width: bool) -> Self {
        self.configure(|inner| inner.full_width(full_width))
    }

    pub fn clean_on_escape(self, clean: bool) -> Self {
        self.configure(|inner| inner.clean_on_escape(clean))
    }

    pub fn select_all_on_tab_focus(self, select_all: bool) -> Self {
        self.configure(|inner| inner.select_all_on_tab_focus(select_all))
    }

    pub fn propagate_home_end_to_parent(self, propagate: bool) -> Self {
        self.configure(|inner| inner.propagate_home_end_to_parent(propagate))
    }

    pub fn max_clipboard_paste_bytes(self, max_bytes: Option<usize>) -> Self {
        self.configure(|inner| inner.max_clipboard_paste_bytes(max_bytes))
    }

    pub fn allow_tab_character(self, allow: bool) -> Self {
        self.configure(|inner| inner.allow_tab_character(allow))
    }

    pub fn aria_label(self, label: impl Into<xgpui_luma::prelude::UiText>) -> Self {
        self.configure(|inner| inner.aria_label(label))
    }

    pub fn validator(self, validator: Validator) -> Self {
        self.configure(|inner| inner.validator(validator))
    }

    pub fn rows(self, rows: usize) -> Self {
        self.configure(|inner| inner.rows(rows))
    }

    pub fn direction(self, direction: TextDirection) -> Self {
        self.configure(|inner| inner.direction(direction))
    }

    pub fn font(self, font: Font) -> Self {
        self.configure(|inner| inner.font(font))
    }

    pub fn pointer_focus_policy(self, policy: PointerFocusPolicy) -> Self {
        self.configure(|inner| inner.pointer_focus_policy(policy))
    }

    pub fn wheel_scroll_policy(self, policy: WheelScrollPolicy) -> Self {
        self.configure(|inner| inner.wheel_scroll_policy(policy))
    }

    pub fn scroll_boundary_policy(self, policy: ScrollBoundaryPolicy) -> Self {
        self.configure(|inner| inner.scroll_boundary_policy(policy))
    }

    pub fn wheel_focus_scope(self, policy: WheelFocusScope) -> Self {
        self.configure(|inner| inner.wheel_focus_scope(policy))
    }

    pub fn on_event<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &sdk::ParleyTextFieldEvent, &mut Context<M>) + 'static,
    ) -> Self {
        self.configure(|inner| inner.on_event(cx, callback))
    }

    pub fn on_value_changed<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.configure(|inner| inner.on_value_changed(cx, callback))
    }

    pub fn on_submit<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.configure(|inner| inner.on_submit(cx, callback))
    }

    pub fn on_commit<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.configure(|inner| inner.on_commit(cx, callback))
    }

    pub fn on_hover_changed<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, bool, &mut Context<M>) + 'static,
    ) -> Self {
        self.configure(|inner| inner.on_hover_changed(cx, callback))
    }

    pub fn on_focus_changed<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, bool, &mut Context<M>) + 'static,
    ) -> Self {
        self.configure(|inner| inner.on_focus_changed(cx, callback))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Hsla, TestAppContext};
    use xgpui_luma::{controls::textfield::TextFieldState, style::PartRead, theme::ThemeMode};

    use super::*;

    fn background(field: &ParleyTextField, cx: &App) -> Hsla {
        field.axes.theme(cx).resolve_style(TextFieldState::default(), true).root().color("background")
    }

    /// The built-in look is shared, so each look here is its own copy of the bundled CSS.
    fn look(mode: ThemeMode) -> ShadcnLook {
        let look = ShadcnLook::from_css_str(crate::FALLBACK_CSS).unwrap();
        look.set_mode(mode);
        look
    }

    #[test]
    fn the_look_resolves_explicit_then_ambient_then_built_in() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            let (light, dark) = (look(ThemeMode::Light), look(ThemeMode::Dark));
            let field = |id| ParleyTextField::new(id).style(ShadcnTextFieldStyle::Primary);
            let light_background = background(&field("look").look(&light), cx);
            let dark_background = background(&field("look").look(&dark), cx);
            assert_ne!(light_background, dark_background, "the two looks must differ for this test");
            // A shell installs its look as the ambient one; an explicit look wins.
            cx.set_global(dark.clone());
            assert_eq!(background(&field("look"), cx), dark_background, "ambient look");
            assert_eq!(background(&field("look").look(&light), cx), light_background, "explicit wins");
        });
    }

    #[test]
    fn the_style_axis_changes_the_theme() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            let light = look(ThemeMode::Light);
            let style = |style| background(&ParleyTextField::new("style").look(&light).style(style), cx);
            assert_ne!(style(ShadcnTextFieldStyle::Primary), style(ShadcnTextFieldStyle::Surface));
        });
    }

    /// The options forward to the SDK builder: an option set here is the one the control starts with.
    #[test]
    fn options_forward_to_the_sdk_builder() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            let field = ParleyTextField::new("forward").value("hello").placeholder("Name").rows(3).spawn(cx);
            assert_eq!(field.read(cx).value(), "hello");
            assert!(field.read(cx).is_multiline());
        });
    }
}
