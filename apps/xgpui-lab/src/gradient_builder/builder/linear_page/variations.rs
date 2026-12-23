//! A variation stores the editable sources, independent of the renderer and display.
use super::*;
use crate::gradient_builder::paint::{ImageAdjustments, rasterize_gradient_preview};
use gpui::{ImageSource, img};

#[derive(Clone, PartialEq)]
pub(super) struct Gradient {
    stops: Vec<(f32, ColorValue)>,
    kind: GradientType,
    angle: f32,
    adjustments: ImageAdjustments,
}

pub(in crate::gradient_builder::builder) fn initial_stops() -> Vec<(f32, ColorValue)> {
    [(0., 198., 1., 0.24), (0.5, 313., 0.48, 0.45), (1., 33., 1., 0.46)]
        .into_iter()
        .map(|(position, hue, s, l)| (position, srgb_source(gpui::hsla(hue / 360., s, l, 1.))))
        .collect()
}

impl Gradient {
    fn linear(stops: Vec<(f32, ColorValue)>, angle: f32) -> Self {
        Self { stops, angle, kind: GradientType::Linear, adjustments: ImageAdjustments::default() }
    }

    fn preset(angle: f32, values: &[(u8, u32)]) -> Self {
        let stops = values
            .iter()
            .map(|&(at, packed)| {
                let c = gpui::rgb(packed);
                (f32::from(at) / 100., ColorValue::display_p3(c.r, c.g, c.b, 1.))
            })
            .collect();
        Self::linear(stops, angle)
    }

    fn thumbnail(&self) -> Option<Arc<RenderImage>> {
        let stops = self
            .stops
            .iter()
            .map(|&(p, c)| (p, encode(self.adjustments.adjust_color(c), OutputSpace::Srgb)))
            .collect::<Vec<_>>();
        rasterize_gradient_preview(self.kind, size(px(90.), px(54.)), &stops, self.angle)
    }
}

pub(super) struct Variation {
    gradient: Gradient,
    button: Entity<Button>,
}

impl Variation {
    pub(super) fn presets(look: &Look, cx: &mut Context<GradientBuilder>) -> Vec<Self> {
        [
            ("Horizon", Gradient::linear(initial_stops(), 90.)),
            (
                "First Light",
                Gradient::preset(
                    180.,
                    &[(0, 0x242060), (34, 0x9c65fa), (62, 0xff7c96), (75, 0xffcd94), (100, 0xfff5da)],
                ),
            ),
            ("Undertow", Gradient::preset(90., &[(0, 0x06123f), (40, 0x0056da), (74, 0x00d8cf), (100, 0xd8ff83)])),
            (
                "Silk",
                Gradient::preset(
                    90.,
                    &[(0, 0x98659e), (30, 0xffc7a4), (44, 0xfff6dc), (67, 0xe2a9d1), (100, 0x7679ea)],
                ),
            ),
            ("Ember", Gradient::preset(0., &[(0, 0xffdb56), (26, 0xff5716), (58, 0xd40741), (100, 0x240025)])),
            (
                "Blacklight",
                Gradient::preset(
                    90.,
                    &[(0, 0x060525), (36, 0x5127ff), (54, 0xefa4ff), (72, 0x9419ed), (100, 0x170946)],
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (label, gradient))| Self::new(i, label, gradient, look, cx))
        .collect()
    }

    fn new(i: usize, label: &str, gradient: Gradient, look: &Look, cx: &mut Context<GradientBuilder>) -> Self {
        let thumbnail = gradient.thumbnail();
        let button = radix::Button::new(format!("linear-variation-{i}"))
            .look(look)
            .content_only()
            .with_template_modifier(move |row, _| {
                row.relative()
                    .w(px(90.))
                    .h(px(54.))
                    .p_0()
                    .debug_selector(move || format!("linear-variation-{i}"))
                    .when_some(thumbnail.clone(), |row, image| {
                        row.child(img(ImageSource::Render(image)).absolute().inset_0().size_full().rounded_md())
                    })
            })
            .on_activate(cx, move |lab, cx| lab.recall_linear(i, cx))
            .spawn(cx)
            .tooltip(Tooltip::new(ui(label.to_owned())), cx);
        button.update(cx, |b, cx| b.set_aria_label(Some(ui(label.to_owned())), cx));
        Self { gradient, button }
    }
}

impl GradientBuilder {
    fn linear_snapshot(&self, cx: &Context<Self>) -> Gradient {
        Gradient {
            stops: self.preview_stops(cx),
            angle: self.rotation_deg,
            kind: self.gradient_type,
            adjustments: self.image_adjustments,
        }
    }

    pub(super) fn load_linear(&mut self, gradient: Gradient, cx: &mut Context<Self>) {
        self.stop_rotation(cx);
        self.linear.inspecting = false;
        self.selected_stop = None;
        let bar = stops::StopBar::new(&gradient.stops, &self.look, cx);
        self.gradient_stops = bar.slider;
        self.stop_colors = bar.colors;
        self.domain_renderer = bar.domain;
        self.track_context = bar.track;
        self.gradient_type = gradient.kind;
        let id = match gradient.kind {
            GradientType::Linear => "linear",
            GradientType::Radial => "radial",
            GradientType::Conic => "conic",
        };
        self.type_selector.update(cx, |s, cx| {
            s.set_selected_id(id, cx);
        });
        self.rotation_deg = gradient.angle;
        self.image_adjustments = gradient.adjustments;
        for (slider, value) in [
            (&self.rotation_slider, self.rotation_deg),
            (&self.saturation_slider, self.image_adjustments.saturation),
            (&self.vibrance_slider, self.image_adjustments.vibrance),
        ] {
            slider.update(cx, |s, cx| s.set_value(value, cx));
        }
        self.export_status = None;
        self.rebuild_stops(cx);
    }

    fn recall_linear(&mut self, index: usize, cx: &mut Context<Self>) {
        let current = self.linear_snapshot(cx);
        let next = &self.linear.variations[index].gradient;
        if current != *next {
            self.linear.previous = Some(current);
            self.load_linear(next.clone(), cx);
        }
    }

    pub(super) fn reset_linear(&mut self, cx: &mut Context<Self>) {
        self.load_linear(self.linear.variations[0].gradient.clone(), cx);
        self.linear.previous = None;
        self.mesh_aspect_ratio_preset = MeshAspectRatioPreset::Fill;
        self.mesh_aspect_ratio_selector.update(cx, |s, cx| {
            s.set_selected_id("fill", cx);
        });
        self.angle_speed = 30.;
        self.angle_speed_slider.update(cx, |s, cx| s.set_value(30., cx));
        cx.notify();
    }

    pub(super) fn save_linear(&mut self, cx: &mut Context<Self>) {
        let gradient = self.linear_snapshot(cx);
        if self.linear.variations.iter().any(|v| v.gradient == gradient) {
            return;
        }
        let i = self.linear.variations.len();
        self.linear
            .variations
            .push(Variation::new(i, &format!("Variation {}", i + 1), gradient, &self.look, cx));
        cx.notify();
    }

    pub(super) fn linear_variations(&self, cx: &mut Context<Self>) -> Div {
        let current = self.linear_snapshot(cx);
        let active = self.linear.variations.iter().position(|v| v.gradient == current);
        let save = &self.linear.save;
        if save.read(cx).is_enabled() != active.is_none() {
            save.update(cx, |b, cx| b.set_enabled(active.is_none(), cx));
        }
        let title = control_row()
            .justify_between()
            .child(text(&self.look, TextRole::Name, "Variations"))
            .when(self.linear.previous.is_some(), |row| row.child(self.linear.undo.clone()));
        let thumbs = self.linear.variations.iter().enumerate().map(|(i, v)| {
            div()
                .p(px(3.))
                .border_1()
                .rounded_lg()
                .border_color(if active == Some(i) {
                    self.look.chrome().title_text
                } else {
                    gpui::transparent_black()
                })
                .child(v.button.clone())
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(title)
            .child(control_row().gap_2().children(thumbs).child(save.clone()))
    }
}
