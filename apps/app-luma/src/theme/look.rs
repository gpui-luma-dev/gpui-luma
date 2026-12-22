//! The app's theme handle, built on the SDK's default tokens and stylesheet (no look crate).
//!
//! The SDK has no scale vocabulary, so `gray` / `accent` steps are mixed from the SDK palette here.

use std::sync::{Arc, RwLock};

use super::custom::{Colors, Customization};
use super::profile::{Profile, Scale};
use gpui::Hsla;
use xgpui_luma::style::lss::{Color, FunctionSig, Theme, TokenCx, TokenSource, Value};
use xgpui_luma::theme::{MetricTokens, MotionDefaults, ThemeMode, ThemeTokens};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ScaleFamily {
    Gray,
    Color,
}

/// A resolved scale step.
#[derive(Clone, Copy)]
pub(crate) struct Step(Hsla);
impl Step {
    pub(crate) fn hsla(self) -> Hsla {
        self.0
    }
}

/// Corner radii in pixels, from the SDK control radius.
#[derive(Clone, Copy)]
pub(crate) struct Radii {
    pub small: f32,
    pub medium: f32,
    pub large: f32,
    pub xl: f32,
}

/// What the user changed about the theme.
#[derive(Clone, Default)]
struct Custom {
    colors: [Customization; 2],
    font: Option<String>,
    /// Bumped on every change, so cached stylesheets are rebuilt.
    version: u64,
}

/// The shared, mode-switchable theme handle. Clones share the mode.
#[derive(Clone)]
pub(crate) struct Look {
    mode: Arc<RwLock<ThemeMode>>,
    profile: Profile,
    /// The user's text-and-layout size, shared by every clone like the mode.
    scale: Arc<RwLock<Scale>>,
    /// The colors chosen for light and dark, and the font; shared by every clone.
    custom: Arc<RwLock<Custom>>,
    /// The bound stylesheet per mode, profile, scale and customization, built on first use.
    themes: Arc<RwLock<std::collections::HashMap<(usize, u64), Theme>>>,
    light: Arc<ThemeTokens>,
    dark: Arc<ThemeTokens>,
}

fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    gpui::Rgba { r: lerp(a.r, b.r), g: lerp(a.g, b.g), b: lerp(a.b, b.b), a: lerp(a.a, b.a) }.into()
}

/// How far each of the twelve steps sits from the background toward the foreground / accent.
const GRAY_T: [f32; 12] = [0.0, 0.03, 0.07, 0.11, 0.15, 0.2, 0.28, 0.4, 0.55, 0.62, 0.72, 0.92];
const ACCENT_T: [f32; 12] = [0.02, 0.05, 0.1, 0.16, 0.24, 0.34, 0.5, 0.7, 1.0, 0.92, 0.78, 0.55];

impl Look {
    pub(crate) fn sdk_default() -> Self {
        Self {
            mode: Arc::new(RwLock::new(ThemeMode::Light)),
            profile: Profile::Shell,
            scale: Arc::new(RwLock::new(Scale::default())),
            custom: Arc::new(RwLock::new(Custom::default())),
            themes: Arc::new(RwLock::new(std::collections::HashMap::new())),
            light: Arc::new(ThemeTokens::light()),
            dark: Arc::new(ThemeTokens::dark()),
        }
    }

    pub(crate) fn mode(&self) -> ThemeMode {
        *self.mode.read().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_mode(&self, mode: ThemeMode) {
        *self.mode.write().unwrap_or_else(|e| e.into_inner()) = mode;
    }

    pub(crate) fn tokens(&self) -> &ThemeTokens {
        match self.mode() {
            ThemeMode::Light => &self.light,
            ThemeMode::Dark => &self.dark,
        }
    }

    /// The colors in use for `mode`: the SDK's own or the ones derived from the user's choices.
    pub(crate) fn colors_for(&self, mode: ThemeMode) -> Colors {
        let (tokens, index) = match mode {
            ThemeMode::Light => (&self.light, 0),
            ThemeMode::Dark => (&self.dark, 1),
        };
        Colors::of(tokens, self.custom.read().unwrap_or_else(|e| e.into_inner()).colors[index])
    }

    /// The colors in use for the current mode.
    pub(crate) fn colors(&self) -> Colors {
        self.colors_for(self.mode())
    }

    /// What the user chose for the current mode.
    pub(crate) fn customization(&self) -> Customization {
        self.custom.read().unwrap_or_else(|e| e.into_inner()).colors[usize::from(self.mode() == ThemeMode::Dark)]
    }

    /// Change the colors chosen for the current mode. The caller refreshes the app.
    pub(crate) fn customize(&self, change: impl FnOnce(&mut Customization)) {
        let mut custom = self.custom.write().unwrap_or_else(|e| e.into_inner());
        change(&mut custom.colors[usize::from(self.mode() == ThemeMode::Dark)]);
        custom.version += 1;
        self.themes.write().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Drop every customization: colors in both modes and the font.
    pub(crate) fn reset_customization(&self) {
        let mut custom = self.custom.write().unwrap_or_else(|e| e.into_inner());
        let version = custom.version + 1;
        *custom = Custom { version, ..Custom::default() };
        self.themes.write().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// The user's font family for interface text, if they chose one.
    pub(crate) fn font(&self) -> Option<String> {
        self.custom.read().unwrap_or_else(|e| e.into_inner()).font.clone()
    }

    pub(crate) fn set_font(&self, family: Option<String>) {
        let mut custom = self.custom.write().unwrap_or_else(|e| e.into_inner());
        custom.font = family;
        custom.version += 1;
        self.themes.write().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// This look in another density profile. The mode stays shared with the original.
    pub(crate) fn with_profile(&self, profile: Profile) -> Self {
        Self { profile, ..self.clone() }
    }

    /// The workspace profile: small text, condensed controls and spacing.
    pub(crate) fn studio(&self) -> Self {
        self.with_profile(Profile::Studio)
    }

    /// The app-level profile: title bar, rail, navigation and page headers.
    pub(crate) fn shell(&self) -> Self {
        self.with_profile(Profile::Shell)
    }

    /// A literal layout length (padding or gap) scaled for this profile: the Studio condenses it,
    /// the Shell tightens it a little. Rounded to half a pixel.
    pub(crate) fn space(&self, value: f32) -> f32 {
        self.profile.space(value, self.ui_scale())
    }

    /// The text-and-layout size, shared with every clone of this look.
    pub(crate) fn ui_scale(&self) -> Scale {
        *self.scale.read().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_ui_scale(&self, scale: Scale) {
        *self.scale.write().unwrap_or_else(|e| e.into_inner()) = scale;
    }

    pub(crate) fn profile(&self) -> Profile {
        self.profile
    }

    pub(crate) fn metrics(&self) -> MetricTokens {
        self.profile.metrics(self.tokens().metrics, self.ui_scale())
    }

    pub(crate) fn typography(&self) -> xgpui_luma::theme::LumaTypography {
        self.profile.typography(&self.tokens().typography, self.ui_scale())
    }

    pub(crate) fn motion_defaults(&self) -> MotionDefaults {
        MotionDefaults::vanilla().clone()
    }

    pub(crate) fn radii(&self) -> Radii {
        let r = self.metrics().radius();
        Radii { small: r * 0.5, medium: r, large: r * 1.5, xl: r * 2.0 }
    }

    fn scale(colors: &Colors, family: ScaleFamily, step: u8) -> Hsla {
        let i = usize::from(step.clamp(1, 12)) - 1;
        match family {
            ScaleFamily::Gray => mix(colors.background, colors.foreground, GRAY_T[i]),
            ScaleFamily::Color => mix(colors.background, colors.accent, ACCENT_T[i]),
        }
    }

    pub(crate) fn resolve_step(&self, family: ScaleFamily, step: u8) -> Step {
        Step(Self::scale(&self.colors(), family, step))
    }

    pub(crate) fn accent(&self, step: u8) -> Hsla {
        self.resolve_step(ScaleFamily::Color, step).hsla()
    }

    /// The SDK stylesheet bound to this look's scales in the current mode. Cached per mode.
    pub(crate) fn style_theme(&self) -> Theme {
        let mode = self.mode();
        let (profile, scale) = (self.profile, self.ui_scale());
        let custom = self.custom.read().unwrap_or_else(|e| e.into_inner()).clone();
        let key = (
            (usize::from(mode == ThemeMode::Dark) * 2 + usize::from(profile == Profile::Studio)) * 4 + scale.index(),
            custom.version,
        );
        if let Some(theme) = self.themes.read().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return theme.clone();
        }
        let theme = Theme::bind(
            &self.app_stylesheet(profile, scale, mode, &custom),
            Arc::new(Scales::new(self)),
            xgpui_luma::style::scheme_name(mode),
        )
        .unwrap_or_else(|d| panic!("the SDK stylesheet binds to the app scales:\n{d}"));
        self.themes.write().unwrap_or_else(|e| e.into_inner()).insert(key, theme.clone());
        theme
    }

    /// The SDK stylesheet with the app's own layer over it.
    fn app_stylesheet(
        &self,
        profile: Profile,
        scale: Scale,
        mode: ThemeMode,
        custom: &Custom,
    ) -> xgpui_luma::style::lss::Stylesheet {
        // Switches keep the SDK default size (a 40 x 18 track and 14 thumb, what the Workshop shows) in fixed
        // lengths, so the Shell and Studio profiles don't shrink them; only the text-size menu scales them.
        let k = scale.factor();
        let switch = format!(
            "switch {{ track_width := {:.1}  track_height := {:.1}  thumb_size := {:.1} }}",
            40.0 * k,
            18.0 * k,
            14.0 * k
        );
        let dark = mode == ThemeMode::Dark;
        let tokens = if dark { &self.dark } else { &self.light };
        let chosen = custom.colors[usize::from(dark)];
        let palette = if chosen.is_default() {
            String::new()
        } else {
            Colors::of(tokens, chosen).lss(dark)
        };
        let font = custom
            .font
            .as_ref()
            .map(|family| format!("\ntokens {{ typography {{ font {{ sans = \"{family}\" }} }} }}"))
            .unwrap_or_default();
        let source = format!("{APP_LSS}\n{}\n{switch}\n{palette}{font}", profile.lss(scale));
        xgpui_luma::style::stylesheet()
            .with_source("app", xgpui_luma::style::lss::Source::new("app-look.lss", source))
            .unwrap_or_else(|d| panic!("app-look.lss compiles:\n{d}"))
    }

    /// A theme provider that follows this look's mode, for the SDK's live templates.
    pub(crate) fn provider(&self) -> Arc<dyn Fn() -> Theme + Send + Sync> {
        let look = self.clone();
        Arc::new(move || look.style_theme())
    }

    pub(crate) fn style_source(&self) -> xgpui_luma::style::ThemeSource {
        xgpui_luma::style::ThemeSource::Live(self.provider())
    }

    /// The SDK switch, following this look's mode.
    pub(crate) fn switch_template(
        &self,
    ) -> Arc<dyn xgpui_luma::controls::button::ButtonTemplate<xgpui_luma::controls::switch::SwitchData>> {
        Arc::new(xgpui_luma::controls::switch::StyledSwitchTemplate::live(self.provider()))
    }

    /// The SDK checkbox, following this look's mode.
    pub(crate) fn checkbox_template(
        &self,
    ) -> Arc<dyn xgpui_luma::controls::button::ButtonTemplate<xgpui_luma::controls::checkbox::CheckboxData>> {
        Arc::new(xgpui_luma::controls::checkbox::StyledCheckboxTemplate::live(self.provider()))
    }

    /// The SDK tabs, following this look's mode.
    pub(crate) fn tabs_template(&self) -> Arc<dyn xgpui_luma::controls::tabs::TabsTemplate> {
        let binding = xgpui_luma::style::StyleBinding::new("tabs", self.style_source());
        Arc::new(xgpui_luma::controls::tabs::ThemedTabsTemplate::new(Arc::new(
            xgpui_luma::controls::tabs::StyledTabsTheme::new(binding),
        )))
    }

    /// The SDK button, following this look's mode.
    pub(crate) fn button_template<D: Clone + 'static>(&self) -> xgpui_luma::controls::button::StyledButtonTemplate<D> {
        xgpui_luma::controls::button::StyledButtonTemplate::<D>::live(self.provider())
    }

    /// An SDK button builder that follows this look's mode.
    pub(crate) fn button(&self, id: impl Into<gpui::SharedString>) -> xgpui_luma::controls::button::ButtonBuilder {
        xgpui_luma::controls::button::Button::new(id).template(Arc::new(self.button_template()))
    }

    /// The SDK button drawn as a ghost: no fill, outline or shadow of its own. Rows paint hover and selection on top.
    pub(crate) fn ghost_button_template<D: Clone + 'static>(
        &self,
    ) -> xgpui_luma::controls::button::StyledButtonTemplate<D> {
        use xgpui_luma::style::lss::{Color, Overrides, PartId, Prop, Value};
        let clear = xgpui_luma::style::lss_color(gpui::transparent_black());
        let root = PartId::ROOT;
        self.button_template::<D>().with_overrides(
            &Overrides::new()
                .set(root, Prop::<Color>::new("background"), clear)
                .set(root, Prop::<Color>::new("border"), clear)
                .set(root, Prop::<Value>::new("shadow"), Value::Shadow(Vec::new().into())),
        )
    }

    /// The SDK slider, following this look's mode.
    pub(crate) fn slider_theme(&self) -> Arc<dyn xgpui_luma::controls::slider::SliderTheme> {
        Arc::new(xgpui_luma::controls::slider::StyledSliderTheme::new(xgpui_luma::style::StyleBinding::new(
            "slider",
            self.style_source(),
        )))
    }

    pub(crate) fn slider_template(&self) -> Arc<dyn xgpui_luma::controls::slider::SliderTemplate> {
        Arc::new(xgpui_luma::controls::slider::ThemedSliderTemplate::new(self.slider_theme()))
    }

    /// The SDK text field, following this look's mode.
    pub(crate) fn textfield_theme(&self) -> Arc<dyn xgpui_luma::controls::textfield::TextFieldTheme> {
        Arc::new(xgpui_luma::controls::text::StyledTextFieldTheme::new(self.style_source()))
    }

    pub(crate) fn textfield_template(&self) -> Arc<dyn xgpui_luma::controls::textfield::TextFieldTemplate> {
        Arc::new(xgpui_luma::controls::textfield::ThemedTextFieldTemplate::new(self.textfield_theme()))
    }

    /// The SDK textarea theme, following this look's mode.
    pub(crate) fn textarea_theme(&self) -> Arc<dyn xgpui_luma::controls::textarea::TextAreaTheme> {
        Arc::new(xgpui_luma::controls::text::StyledTextAreaTheme::new(self.style_source()))
    }

    /// The SDK selector and its popup panel, following this look's mode.
    pub(crate) fn selector_template<T>(&self) -> Arc<dyn xgpui_luma::controls::selector::SelectorTemplate<T>>
    where
        T: xgpui_luma::controls::selector::SelectorItemLike + 'static,
    {
        let menu = xgpui_luma::controls::selector_list::selector_items_panel_source(self.style_source());
        let theme = xgpui_luma::controls::selector::StyledSelectorTheme::new(self.style_source(), menu);
        Arc::new(xgpui_luma::controls::selector::ThemedSelectorTemplate::new(
            Arc::new(theme),
            xgpui_luma::controls::selector_list::default_selector_items_template::<T>(),
        ))
    }

    /// The SDK accordion, following this look's mode.
    pub(crate) fn accordion_theme(&self) -> Arc<dyn xgpui_luma::controls::accordion::AccordionTheme> {
        Arc::new(LookAccordionTheme {
            styled: xgpui_luma::controls::accordion::StyledAccordion::new(xgpui_luma::style::StyleBinding::new(
                "accordion",
                self.style_source(),
            )),
        })
    }

    pub(crate) fn accordion_template(&self) -> Arc<dyn xgpui_luma::controls::accordion::AccordionTemplate> {
        Arc::new(xgpui_luma::controls::accordion::ThemedAccordionTemplate::new(self.accordion_theme()))
    }

    /// The SDK listbox surface and rows, following this look's mode.
    pub(crate) fn listbox_template(&self) -> Arc<dyn xgpui_luma::controls::listbox::ListBoxTemplate> {
        let binding = xgpui_luma::style::StyleBinding::new("listbox", self.style_source());
        Arc::new(xgpui_luma::controls::listbox::ThemedListBoxTemplate::new(
            xgpui_luma::controls::listbox::StyledListBox::new(binding),
        ))
    }

    /// The SDK tooltip, following this look's mode.
    pub(crate) fn tooltip_theme(&self) -> Arc<dyn xgpui_luma::controls::tooltip::TooltipTheme> {
        Arc::new(xgpui_luma::controls::tooltip::StyledTooltipTheme::new(xgpui_luma::style::StyleBinding::new(
            "tooltip",
            self.style_source(),
        )))
    }

    /// The SDK sidebar panel, following this look's mode.
    pub(crate) fn sidebar_template(&self) -> Arc<dyn xgpui_luma::controls::sidebar::SidebarPanelTemplate> {
        let menu = xgpui_luma::controls::floating_menu::StyledFloatingMenuTheme::new(
            xgpui_luma::style::StyleBinding::new("floating_menu", self.style_source()),
        );
        Arc::new(xgpui_luma::controls::sidebar::ThemedSidebarPanelTemplate::new_with_floating_menu_theme(
            Arc::new(LookSidebarTheme {
                binding: xgpui_luma::style::StyleBinding::new("sidebar", self.style_source()),
            }),
            Arc::new(menu),
        ))
    }

    /// The SDK resizable panels (dividers and grips), following this look's mode.
    pub(crate) fn resizable_panels_theme(
        &self,
    ) -> Arc<dyn xgpui_luma::controls::resizable_panels::ResizablePanelsTheme> {
        Arc::new(xgpui_luma::controls::resizable_panels::StyledResizablePanelsTheme::new(
            xgpui_luma::style::StyleBinding::new("resizable_panels", self.style_source()),
        ))
    }
}

/// `gray[n]`, `accent[n]` and `tone[n]` for app-owned `.lss`, from the SDK palette.
struct Scales {
    light: Colors,
    dark: Colors,
}
impl Scales {
    fn new(look: &Look) -> Self {
        Self { light: look.colors_for(ThemeMode::Light), dark: look.colors_for(ThemeMode::Dark) }
    }
}
impl TokenSource for Scales {
    fn roots(&self) -> &[&str] {
        &["gray", "accent", "tone"]
    }
    fn token(&self, _path: &str, _cx: &TokenCx<'_>) -> Option<Value> {
        None
    }
    fn index(&self, root: &str, index: i64, cx: &TokenCx<'_>) -> Option<Value> {
        let step = u8::try_from(index).ok().filter(|n| (1..=12).contains(n))?;
        let family = match root {
            "gray" => ScaleFamily::Gray,
            "accent" => ScaleFamily::Color,
            "tone" if cx.attr("tone") == Some("gray") => ScaleFamily::Gray,
            "tone" => ScaleFamily::Color,
            _ => return None,
        };
        let colors = if cx.scheme() == "dark" { &self.dark } else { &self.light };
        let rgb = Look::scale(colors, family, step).to_rgb();
        Some(Value::Color(Color::srgb(rgb.r, rgb.g, rgb.b, rgb.a)))
    }
    fn function(&self, _name: &str) -> Option<FunctionSig> {
        None
    }
}

/// `accordion.lss` read from the look's live theme.
struct LookAccordionTheme {
    styled: xgpui_luma::controls::accordion::StyledAccordion,
}
impl xgpui_luma::controls::accordion::AccordionTheme for LookAccordionTheme {
    fn resolve_trigger(
        &self,
        state: xgpui_luma::theme::InteractionState,
    ) -> xgpui_luma::controls::accordion::AccordionPalette {
        self.styled.trigger(state)
    }
    fn resolve_content(&self, _expanded: bool) -> xgpui_luma::controls::accordion::AccordionContentPalette {
        self.styled.content()
    }
    fn metrics(&self) -> MetricTokens {
        MetricTokens::default()
    }
    fn resolve_scale(&self, scale_factor: f32) -> xgpui_luma::controls::accordion::AccordionScale {
        self.styled.scale(scale_factor)
    }
}

/// `sidebar.lss` read from the look's live theme.
struct LookSidebarTheme {
    binding: xgpui_luma::style::StyleBinding,
}
impl xgpui_luma::controls::sidebar::SidebarTheme for LookSidebarTheme {
    fn style(&self) -> xgpui_luma::style::StyleBinding {
        self.binding.clone()
    }
}

/// The app's overrides of the SDK's own `.lss`.
const APP_LSS: &str = "
resizable_panels {
  /// Dividers match the app's other 1 px lines.
  divider := palette.border.default
}
switch {
  /// An off track is a visible, tinted channel in both modes (the SDK's is the input background).
  part track {
    background := gray[4]
    border     := gray[7]
    :checked  { background = palette.state.selected.background  border = background }
    :disabled { background = palette.state.disabled.background  border = palette.border.default }
  }
}
";
