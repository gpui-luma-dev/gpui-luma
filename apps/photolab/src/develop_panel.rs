//! The Develop sidebar: one slider per adjustment, bound to the viewport's adjustments.
use std::sync::Arc;

use gpui::{Context, Entity, IntoElement, Render, SharedString, Subscription, Window, div, prelude::*, px};
use lucide_svg_static::Icon;
use xgpui_luma::controls::button_family::ButtonFamilyRole;
use xgpui_luma::controls::checkbox::Checkbox;
use xgpui_luma::controls::range::slider::Slider;
use xgpui_luma_look_radix::{self as radix, ButtonSize, Look};

use crate::engine::adjust::{
    Adjustments, CONTRAST_RANGE, EXPOSURE_RANGE, SATURATION_RANGE, TEMPERATURE_RANGE, TINT_RANGE, UNIT_RANGE,
};
use crate::theme::PhotolabLookExt;
use crate::viewport::Viewport;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Param {
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Texture,
    Clarity,
    Dehaze,
    Saturation,
    Vibrance,
    Temperature,
    Tint,
}

impl Param {
    const ALL: [Param; 13] = [
        Self::Exposure,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Whites,
        Self::Blacks,
        Self::Texture,
        Self::Clarity,
        Self::Dehaze,
        Self::Saturation,
        Self::Vibrance,
        Self::Temperature,
        Self::Tint,
    ];
    /// The sliders of each group, in the order they appear.
    const WHITE_BALANCE: [Param; 2] = [Self::Temperature, Self::Tint];
    const TONE: [Param; 6] =
        [Self::Exposure, Self::Contrast, Self::Highlights, Self::Shadows, Self::Whites, Self::Blacks];
    const PRESENCE: [Param; 5] = [Self::Texture, Self::Clarity, Self::Dehaze, Self::Saturation, Self::Vibrance];

    fn index(self) -> usize {
        self as usize
    }

    fn id(self) -> &'static str {
        match self {
            Self::Exposure => "photolab-exposure",
            Self::Contrast => "photolab-contrast",
            Self::Highlights => "photolab-highlights",
            Self::Shadows => "photolab-shadows",
            Self::Whites => "photolab-whites",
            Self::Blacks => "photolab-blacks",
            Self::Texture => "photolab-texture",
            Self::Clarity => "photolab-clarity",
            Self::Dehaze => "photolab-dehaze",
            Self::Saturation => "photolab-saturation",
            Self::Vibrance => "photolab-vibrance",
            Self::Temperature => "photolab-temperature",
            Self::Tint => "photolab-tint",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Highlights => "Highlights",
            Self::Shadows => "Shadows",
            Self::Whites => "Whites",
            Self::Blacks => "Blacks",
            Self::Texture => "Texture",
            Self::Clarity => "Clarity",
            Self::Dehaze => "Dehaze",
            Self::Saturation => "Saturation",
            Self::Vibrance => "Vibrance",
            Self::Temperature => "Temperature",
            Self::Tint => "Tint",
        }
    }

    fn range(self) -> (f32, f32) {
        match self {
            Self::Exposure => EXPOSURE_RANGE,
            Self::Contrast => CONTRAST_RANGE,
            Self::Saturation => SATURATION_RANGE,
            Self::Temperature => TEMPERATURE_RANGE,
            Self::Tint => TINT_RANGE,
            Self::Highlights
            | Self::Shadows
            | Self::Whites
            | Self::Blacks
            | Self::Texture
            | Self::Clarity
            | Self::Dehaze
            | Self::Vibrance => UNIT_RANGE,
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Temperature => 50.0,
            Self::Tint => 1.0,
            _ => 0.01,
        }
    }

    fn get(self, adjust: &Adjustments) -> f32 {
        match self {
            Self::Exposure => adjust.exposure,
            Self::Contrast => adjust.contrast,
            Self::Highlights => adjust.highlights,
            Self::Shadows => adjust.shadows,
            Self::Whites => adjust.whites,
            Self::Blacks => adjust.blacks,
            Self::Texture => adjust.texture,
            Self::Clarity => adjust.clarity,
            Self::Dehaze => adjust.dehaze,
            Self::Saturation => adjust.saturation,
            Self::Vibrance => adjust.vibrance,
            Self::Temperature => adjust.temperature,
            Self::Tint => adjust.tint,
        }
    }

    fn set(self, adjust: &mut Adjustments, value: f32) {
        match self {
            Self::Exposure => adjust.exposure = value,
            Self::Contrast => adjust.contrast = value,
            Self::Highlights => adjust.highlights = value,
            Self::Shadows => adjust.shadows = value,
            Self::Whites => adjust.whites = value,
            Self::Blacks => adjust.blacks = value,
            Self::Texture => adjust.texture = value,
            Self::Clarity => adjust.clarity = value,
            Self::Dehaze => adjust.dehaze = value,
            Self::Saturation => adjust.saturation = value,
            Self::Vibrance => adjust.vibrance = value,
            Self::Temperature => adjust.temperature = value,
            Self::Tint => adjust.tint = value,
        }
    }

    fn display(self, value: f32) -> String {
        match self {
            Self::Exposure => format!("{value:+.2} EV"),
            Self::Temperature => format!("{value:.0} K"),
            Self::Tint => format!("{value:+.0}"),
            // The unit-range sliders show as -100 to +100.
            _ => format!("{:+.0}", value * 100.0),
        }
    }

    fn is_white_balance(self) -> bool {
        matches!(self, Self::Temperature | Self::Tint)
    }
}

pub(crate) struct DevelopPanel {
    look: Arc<Look>,
    viewport: Entity<Viewport>,
    sliders: [Slider; 13],
    reset: gpui::Entity<xgpui_luma::controls::button::Button>,
    lens: Checkbox,
    lens_enabled: bool,
    /// The lens correction state the checkbox last showed.
    lens_synced: bool,
    /// The value each slider last showed, so a viewport change moves a slider only when it differs.
    synced: [f32; 13],
    enabled: [bool; 13],
    _observe: Subscription,
}

impl DevelopPanel {
    pub fn new(look: &Arc<Look>, viewport: Entity<Viewport>, cx: &mut Context<Self>) -> Self {
        let initial = Adjustments::default();
        let sliders = Param::ALL.map(|param| {
            let (low, high) = param.range();
            radix::Slider::new(param.id())
                .look(look)
                .range(low..high)
                .step(param.step())
                .value(param.get(&initial))
                .enabled(false)
                .on_value_changed(cx, move |this: &mut Self, _, value, cx| this.changed(param, value, cx))
                .spawn(cx)
        });
        let reset = radix::Button::new("photolab-reset")
            .role(ButtonFamilyRole::Icon)
            .icon(Icon::RotateCcw)
            .look(look)
            .size(ButtonSize::Two)
            .on_activate(cx, |this: &mut Self, cx| this.reset(cx))
            .spawn(cx);
        let lens = radix::Checkbox::new("photolab-lens")
            .look(look)
            // The label is its own text beside the box; without this the box prints its id.
            .indicator_only()
            .checked(true)
            .enabled(false)
            .on_value_changed(cx, |this: &mut Self, checked, cx| this.lens_changed(checked, cx))
            .spawn(cx);
        Self {
            look: look.clone(),
            sliders,
            reset,
            lens,
            lens_enabled: false,
            lens_synced: true,
            synced: Param::ALL.map(|param| param.get(&initial)),
            enabled: [false; 13],
            _observe: cx.observe(&viewport, |this, _, cx| this.sync(cx)),
            viewport,
        }
    }

    fn changed(&mut self, param: Param, value: f32, cx: &mut Context<Self>) {
        self.synced[param.index()] = value;
        let mut adjust = self.viewport.read(cx).adjustments();
        param.set(&mut adjust, value);
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
        cx.notify();
    }

    fn lens_changed(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.lens_synced = checked;
        let mut adjust = self.viewport.read(cx).adjustments();
        adjust.lens_correction = checked;
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.viewport.update(cx, |viewport, cx| viewport.reset_adjustments(cx));
    }

    /// Follow the viewport: enable the sliders once an image is loaded, and move any slider whose
    /// value changed there (a new file's as-shot white, or a reset).
    fn sync(&mut self, cx: &mut Context<Self>) {
        let (adjust, has_image, has_white, has_lens) = {
            let viewport = self.viewport.read(cx);
            (
                viewport.adjustments(),
                viewport.has_image(),
                viewport.as_shot_white().is_some(),
                viewport.has_lens_correction(),
            )
        };
        let lens_enabled = has_image && has_lens;
        if self.lens_enabled != lens_enabled {
            self.lens_enabled = lens_enabled;
            self.lens.update(cx, |checkbox, cx| checkbox.set_enabled(lens_enabled, cx));
        }
        if self.lens_synced != adjust.lens_correction {
            self.lens_synced = adjust.lens_correction;
            self.lens.update(cx, |checkbox, cx| checkbox.set_data(adjust.lens_correction, cx));
        }
        for param in Param::ALL {
            let i = param.index();
            let enabled = has_image && (!param.is_white_balance() || has_white);
            if self.enabled[i] != enabled {
                self.enabled[i] = enabled;
                self.sliders[i].update(cx, |slider, cx| slider.set_enabled(enabled, cx));
            }
            let value = param.get(&adjust);
            if (self.synced[i] - value).abs() > f32::EPSILON {
                self.synced[i] = value;
                self.sliders[i].update(cx, |slider, cx| slider.set_value(f64::from(value), cx));
            }
        }
        cx.notify();
    }
}

impl Render for DevelopPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chrome = self.look.chrome();
        let (adjust, histogram) = {
            let viewport = self.viewport.read(cx);
            (viewport.adjustments(), viewport.histogram().cloned())
        };
        let (lens_label, lens_text) = if self.lens_enabled {
            ("Lens correction", chrome.body_text)
        } else if self.viewport.read(cx).has_image() {
            ("No lens correction in this file", chrome.muted_text)
        } else {
            ("Lens correction", chrome.muted_text)
        };
        let row = |param: Param| {
            let enabled = self.enabled[param.index()];
            let value: SharedString = if enabled {
                param.display(param.get(&adjust)).into()
            } else {
                "—".into()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(12.0))
                        .text_color(chrome.body_text)
                        .child(param.label())
                        .child(div().text_color(chrome.muted_text).child(value)),
                )
                .child(self.sliders[param.index()].clone())
        };
        let group = |title: &'static str, params: &[Param]| {
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().text_size(px(12.0)).text_color(chrome.muted_text).child(title))
                .children(params.iter().map(|param| row(*param)))
        };
        div()
            .id("photolab-develop-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(crate::histogram_view::histogram_view(&self.look, histogram))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_size(px(12.0)).text_color(chrome.muted_text).child("DEVELOP"))
                    .child(self.reset.clone()),
            )
            .child(group("WHITE BALANCE", &Param::WHITE_BALANCE))
            .child(group("TONE", &Param::TONE))
            .child(group("PRESENCE", &Param::PRESENCE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(div().text_size(px(12.0)).text_color(chrome.muted_text).child("LENS"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(self.lens.clone())
                            .child(div().text_size(px(12.0)).text_color(lens_text).child(lens_label)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use xgpui_luma::controls::range::slider::{SliderEvent, ThumbId};

    fn open(app: &mut TestAppContext) -> (Entity<Viewport>, Entity<DevelopPanel>, gpui::VisualTestContext) {
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let mut parts = None;
        let (_, cx) = app.add_window_view(|_, cx| {
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            let panel = cx.new(|cx| DevelopPanel::new(&look, viewport.clone(), cx));
            parts = Some((viewport, panel.clone()));
            gpui::Empty
        });
        let (viewport, panel) = parts.unwrap();
        (viewport, panel, cx.clone())
    }

    #[test]
    fn sliders_start_disabled_and_a_viewport_change_moves_the_matching_slider() {
        let mut app = TestAppContext::single();
        let (viewport, panel, mut cx) = open(&mut app);
        cx.update(|_, cx| assert_eq!(panel.read(cx).enabled, [false; 13], "no image, nothing to adjust"));
        viewport.update(&mut cx, |viewport, cx| {
            viewport.set_adjustments(Adjustments { exposure: 1.5, contrast: -0.25, ..Default::default() }, cx)
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let panel = panel.read(cx);
            assert_eq!(panel.synced[Param::Exposure.index()], 1.5);
            assert_eq!(panel.synced[Param::Contrast.index()], -0.25);
        });
    }

    #[test]
    fn a_slider_event_reaches_the_viewport_and_reset_restores_it() {
        let mut app = TestAppContext::single();
        let (viewport, panel, mut cx) = open(&mut app);
        let slider = cx.update(|_, cx| panel.read(cx).sliders[Param::Temperature.index()].clone());
        slider.update(&mut cx, |_, cx| cx.emit(SliderEvent::ValueChanged { thumb_id: ThumbId::next(), value: 4200.0 }));
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(viewport.read(cx).adjustments().temperature, 4200.0));
        panel.update(&mut cx, |panel, cx| panel.reset(cx));
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(viewport.read(cx).adjustments(), Adjustments::as_shot(None)));
    }

    #[test]
    fn the_panel_draws_a_histogram_area_above_the_controls() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let (_, cx) = app.add_window_view(|_, cx| {
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            DevelopPanel::new(&look, viewport, cx)
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds("photolab-histogram").expect("the histogram area is drawn even before an image");
        assert_eq!(bounds.size.height, px(96.0));
    }

    #[test]
    fn a_short_window_scrolls_the_panel_instead_of_squeezing_the_histogram() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let (_, cx) = app.add_window_view(|_, cx| {
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            DevelopPanel::new(&look, viewport, cx)
        });
        // A laptop-sized window: far shorter than the panel's content.
        cx.simulate_resize(gpui::size(px(260.0), px(480.0)));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("photolab-histogram").expect("the histogram is laid out");
        assert_eq!(bounds.size.height, px(96.0), "the histogram keeps its height: {bounds:?}");
    }

    #[test]
    fn every_parameter_formats_and_clamps_inside_its_range() {
        for param in Param::ALL {
            let (low, high) = param.range();
            assert!(low < high && param.step() > 0.0 && param.step() < high - low);
            assert!(!param.display(low).is_empty() && !param.display(high).is_empty());
            let mut adjust = Adjustments::default();
            param.set(&mut adjust, high);
            assert_eq!(param.get(&adjust), high);
        }
    }
}
