//! The Develop sidebar: one slider per adjustment, bound to the viewport's adjustments.
use std::sync::Arc;

use gpui::{Context, Entity, IntoElement, Render, SharedString, Subscription, Window, div, prelude::*, px};
use lucide_svg_static::Icon;
use xgpui_luma::controls::button_family::ButtonFamilyRole;
use xgpui_luma::controls::checkbox::Checkbox;
use xgpui_luma::controls::radio_group::{self, RadioGroup, RadioGroupItem};
use xgpui_luma_color::color_slider::color_spec::Hsv;
use xgpui_luma_color::color_field::{CircleDomain, ColorFieldEvent, ColorFieldState, HueSaturationWheelModel};
use xgpui_luma::controls::range::slider::Slider;
use xgpui_luma::controls::selector::SelectorItem;
use xgpui_luma_look_radix::{self as radix, ButtonSize, Look};

use crate::engine::adjust::{
    Adjustments, CONTRAST_RANGE, Profile, EXPOSURE_RANGE, SATURATION_RANGE, TEMPERATURE_RANGE, TINT_RANGE, UNIT_RANGE,
};
use crate::engine::geometry::STRAIGHTEN_RANGE;
use crate::theme::PhotolabLookExt;
use crate::viewport::Viewport;

/// The number of sliders.
const COUNT: usize = 21;
/// The grading ranges, in the picker's order.
const RANGE_NAMES: [&str; 4] = ["Shadows", "Midtones", "Highlights", "Global"];
/// The picker's index of the global grade.
const GLOBAL: usize = 3;
/// The crop ratios on offer, as long side over short side; the first leaves the crop free.
const CROP_RATIOS: [(&str, Option<f32>); 7] = [
    ("Free", None),
    ("1:1", Some(1.0)),
    ("3:2", Some(1.5)),
    ("4:3", Some(4.0 / 3.0)),
    ("5:4", Some(1.25)),
    ("7:5", Some(1.4)),
    ("16:9", Some(16.0 / 9.0)),
];
/// The color wheel's diameter.
const WHEEL_SIZE: f32 = 168.0;

type ViewportAction = fn(&mut Viewport, &mut Context<Viewport>);

const GEOMETRY_BUTTONS: [(&str, Icon, ViewportAction); 6] = [
    ("photolab-crop", Icon::Crop, Viewport::toggle_crop),
    ("photolab-rotate-left", Icon::RotateCcwSquare, Viewport::rotate_left),
    ("photolab-rotate-right", Icon::RotateCwSquare, Viewport::rotate_right),
    ("photolab-flip-horizontal", Icon::SquareCenterlineDashedHorizontal, Viewport::flip_horizontal),
    ("photolab-flip-vertical", Icon::SquareCenterlineDashedVertical, Viewport::flip_vertical),
    ("photolab-swap-ratio", Icon::ArrowLeftRight, Viewport::swap_crop_ratio),
];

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
    NoiseLuminance,
    NoiseColor,
    /// Color grading: the tint of the range the picker selects, then how the ranges sit.
    GradeHue,
    GradeSaturation,
    GradeLuminance,
    Blending,
    Balance,
    Straighten,
}

impl Param {
    const ALL: [Param; COUNT] = [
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
        Self::NoiseLuminance,
        Self::NoiseColor,
        Self::GradeHue,
        Self::GradeSaturation,
        Self::GradeLuminance,
        Self::Blending,
        Self::Balance,
        Self::Straighten,
    ];
    /// The selected range's sliders.
    const GRADE_TINT: [Param; 3] = [Self::GradeHue, Self::GradeSaturation, Self::GradeLuminance];
    /// The sliders of each group, in the order they appear.
    const WHITE_BALANCE: [Param; 2] = [Self::Temperature, Self::Tint];
    const TONE: [Param; 6] =
        [Self::Exposure, Self::Contrast, Self::Highlights, Self::Shadows, Self::Whites, Self::Blacks];
    const PRESENCE: [Param; 5] = [Self::Texture, Self::Clarity, Self::Dehaze, Self::Saturation, Self::Vibrance];

    const NOISE: [Param; 2] = [Self::NoiseLuminance, Self::NoiseColor];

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
            Self::NoiseLuminance => "photolab-noise-luminance",
            Self::NoiseColor => "photolab-noise-color",
            Self::GradeHue => "photolab-grade-hue",
            Self::GradeSaturation => "photolab-grade-saturation",
            Self::GradeLuminance => "photolab-grade-luminance",
            Self::Blending => "photolab-grade-blending",
            Self::Balance => "photolab-grade-balance",
            Self::Straighten => "photolab-straighten",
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
            Self::NoiseLuminance => "Luminance",
            Self::NoiseColor => "Color",
            Self::GradeHue => "Hue",
            Self::GradeSaturation => "Saturation",
            Self::GradeLuminance => "Luminance",
            Self::Blending => "Blending",
            Self::Balance => "Balance",
            Self::Straighten => "Straighten",
        }
    }

    fn range(self) -> (f32, f32) {
        match self {
            Self::Exposure => EXPOSURE_RANGE,
            Self::Contrast => CONTRAST_RANGE,
            Self::Saturation => SATURATION_RANGE,
            Self::Temperature => TEMPERATURE_RANGE,
            Self::Tint => TINT_RANGE,
            Self::Blending | Self::GradeSaturation | Self::NoiseLuminance | Self::NoiseColor => (0.0, 1.0),
            Self::GradeHue => (0.0, 360.0),
            Self::Straighten => STRAIGHTEN_RANGE,
            _ => UNIT_RANGE,
        }
    }

    fn step(self) -> f32 {
        match self {
            Self::Temperature => 50.0,
            Self::Straighten => 0.1,
            Self::Tint | Self::GradeHue => 1.0,
            _ => 0.01,
        }
    }

    /// The grading sliders read and write the tint of `range`; the others ignore it.
    fn get(self, adjust: &Adjustments, range: usize) -> f32 {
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
            Self::NoiseLuminance => adjust.noise_luminance,
            Self::NoiseColor => adjust.noise_color,
            Self::GradeHue => DevelopPanel::tint(adjust, range).hue,
            Self::GradeSaturation => DevelopPanel::tint(adjust, range).saturation,
            Self::GradeLuminance => DevelopPanel::tint(adjust, range).luminance,
            Self::Blending => adjust.grading.blending,
            Self::Balance => adjust.grading.balance,
            Self::Straighten => adjust.geometry.straighten,
        }
    }

    fn set(self, adjust: &mut Adjustments, range: usize, value: f32) {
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
            Self::NoiseLuminance => adjust.noise_luminance = value,
            Self::NoiseColor => adjust.noise_color = value,
            Self::GradeHue => DevelopPanel::tint_mut(adjust, range).hue = value,
            Self::GradeSaturation => DevelopPanel::tint_mut(adjust, range).saturation = value,
            Self::GradeLuminance => DevelopPanel::tint_mut(adjust, range).luminance = value,
            Self::Blending => adjust.grading.blending = value,
            Self::Balance => adjust.grading.balance = value,
            Self::Straighten => adjust.geometry.straighten = value,
        }
    }

    fn display(self, value: f32) -> String {
        match self {
            Self::Exposure => format!("{value:+.2} EV"),
            Self::Temperature => format!("{value:.0} K"),
            Self::Tint => format!("{value:+.0}"),
            Self::Blending | Self::GradeSaturation | Self::NoiseLuminance | Self::NoiseColor => {
                format!("{:.0}", value * 100.0)
            }
            Self::GradeHue => format!("{value:.0}°"),
            Self::Straighten => format!("{value:+.1}°"),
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
    sliders: [Slider; COUNT],
    reset: gpui::Entity<xgpui_luma::controls::button::Button>,
    original: gpui::Entity<xgpui_luma::controls::button::Button>,
    /// The grading range being edited: an index into shadows, midtones, highlights.
    range: usize,
    ranges: RadioGroup<RadioGroupItem>,
    profiles: RadioGroup<RadioGroupItem>,
    /// The profile the picker last showed.
    profile_synced: Profile,
    /// Crop, rotate left and right, flip across and down, and swap the crop's orientation.
    geometry_buttons: [Entity<xgpui_luma::controls::button::Button>; 6],
    crop_ratios: Entity<xgpui_luma::controls::selector::Selector<SelectorItem>>,
    /// The ratio the picker last showed.
    ratio_synced: Option<f32>,
    wheel: Entity<ColorFieldState>,
    /// The (hue, saturation) the wheel last showed.
    wheel_synced: (f32, f32),
    wheel_enabled: bool,
    lens: Checkbox,
    lens_enabled: bool,
    /// The lens correction state the checkbox last showed.
    lens_synced: bool,
    /// The value each slider last showed, so a viewport change moves a slider only when it differs.
    synced: [f32; COUNT],
    enabled: [bool; COUNT],
    _observe: Subscription,
    _wheel_events: Subscription,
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
                .value(param.get(&initial, 0))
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
        let original = radix::Button::new("photolab-original")
            .role(ButtonFamilyRole::Icon)
            .icon(Icon::Eye)
            .look(look)
            .size(ButtonSize::Two)
            .on_activate(cx, |this: &mut Self, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.toggle_original(cx));
            })
            .spawn(cx);
        let lens = radix::Checkbox::new("photolab-lens")
            .look(look)
            // The label is its own text beside the box; without this the box prints its id.
            .indicator_only()
            .checked(true)
            .enabled(false)
            .on_value_changed(cx, |this: &mut Self, checked, cx| this.lens_changed(checked, cx))
            .spawn(cx);
        let ranges = radio_group::horizontal("photolab-grade-range")
            .single_required()
            .selection_follows_active(true)
            // Short labels: segments are equal and four full names are wider than the sidebar. The
            // selected range is named in full below the picker.
            .items([
                RadioGroupItem::new("shadows").label("S"),
                RadioGroupItem::new("midtones").label("M"),
                RadioGroupItem::new("highlights").label("H"),
                RadioGroupItem::new("global").label("All"),
            ])
            .selected("shadows")
            .template(radix::segmented_radio_template(look))
            .on_selection_changed(cx, |this: &mut Self, id, cx| {
                let index = match id.as_deref() {
                    Some("midtones") => 1,
                    Some("highlights") => 2,
                    Some("global") => 3,
                    _ => 0,
                };
                this.select_range(index, cx);
            })
            .spawn(cx);
        let profiles = radio_group::horizontal("photolab-profile")
            .single_required()
            .selection_follows_active(true)
            .items([
                RadioGroupItem::new("standard").label("Normal"),
                RadioGroupItem::new("high-contrast").label("Strong"),
            ])
            .selected("standard")
            .template(radix::segmented_radio_template(look))
            .on_selection_changed(cx, |this: &mut Self, id, cx| {
                let profile = match id.as_deref() {
                    Some("high-contrast") => Profile::HighContrast,
                    _ => Profile::Standard,
                };
                this.profile_changed(profile, cx);
            })
            .spawn(cx);
        let geometry_buttons = GEOMETRY_BUTTONS.map(|(id, icon, action)| {
            radix::Button::new(id)
                .role(ButtonFamilyRole::Icon)
                .icon(icon)
                .look(look)
                .size(ButtonSize::Two)
                .on_activate(cx, move |this: &mut Self, cx| this.viewport.update(cx, action))
                .spawn(cx)
        });
        let crop_ratios = radix::Selector::new("photolab-crop-ratio")
            .look(look)
            .items(CROP_RATIOS.map(|(label, _)| SelectorItem::new(label).label(label)))
            .selected_id(CROP_RATIOS[0].0)
            .on_open_changed(cx, |this: &mut Self, open, cx| {
                this.viewport.update(cx, |viewport, _| viewport.set_menu_open(open));
            })
            .on_selection_changed(cx, |this: &mut Self, id, _, cx| {
                let ratio = CROP_RATIOS.iter().find(|(label, _)| id.as_ref() == *label).and_then(|(_, ratio)| *ratio);
                this.viewport.update(cx, |viewport, cx| viewport.set_crop_ratio(ratio, cx));
            })
            .spawn(cx);
        let wheel = cx.new(|_| {
            ColorFieldState::new(
                "photolab-grade-wheel",
                Hsv { h: 0.0, s: 0.0, v: 1.0, a: 1.0 },
                Arc::new(CircleDomain),
                Arc::new(HueSaturationWheelModel),
            )
            .thumb_size(14.0)
            .inside_field()
            .raster_image_prewarmed_square(WHEEL_SIZE)
        });
        wheel.update(cx, |wheel, cx| wheel.set_enabled(false, cx));
        let wheel_events = cx.subscribe(&wheel, |this, _, event: &ColorFieldEvent, cx| {
            if let ColorFieldEvent::ValueChanged(hsv) | ColorFieldEvent::Commit(hsv) = event {
                this.wheel_changed(hsv.h, hsv.s, cx);
            }
        });
        Self {
            ranges,
            profiles,
            geometry_buttons,
            crop_ratios,
            ratio_synced: None,
            profile_synced: initial.profile,
            wheel,
            range: 0,
            wheel_synced: (0.0, 0.0),
            wheel_enabled: false,
            _wheel_events: wheel_events,
            look: look.clone(),
            sliders,
            reset,
            original,
            lens,
            lens_enabled: false,
            lens_synced: true,
            synced: Param::ALL.map(|param| param.get(&initial, 0)),
            enabled: [false; COUNT],
            _observe: cx.observe(&viewport, |this, _, cx| this.sync(cx)),
            viewport,
        }
    }

    fn changed(&mut self, param: Param, value: f32, cx: &mut Context<Self>) {
        self.synced[param.index()] = value;
        let mut adjust = self.viewport.read(cx).adjustments();
        param.set(&mut adjust, self.range, value);
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
        cx.notify();
    }

    fn profile_changed(&mut self, profile: Profile, cx: &mut Context<Self>) {
        self.profile_synced = profile;
        let mut adjust = self.viewport.read(cx).adjustments();
        adjust.profile = profile;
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

    /// The tint of a range, in the picker's order: shadows, midtones, highlights, global.
    fn tint(adjust: &Adjustments, range: usize) -> crate::engine::grading::Tint {
        let g = &adjust.grading;
        [g.shadows, g.midtones, g.highlights, g.global][range]
    }

    fn tint_mut(adjust: &mut Adjustments, range: usize) -> &mut crate::engine::grading::Tint {
        let g = &mut adjust.grading;
        [&mut g.shadows, &mut g.midtones, &mut g.highlights, &mut g.global]
            .into_iter()
            .nth(range)
            .expect("the range is one of four")
    }

    fn wheel_changed(&mut self, hue: f32, saturation: f32, cx: &mut Context<Self>) {
        self.wheel_synced = (hue, saturation);
        let mut adjust = self.viewport.read(cx).adjustments();
        let tint = Self::tint_mut(&mut adjust, self.range);
        (tint.hue, tint.saturation) = (hue, saturation);
        self.viewport.update(cx, |viewport, cx| viewport.set_adjustments(adjust, cx));
        cx.notify();
    }

    fn select_range(&mut self, range: usize, cx: &mut Context<Self>) {
        self.range = range;
        self.sync(cx);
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
        let ratio = self.viewport.read(cx).crop_ratio();
        if self.ratio_synced != ratio {
            self.ratio_synced = ratio;
            if let Some((label, _)) = CROP_RATIOS.iter().find(|(_, listed)| *listed == ratio) {
                self.crop_ratios.update(cx, |ratios, cx| {
                    ratios.set_selected_id(*label, cx);
                });
            }
        }
        if self.profile_synced != adjust.profile {
            self.profile_synced = adjust.profile;
            let id = match adjust.profile {
                Profile::Standard => "standard",
                Profile::HighContrast => "high-contrast",
            };
            self.profiles.update(cx, |profiles, cx| profiles.set_selected(id, cx));
        }
        for param in Param::ALL {
            let i = param.index();
            let enabled = has_image && (!param.is_white_balance() || has_white);
            if self.enabled[i] != enabled {
                self.enabled[i] = enabled;
                self.sliders[i].update(cx, |slider, cx| slider.set_enabled(enabled, cx));
            }
            let value = param.get(&adjust, self.range);
            if (self.synced[i] - value).abs() > f32::EPSILON {
                self.synced[i] = value;
                self.sliders[i].update(cx, |slider, cx| slider.set_value(f64::from(value), cx));
            }
        }
        if self.wheel_enabled != has_image {
            self.wheel_enabled = has_image;
            self.wheel.update(cx, |wheel, cx| wheel.set_enabled(has_image, cx));
        }
        let tint = Self::tint(&adjust, self.range);
        if self.wheel_synced != (tint.hue, tint.saturation) {
            self.wheel_synced = (tint.hue, tint.saturation);
            self.wheel.update(cx, |wheel, cx| wheel.set_hsv_components(tint.hue, tint.saturation, 1.0, cx));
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
        let cropping = self.viewport.read(cx).is_cropping();
        let row = |param: Param| {
            let enabled = self.enabled[param.index()];
            let value: SharedString = if enabled {
                param.display(param.get(&adjust, self.range)).into()
            } else {
                "—".into()
            };
            div()
                .debug_selector(move || param.id().into())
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
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(
                                div().debug_selector(|| "photolab-original-button".into()).child(self.original.clone()),
                            )
                            .child(self.reset.clone()),
                    ),
            )
            .child({
                let [crop, left, right, across, down, swap] = self.geometry_buttons.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().text_size(px(12.0)).text_color(chrome.muted_text).child("CROP & ROTATE"))
                    .child(
                        div().debug_selector(|| "photolab-geometry-buttons".into()).flex().justify_between().children(
                            [crop, left, right, across, down]
                                .into_iter()
                                .zip(GEOMETRY_BUTTONS)
                                .map(|(button, (id, ..))| div().debug_selector(move || id.into()).child(button)),
                        ),
                    )
                    .child(row(Param::Straighten))
                    .when(cropping, |section| {
                        section
                            .child(div().flex().justify_center().child(
                                div().debug_selector(|| "photolab-crop-ratios".into()).child(self.crop_ratios.clone()),
                            ))
                            .child(
                                div().flex().items_center().gap(px(8.0)).child(swap).child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(chrome.muted_text)
                                        .child("Return applies, Esc cancels"),
                                ),
                            )
                    })
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().text_size(px(12.0)).text_color(chrome.muted_text).child("PROFILE"))
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .child(div().debug_selector(|| "photolab-profiles".into()).child(self.profiles.clone())),
                    ),
            )
            .child(group("WHITE BALANCE", &Param::WHITE_BALANCE))
            .child(group("TONE", &Param::TONE))
            .child(group("PRESENCE", &Param::PRESENCE))
            .child(group("NOISE REDUCTION", &Param::NOISE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().text_size(px(12.0)).text_color(chrome.muted_text).child("COLOR GRADING"))
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .child(div().debug_selector(|| "photolab-grade-ranges".into()).child(self.ranges.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(chrome.body_text)
                            .child(RANGE_NAMES[self.range]),
                    )
                    .child(
                        div()
                            .debug_selector(|| "photolab-grade-wheel".into())
                            .flex()
                            .flex_none()
                            .justify_center()
                            .child(div().size(px(WHEEL_SIZE)).child(self.wheel.clone())),
                    )
                    .children(Param::GRADE_TINT.map(row))
                    // Blending and Balance place the three tonal ranges against each other; the global
                    // grade has no range for them to move.
                    .when(self.range != GLOBAL, |group| group.child(row(Param::Blending)).child(row(Param::Balance))),
            )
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
        cx.update(|_, cx| assert_eq!(panel.read(cx).enabled, [false; COUNT], "no image, nothing to adjust"));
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
    fn the_wheel_edits_the_selected_range_and_follows_it() {
        let mut app = TestAppContext::single();
        let (viewport, panel, mut cx) = open(&mut app);
        let wheel = cx.update(|_, cx| panel.read(cx).wheel.clone());
        let turn = |cx: &mut gpui::VisualTestContext, hue, saturation| {
            wheel.update(cx, |_, cx| {
                cx.emit(ColorFieldEvent::ValueChanged(Hsv { h: hue, s: saturation, v: 1.0, a: 1.0 }))
            });
            cx.run_until_parked();
        };
        turn(&mut cx, 220.0, 0.4);
        panel.update(&mut cx, |panel, cx| panel.select_range(2, cx));
        // The highlights have no tint yet, so the wheel goes back to the center.
        cx.update(|_, cx| assert_eq!(panel.read(cx).wheel_synced, (0.0, 0.0)));
        turn(&mut cx, 45.0, 0.25);
        let grading = cx.update(|_, cx| viewport.read(cx).adjustments().grading);
        assert_eq!((grading.shadows.hue, grading.shadows.saturation), (220.0, 0.4));
        assert_eq!((grading.highlights.hue, grading.highlights.saturation), (45.0, 0.25));
        assert_eq!(grading.midtones.saturation, 0.0);
        // The global range is the fourth, and its sliders edit it alone.
        panel.update(&mut cx, |panel, cx| panel.select_range(3, cx));
        let sliders = cx.update(|_, cx| panel.read(cx).sliders.clone());
        for (param, value) in [(Param::GradeHue, 120.0), (Param::GradeSaturation, 0.3), (Param::GradeLuminance, -0.5)] {
            sliders[param.index()]
                .update(&mut cx, |_, cx| cx.emit(SliderEvent::ValueChanged { thumb_id: ThumbId::next(), value }));
            cx.run_until_parked();
        }
        let grading = cx.update(|_, cx| viewport.read(cx).adjustments().grading);
        assert_eq!((grading.global.hue, grading.global.saturation, grading.global.luminance), (120.0, 0.3, -0.5));
        assert_eq!(grading.shadows.hue, 220.0);
        cx.update(|_, cx| assert_eq!(panel.read(cx).wheel_synced, (120.0, 0.3)));
        panel.update(&mut cx, |panel, cx| panel.select_range(0, cx));
        cx.update(|_, cx| assert_eq!(panel.read(cx).wheel_synced, (220.0, 0.4)));
        // Reset clears every range.
        panel.update(&mut cx, |panel, cx| panel.reset(cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(viewport.read(cx).adjustments().grading.is_neutral());
            assert_eq!(panel.read(cx).wheel_synced, (0.0, 0.0));
        });
    }

    #[test]
    fn the_four_range_picker_fits_the_default_sidebar() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let (_, cx) = app.add_window_view(|_, cx| {
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            DevelopPanel::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(crate::style::INITIAL_SIDEBAR_WIDTH, px(1400.0)));
        cx.run_until_parked();
        let picker = cx.debug_bounds("photolab-grade-ranges").expect("the picker is laid out");
        let inside = crate::style::INITIAL_SIDEBAR_WIDTH - px(12.0);
        // It also fits the narrowest sidebar.
        assert!(picker.size.width <= crate::style::MIN_SIDEBAR_WIDTH - px(24.0), "{picker:?}");
        assert!(picker.left() >= px(12.0) && picker.right() <= inside, "{picker:?} must fit within {inside:?}");
    }

    #[test]
    fn blending_and_balance_show_for_the_tonal_ranges_only() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let (panel, cx) = app.add_window_view(|_, cx| {
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            DevelopPanel::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(px(260.0), px(2000.0)));
        for range in [0, 1, 2, GLOBAL, 0] {
            panel.update(cx, |panel, cx| panel.select_range(range, cx));
            cx.run_until_parked();
            for name in ["photolab-grade-blending", "photolab-grade-balance"] {
                assert_eq!(cx.debug_bounds(name).is_some(), range != GLOBAL, "{name} with range {range}");
            }
        }
    }

    #[test]
    fn the_crop_controls_fit_the_narrowest_sidebar() {
        let mut app = TestAppContext::single();
        let (viewport, _, _) = open(&mut app);
        let (_, cx) =
            app.add_window_view(|_, cx| DevelopPanel::new(&crate::theme::default_look(), viewport.clone(), cx));
        cx.simulate_resize(gpui::size(crate::style::MIN_SIDEBAR_WIDTH, px(1400.0)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("photolab-crop-ratios").is_none(), "ratios belong to the crop editor");
        viewport.update(cx, |viewport, cx| {
            viewport.pretend_image([600, 400]);
            viewport.toggle_crop(cx);
        });
        cx.run_until_parked();
        let room = crate::style::MIN_SIDEBAR_WIDTH - px(24.0);
        for name in ["photolab-geometry-buttons", "photolab-crop-ratios"] {
            let bounds = cx.debug_bounds(name).expect("laid out");
            assert!(bounds.size.width <= room, "{name}: {bounds:?} within {room:?}");
        }
    }

    #[test]
    fn the_profile_picker_fits_the_narrowest_sidebar() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let (_, cx) = app.add_window_view(|_, cx| {
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            DevelopPanel::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(crate::style::MIN_SIDEBAR_WIDTH, px(800.0)));
        cx.run_until_parked();
        let picker = cx.debug_bounds("photolab-profiles").expect("the picker is laid out");
        assert!(picker.size.width <= crate::style::MIN_SIDEBAR_WIDTH - px(24.0), "{picker:?}");
    }

    #[test]
    fn every_parameter_formats_and_clamps_inside_its_range() {
        for param in Param::ALL {
            let (low, high) = param.range();
            assert!(low < high && param.step() > 0.0 && param.step() < high - low);
            assert!(!param.display(low).is_empty() && !param.display(high).is_empty());
            let mut adjust = Adjustments::default();
            for range in 0..4 {
                param.set(&mut adjust, range, high);
                assert_eq!(param.get(&adjust, range), high);
            }
        }
    }
}
