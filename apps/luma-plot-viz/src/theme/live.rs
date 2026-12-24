//! The app's theme: the SDK's look ([`SdkLook`]) plus the light and dark tokens the charts paint with.
use std::sync::Arc;

use xgpui_luma::controls::{
    button::{ButtonData, ButtonTemplate},
    radio_button::RadioButtonData,
    scrollbar::ScrollbarTheme,
    selector::SelectorTheme,
    tabs::TabsTheme,
    tooltip::TooltipTheme,
};
use xgpui_luma::look::SdkLook;
use xgpui_luma::style::StyleBinding;
use xgpui_luma::theme::{ThemeMode, ThemeTokens};

/// Clones share the mode, including clones retained by tooltip closures.
#[derive(Clone)]
pub(crate) struct AppTheme {
    look: SdkLook,
    /// Light and dark.
    tokens: Arc<[ThemeTokens; 2]>,
}

impl AppTheme {
    pub(crate) fn new() -> Self {
        Self { look: SdkLook::new(ThemeMode::Dark), tokens: Arc::new([ThemeTokens::light(), ThemeTokens::dark()]) }
    }

    pub(crate) fn mode(&self) -> ThemeMode {
        self.look.mode()
    }

    pub(crate) fn set_mode(&self, mode: ThemeMode) {
        self.look.set_mode(mode);
    }

    pub(crate) fn tokens(&self) -> &ThemeTokens {
        &self.tokens[usize::from(self.mode() == ThemeMode::Dark)]
    }

    /// `control`'s `.lss` in the current mode.
    pub(crate) fn binding(&self, control: &'static str) -> StyleBinding {
        self.look.binding(control)
    }

    pub(crate) fn button_template<D: ButtonData>(&self) -> Arc<dyn ButtonTemplate<D>> {
        Arc::new(self.look.button_template::<D>())
    }

    pub(crate) fn radio_template(&self) -> Arc<dyn ButtonTemplate<RadioButtonData>> {
        self.look.radio_button_template()
    }

    pub(crate) fn tabs_theme(&self) -> Arc<dyn TabsTheme> {
        self.look.tabs_theme()
    }

    pub(crate) fn selector_theme(&self) -> Arc<dyn SelectorTheme> {
        self.look.selector_theme()
    }

    pub(crate) fn scrollbar_theme(&self) -> Arc<dyn ScrollbarTheme> {
        self.look.scrollbar_theme()
    }

    pub(crate) fn tooltip_theme(&self) -> Arc<dyn TooltipTheme> {
        self.look.tooltip_theme()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xgpui_luma::style::PartRead;

    #[test]
    fn retained_control_themes_follow_the_mode() {
        let theme = AppTheme::new();
        let tooltip = theme.tooltip_theme();
        let selector = theme.selector_theme();
        let independent = AppTheme::new();
        let colors = || {
            [
                tooltip.style().resolve(&[], 1.0).root().color("background"),
                selector.menu().resolve(&[], 1.0).root().color("background"),
                theme.binding("card").resolve(&[], 1.0).root().color("foreground"),
            ]
        };
        let dark = colors();
        theme.set_mode(ThemeMode::Light);
        let light = colors();
        for i in 0..dark.len() {
            assert_ne!(dark[i], light[i], "style {i} retained stale colors");
        }
        theme.set_mode(ThemeMode::Dark);
        assert_eq!(colors(), dark);
        assert_eq!(independent.mode(), ThemeMode::Dark);
    }
}
