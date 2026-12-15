//! Look-owned builders for the Parley text field (#105), above the look-neutral [`ParleyTextFieldBuilder`].
//!
//! The control, its template and its neutral builder know no look: they draw from an SDK [`TextFieldTheme`]. A look
//! contributes only the theme. Each look-owned builder holds that look's axes (look, variant or style, size), forwards
//! every option to the neutral builder, and resolves a theme from its axes when the control is built, so an ambient
//! look the application installs is honoured. The look crates' own text fields are layered over the SDK's the same
//! way.
//!
//! - [`radix::TextField`]: Radix look, `classic` | `surface` | `soft` variant and Radix size.
//! - [`shadcn::TextField`]: Shadcn look, `outline` | `input` | `primary` | `surface` style and Shadcn size.
use std::sync::Arc;

use gpui::{App, AppContext, Context, Div, Entity, Font, SharedString, Stateful, TextDirection};
use xgpui_luma::{
    controls::{
        button::ControlIcon,
        textfield::{TextFieldTheme, Validator},
    },
    interaction::{PointerFocusPolicy, ScrollBoundaryPolicy, WheelFocusScope, WheelScrollPolicy},
};

use super::{FieldChrome, ParleyTextField, ParleyTextFieldBuilder, ParleyTextFieldEvent};

/// What a look contributes: the SDK theme for its axes, resolved when the control is built.
pub trait LookAxes: 'static {
    fn theme(&self, cx: &App) -> Arc<dyn TextFieldTheme>;
}

/// A look-owned builder: a look's axes over the neutral builder. Every option of the neutral builder is available.
pub struct LookBuilder<A: LookAxes> {
    axes: A,
    inner: ParleyTextFieldBuilder,
}

impl<A: LookAxes> LookBuilder<A> {
    fn over(axes: A, id: impl Into<SharedString>) -> Self {
        Self { axes, inner: ParleyTextFieldBuilder::new(id) }
    }

    /// The neutral builder that draws with the theme this look's axes resolve.
    pub fn into_neutral(self) -> ParleyTextFieldBuilder {
        let axes = self.axes;
        self.inner.theme_from(move |cx| axes.theme(cx))
    }

    pub fn spawn(self, cx: &mut impl AppContext) -> Entity<ParleyTextField> {
        self.into_neutral().spawn(cx)
    }

    /// Adjust the neutral builder, for an option not forwarded here.
    pub fn configure(mut self, configure: impl FnOnce(ParleyTextFieldBuilder) -> ParleyTextFieldBuilder) -> Self {
        self.inner = configure(self.inner);
        self
    }

    pub fn overrides(self, overrides: xgpui_luma::style::lss::Overrides) -> Self {
        self.configure(|inner| inner.overrides(overrides))
    }

    pub fn with_template_modifier<F>(self, modifier: F) -> Self
    where
        F: Fn(Stateful<Div>, &FieldChrome<'_>) -> Stateful<Div> + Send + Sync + 'static,
    {
        self.configure(|inner| inner.with_template_modifier(modifier))
    }

    pub fn value(self, value: impl Into<String>) -> Self {
        self.configure(|inner| inner.value(value))
    }

    pub fn placeholder(self, placeholder: impl Into<SharedString>) -> Self {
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

    pub fn aria_label(self, label: impl Into<SharedString>) -> Self {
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
        callback: impl Fn(&mut M, &ParleyTextFieldEvent, &mut Context<M>) + 'static,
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

/// Radix: the look, a variant and a size. The look resolves as Radix's own text field does: an explicit
/// [`look`](radix::TextField::look), else the application's ambient `Look`, else `Look::built_in()`.
pub mod radix {
    use super::*;
    use xgpui_luma_look_radix::{Look, TextFieldSize, TextFieldVariant, textfield_theme_with};

    #[derive(Clone, Default)]
    pub struct Axes {
        look: Option<Look>,
        variant: TextFieldVariant,
        size: TextFieldSize,
    }

    impl LookAxes for Axes {
        fn theme(&self, cx: &App) -> Arc<dyn TextFieldTheme> {
            let look = self
                .look
                .clone()
                .or_else(|| cx.try_global::<Look>().cloned())
                .unwrap_or_else(Look::built_in)
                .with_size(self.size.control_size());
            textfield_theme_with(&look, self.variant)
        }
    }

    /// The Radix-owned Parley text field builder.
    pub type TextField = LookBuilder<Axes>;

    impl LookBuilder<Axes> {
        #[allow(clippy::new_ret_no_self)]
        pub fn new(id: impl Into<SharedString>) -> Self {
            Self::over(Axes::default(), id)
        }

        /// The Radix look to draw with, instead of the ambient or built-in one.
        pub fn look(mut self, look: &Look) -> Self {
            self.axes.look = Some(look.clone());
            self
        }

        pub fn variant(mut self, variant: TextFieldVariant) -> Self {
            self.axes.variant = variant;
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

        pub fn size(mut self, size: TextFieldSize) -> Self {
            self.axes.size = size;
            self
        }
    }
}

/// Shadcn: the look, a style and a size. The look resolves as Shadcn's own text field does: an explicit
/// [`look`](shadcn::TextField::look), else the application's ambient `ShadcnLook`, else `ShadcnLook::built_in()`.
pub mod shadcn {
    use super::*;
    use xgpui_luma_look_shadcn::{ShadcnLook, ShadcnSize, ShadcnTextFieldStyle};

    #[derive(Clone, Default)]
    pub struct Axes {
        look: Option<ShadcnLook>,
        style: ShadcnTextFieldStyle,
        size: ShadcnSize,
    }

    impl LookAxes for Axes {
        fn theme(&self, cx: &App) -> Arc<dyn TextFieldTheme> {
            let look = self
                .look
                .clone()
                .or_else(|| cx.try_global::<ShadcnLook>().cloned())
                .unwrap_or_else(ShadcnLook::built_in)
                .with_size(self.size);
            match self.style {
                ShadcnTextFieldStyle::Outline => look.textfield_theme(),
                ShadcnTextFieldStyle::Input => look.input_textfield_theme(),
                ShadcnTextFieldStyle::Primary => look.primary_textfield_theme(),
                ShadcnTextFieldStyle::Surface => look.surface_textfield_theme(),
            }
        }
    }

    /// The Shadcn-owned Parley text field builder.
    pub type TextField = LookBuilder<Axes>;

    impl LookBuilder<Axes> {
        #[allow(clippy::new_ret_no_self)]
        pub fn new(id: impl Into<SharedString>) -> Self {
            Self::over(Axes::default(), id)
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
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, Entity, Hsla, Render, TestAppContext, TestDispatcher, VisualTestContext, Window, div, point,
        prelude::*, px, size,
    };
    use xgpui_luma::controls::textfield::TextFieldState;
    use xgpui_luma::style::PartRead;

    use super::*;

    /// Background a look builder's theme gives a resting, enabled field.
    fn resolved_background(axes: &impl LookAxes, cx: &App) -> Hsla {
        axes.theme(cx).resolve_style(TextFieldState::default(), true).root().color("background")
    }

    #[test]
    fn radix_look_resolves_explicit_then_ambient_then_built_in() {
        use radix::TextField;
        use xgpui_luma_look_radix::Look;
        let cx = TestAppContext::single();
        cx.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            let lab = crate::theme::default_look().as_ref().clone();
            let built_in = Look::built_in();
            let background = |field: TextField, cx: &App| resolved_background(&field.axes, cx);
            let built_in_background = background(TextField::new("look"), cx);
            let lab_background = background(TextField::new("look").look(&lab), cx);
            assert_ne!(built_in_background, lab_background, "the two looks must differ for this test");
            assert_eq!(built_in_background, background(TextField::new("look").look(&built_in), cx));
            // A shell installs its look as the ambient one.
            cx.set_global(lab.clone());
            assert_eq!(background(TextField::new("look"), cx), lab_background, "ambient look");
            assert_eq!(background(TextField::new("look").look(&built_in), cx), built_in_background, "explicit wins");
        });
    }

    #[test]
    fn radix_size_scales_typography_and_height() {
        use radix::TextField;
        use xgpui_luma_look_radix::TextFieldSize;
        let cx = TestAppContext::single();
        cx.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            let measure = |size: TextFieldSize| {
                let theme = TextField::new("size").size(size).axes.theme(cx);
                let root = theme.resolve_style(TextFieldState::default(), true);
                (root.root().number("font_size"), root.root().height().unwrap_or(0.0))
            };
            let (one, two, three) =
                (measure(TextFieldSize::One), measure(TextFieldSize::Two), measure(TextFieldSize::Three));
            assert!(one.1 < two.1 && two.1 < three.1, "{one:?} {two:?} {three:?}");
        });
    }

    #[test]
    fn shadcn_look_resolves_explicit_then_ambient_then_built_in() {
        use shadcn::TextField;
        use xgpui_luma::theme::ThemeMode;
        use xgpui_luma_look_shadcn::{ShadcnLook, ShadcnTextFieldStyle};
        let cx = TestAppContext::single();
        cx.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            let background = |field: TextField, cx: &App| resolved_background(&field.axes, cx);
            // The built-in look is shared, so each look here is its own copy of the bundled CSS.
            let light = ShadcnLook::from_css_str(xgpui_luma_look_shadcn::FALLBACK_CSS).unwrap();
            light.set_mode(ThemeMode::Light);
            let dark = ShadcnLook::from_css_str(xgpui_luma_look_shadcn::FALLBACK_CSS).unwrap();
            dark.set_mode(ThemeMode::Dark);
            let style = |style| TextField::new("look").style(style);
            let primary_light = background(style(ShadcnTextFieldStyle::Primary).look(&light), cx);
            let primary_dark = background(style(ShadcnTextFieldStyle::Primary).look(&dark), cx);
            assert_ne!(primary_light, primary_dark, "the two looks must differ for this test");
            // The style axis picks a different theme within one look.
            let surface_light = background(style(ShadcnTextFieldStyle::Surface).look(&light), cx);
            assert_ne!(primary_light, surface_light, "style axis");
            // A shell installs its look as the ambient one; an explicit look wins.
            cx.set_global(dark.clone());
            assert_eq!(background(style(ShadcnTextFieldStyle::Primary), cx), primary_dark, "ambient look");
            assert_eq!(
                background(style(ShadcnTextFieldStyle::Primary).look(&light), cx),
                primary_light,
                "explicit wins"
            );
        });
    }

    /// Each look-owned builder spawns a control that lays out and paints, as a one-line field and as an area.
    #[test]
    fn both_look_builders_spawn_fields_and_areas_that_paint() {
        struct Host(Vec<Entity<ParleyTextField>>);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().w(px(400.0)).children(self.0.clone())
            }
        }
        let backend = crate::parley_lab::Engine::new().unwrap().backend.clone();
        let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
        cx.update(|cx| xgpui_luma::init(cx).unwrap());
        let shadcn_look =
            xgpui_luma_look_shadcn::ShadcnLook::from_css_str(xgpui_luma_look_shadcn::FALLBACK_CSS).unwrap();
        let window = cx.open_window(size(px(400.0), px(600.0)), move |_, cx| {
            let fields = vec![
                radix::TextField::new("radix-line").value("hello").spawn(cx),
                radix::TextField::new("radix-area").value("hello").rows(3).spawn(cx),
                shadcn::TextField::new("shadcn-line").look(&shadcn_look).value("hello").spawn(cx),
                shadcn::TextField::new("shadcn-area").look(&shadcn_look).value("hello").rows(3).spawn(cx),
            ];
            Host(fields)
        });
        let host = window.root(&mut cx).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        let drawn = host.clone();
        visual.draw(point(px(0.0), px(0.0)), size(px(400.0), px(600.0)), move |_, _| div().child(drawn));
        let painted: Vec<bool> =
            visual.update(|_, cx| host.read(cx).0.iter().map(|f| f.read(cx).is_laid_out()).collect());
        assert_eq!(painted, [true; 4]);
    }
}
