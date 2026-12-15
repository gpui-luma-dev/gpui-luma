//! Look-owned builder in the shape of `xgpui_luma_look_radix::TextField`: Radix
//! look, variant and size axes plus the SDK `TextFieldBuilder`'s options and
//! callbacks, so the control can later replace the SDK text field and text area
//! without changing call sites.
//!
//! The look resolves as Radix's does: an explicit [`look`](ParleyTextFieldBuilder::look),
//! else the application's ambient `Look` global (as a shell installs it), else
//! `Look::built_in()`.
use std::sync::Arc;

use gpui::{App, AppContext, Context, Div, Entity, Font, SharedString, Stateful, TextDirection};
use xgpui_luma::{
    controls::textfield::{TextFieldTheme, Validator},
    interaction::{PointerFocusPolicy, ScrollBoundaryPolicy, ScrollInteraction, WheelFocusScope, WheelScrollPolicy},
    controls::button::ControlIcon,
    infra::callbacks::EventCallbacks,
};
use xgpui_luma_look_radix::{Look, TextFieldSize, TextFieldVariant, textfield_theme_with};

use super::{FieldChrome, Options, ParleyFieldTemplate, ParleyTextField, ParleyTextFieldEvent, ThemedParleyFieldTemplate};
pub use super::template::TemplateModifier;

pub struct ParleyTextFieldBuilder {
    callbacks: EventCallbacks<ParleyTextFieldEvent>,
    pub(super) id: SharedString,
    look: Option<Look>,
    variant: TextFieldVariant,
    /// SDK-level theme that bypasses look resolution.
    theme: Option<Arc<dyn TextFieldTheme>>,
    pub(super) font: Font,
    pub(super) rows: Option<usize>,
    pub(super) direction: TextDirection,
    pub(super) value: String,
    pub(super) placeholder: SharedString,
    pub(super) size: TextFieldSize,
    pub(super) enabled: bool,
    pub(super) overrides: xgpui_luma::style::lss::Overrides,
    pub(super) options: Options,
    pub(super) scroll_interaction: ScrollInteraction,
    pub(super) pointer_focus: PointerFocusPolicy,
    pub(super) validator: Option<Validator>,
    pub(super) aria_label: Option<SharedString>,
    modifiers: Vec<TemplateModifier>,
}

// Mirrors the SDK `TextFieldBuilder`; the lab page uses only part of it.
#[allow(dead_code)]
impl ParleyTextFieldBuilder {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            callbacks: EventCallbacks::default(),
            id: id.into(),
            look: None,
            variant: TextFieldVariant::default(),
            theme: None,
            font: gpui::font(".SystemUIFont"),
            rows: None,
            direction: TextDirection::Auto,
            value: String::new(),
            placeholder: SharedString::default(),
            size: TextFieldSize::default(),
            enabled: true,
            overrides: xgpui_luma::style::lss::Overrides::new(),
            options: Options::default(),
            scroll_interaction: ScrollInteraction::DOCUMENT,
            pointer_focus: PointerFocusPolicy::default(),
            validator: None,
            aria_label: None,
            modifiers: Vec::new(),
        }
    }

    /// The Radix look to draw with, instead of the ambient or built-in one.
    pub fn look(mut self, look: &Look) -> Self {
        self.look = Some(look.clone());
        self
    }

    pub fn variant(mut self, variant: TextFieldVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn classic(self) -> Self {
        self.variant(TextFieldVariant::Classic)
    }

    pub fn surface(self) -> Self {
        self.variant(TextFieldVariant::Surface)
    }

    pub fn soft(self) -> Self {
        self.variant(TextFieldVariant::Soft)
    }

    /// Style overrides for this field, as `TextFieldBuilder::overrides`.
    pub fn overrides(mut self, overrides: xgpui_luma::style::lss::Overrides) -> Self {
        self.overrides = overrides;
        self
    }

    /// Adjust the template's root element on every frame, in registration order.
    pub fn with_template_modifier<F>(mut self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &FieldChrome<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.modifiers.push(Box::new(modifier));
        self
    }

    /// The explicit, ambient or built-in look, sized to this builder's Radix size.
    fn resolve_look(&self, cx: &App) -> Look {
        self.look
            .clone()
            .or_else(|| cx.try_global::<Look>().cloned())
            .unwrap_or_else(Look::built_in)
            .with_size(self.size.control_size())
    }

    /// The SDK theme this builder draws with: an explicit theme, else the
    /// variant of the explicit, ambient or built-in look.
    pub(super) fn resolve_theme(&self, cx: &App) -> Arc<dyn TextFieldTheme> {
        match &self.theme {
            Some(theme) => theme.clone(),
            None => textfield_theme_with(&self.resolve_look(cx), self.variant),
        }
    }

    /// The lab template that draws the field's chrome around its text, from this builder's theme, with its modifiers
    /// applied.
    pub(super) fn take_template(&mut self, cx: &App) -> Arc<dyn ParleyFieldTemplate> {
        Arc::new(
            ThemedParleyFieldTemplate::new(self.resolve_theme(cx)).with_modifiers(std::mem::take(&mut self.modifiers)),
        )
    }

    /// Whether a pointer press in a text area takes keyboard focus (`Focus`, the default) or leaves it where it is
    /// (`Preserve`), as the SDK text area's. A one-line field always takes focus on a press, as the SDK field does.
    pub fn pointer_focus_policy(mut self, policy: PointerFocusPolicy) -> Self {
        self.pointer_focus = policy;
        self
    }

    /// Wheel eligibility of a text area, independent of the other wheel settings, as the SDK text area's.
    pub fn wheel_scroll_policy(mut self, policy: WheelScrollPolicy) -> Self {
        self.scroll_interaction.wheel = policy;
        self
    }

    /// Whether the wheel chains to an ancestor at the text's ends (`Chain`, the default) or is always consumed
    /// (`Contain`), as the SDK text area's.
    pub fn scroll_boundary_policy(mut self, policy: ScrollBoundaryPolicy) -> Self {
        self.scroll_interaction.boundary = policy;
        self
    }

    /// Which focus qualifies for focus-required wheel input, as the SDK text area's.
    pub fn wheel_focus_scope(mut self, policy: WheelFocusScope) -> Self {
        self.scroll_interaction.focus_scope = policy;
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn size(mut self, size: TextFieldSize) -> Self {
        self.size = size;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// An icon before the text, drawn by the template.
    pub fn prefix_icon(mut self, icon: impl Into<ControlIcon>) -> Self {
        self.options.prefix_icon = Some(icon.into());
        self
    }

    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.options.tab_stop = tab_stop;
        self
    }

    /// Testing aid: swap the text and background colors, for contrast.
    pub fn invert_colors(mut self, invert: bool) -> Self {
        self.options.invert_colors = invert;
        self
    }

    /// The stylesheet's shorter text field height and padding.
    pub fn compact(mut self) -> Self {
        self.options.compact = true;
        self
    }

    /// Fill the width available (the default here; the SDK's default is `false`).
    pub fn full_width(mut self, full_width: bool) -> Self {
        self.options.full_width = full_width;
        self
    }

    /// Escape clears the text.
    pub fn clean_on_escape(mut self, clean: bool) -> Self {
        self.options.clean_on_escape = clean;
        self
    }

    /// Focusing the field with the keyboard selects all of it.
    pub fn select_all_on_tab_focus(mut self, select_all: bool) -> Self {
        self.options.select_all_on_tab_focus = select_all;
        self
    }

    /// Let Home and End also reach the parent, for example a list that scrolls.
    pub fn propagate_home_end_to_parent(mut self, propagate: bool) -> Self {
        self.options.propagate_home_end_to_parent = propagate;
        self
    }

    /// Cap pasted text at this many UTF-8 bytes; `None` pastes everything.
    pub fn max_clipboard_paste_bytes(mut self, max_bytes: Option<usize>) -> Self {
        self.options.max_clipboard_paste_bytes = max_bytes;
        self
    }

    /// Tab types a tab character instead of moving focus (Shift-Tab still moves
    /// focus back). Off by default, as the SDK's text field and text area.
    pub fn allow_tab_character(mut self, allow: bool) -> Self {
        self.options.allow_tab_character = allow;
        self
    }

    /// The name assistive technology announces for the control (its label).
    /// Not in the SDK text field yet, which exposes only its role.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// The field is invalid while this returns `false` for its text.
    pub fn validator(mut self, validator: Validator) -> Self {
        self.validator = Some(validator);
        self
    }

    /// Make this a text area showing `rows` lines, as `TextAreaBuilder::rows`.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = Some(rows.max(1));
        self
    }

    /// Base direction of every line, as `dir` on an HTML input. `Auto` (the
    /// default) takes each line's first strong character, so an empty or
    /// digits-only right-to-left field needs `RightToLeft` to start at the
    /// right. Parley also reorders mixed text by it; the native fallback uses it
    /// for each line's start edge. Not in the SDK text field.
    pub fn direction(mut self, direction: TextDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Escape hatch: draw with an SDK text field theme directly, skipping the look.
    pub fn theme(mut self, theme: Arc<dyn TextFieldTheme>) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Font and fallbacks; size and weight come from the theme's typography.
    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    /// Append an owner-bound handler for every semantic event.
    pub fn on_event<M: 'static>(
        mut self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &ParleyTextFieldEvent, &mut Context<M>) + 'static,
    ) -> Self {
        self.callbacks = self.callbacks.on_event(cx, callback);
        self
    }

    pub fn on_value_changed<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::ValueChanged { value } = event {
                callback(owner, value, cx);
            }
        })
    }

    pub fn on_submit<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::Submit { value } = event {
                callback(owner, value, cx);
            }
        })
    }

    pub fn on_focus_changed<M: 'static>(
        self,
        cx: &Context<M>,
        callback: impl Fn(&mut M, bool, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::FocusChanged { focused } = event {
                callback(owner, *focused, cx);
            }
        })
    }

    pub fn spawn(mut self, cx: &mut impl AppContext) -> Entity<ParleyTextField> {
        let callbacks = std::mem::take(&mut self.callbacks);
        let control = cx.new(|cx| ParleyTextField::from_builder(self, cx));
        callbacks.bind(&control, cx);
        control
    }
}
