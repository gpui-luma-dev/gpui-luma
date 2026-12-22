//! Compare the SDK's color fields with the Lab's sRGB shader.
mod benchmark;
mod model;
mod shader;

use model::Model;
use shader::FieldShader;
use std::sync::Arc;

use gpui::{Context, Entity, IntoElement, Render, Window, div, prelude::*, px};
use xgpui_luma::controls::button::Button;
use xgpui_luma_color::{
    color_field::{ColorFieldBackgroundPainter, ColorFieldEvent, ColorFieldState},
    color_slider::color_spec::Hsv,
};
use xgpui_luma_look_radix::{self as radix, Look};

use crate::{
    lab_controls::{Choice, labels},
    language::LabLabel as _,
    mini_app::{Definition, Group, MiniApp, Workspace},
    screen::{ComparePane, Hero, LabScreen, labeled_control},
};

pub(crate) const APP: Definition = Definition {
    id: Workspace::new("color-renderers"),
    label: "Color Renderers",
    group: Group::Lab,
    pages: &[("Field", "Color Fields")],
    warm: None,
    mount: |services, cx| Box::new(cx.new(|cx| FieldDemo::new(services.look.clone(), cx))),
};

const RENDERERS: [&str; 3] = ["Vector", "Raster", "Shader"];

struct FieldDemo {
    look: Arc<Look>,
    fields: [Entity<ColorFieldState>; 3],
    model: Model,
    model_picker: Choice,
    benchmarks: benchmark::Benchmarks,
    shader: Result<FieldShader, String>,
    colors: [Hsv; Model::ALL.len()],
    solo: Option<usize>,
    renderer: Choice,
    parameter: Option<Choice>,
    reset: Entity<Button>,
    shader_error: Option<String>,
}

impl FieldDemo {
    fn new(look: Arc<Look>, cx: &mut Context<Self>) -> Self {
        let model = Model::HueValue;
        let model_picker = Choice::new(
            "color-renderers-model",
            "Model",
            &look,
            labels(&Model::ALL.map(Model::label)),
            0,
            cx,
            |this: &mut Self, index, cx| this.set_model(Model::ALL[index], cx),
        );
        let shader = FieldShader::new().map_err(|error| error.to_string());
        let shader_error = shader.as_ref().err().cloned();
        let fields = Self::fields(model, model.initial(), shader.as_ref().ok(), cx);
        let parameter = Self::parameter(model, model.initial(), &look, cx);
        let renderer = Choice::new(
            "color-renderers-mode",
            "Renderer",
            &look,
            std::iter::once("All").chain(RENDERERS).map(str::to_owned).collect(),
            0,
            cx,
            |this: &mut Self, index, cx| {
                this.solo = index.checked_sub(1);
                this.sync_visible(cx);
            },
        );
        let reset = radix::Button::new("color-renderers-reset")
            .look(&look)
            .outline()
            .lab_label("Reset")
            .on_activate(cx, |this: &mut Self, cx| {
                let hsv = this.model.initial();
                if let (Some(choice), Some((_, values))) = (&this.parameter, this.model.fixed()) {
                    choice.sync(labels(values), this.model.fixed_index(hsv), cx);
                }
                this.select_color(hsv, cx);
            })
            .spawn(cx);
        Self {
            fields,
            model,
            model_picker,
            benchmarks: benchmark::Benchmarks::new(&look, cx),
            shader,
            colors: Model::ALL.map(Model::initial),
            solo: None,
            renderer,
            parameter,
            reset,
            shader_error,
            look,
        }
    }

    fn hsv(&self) -> Hsv {
        self.colors[self.model as usize]
    }

    fn set_model(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.model == model {
            return;
        }
        self.model = model;
        self.shader_error = self.shader.as_ref().err().cloned();
        self.fields = Self::fields(model, self.hsv(), self.shader.as_ref().ok(), cx);
        self.parameter = Self::parameter(model, self.hsv(), &self.look, cx);
        cx.notify();
    }

    // Discrete steps avoid rebuilding the CPU raster on every slider tick.
    fn parameter(model: Model, hsv: Hsv, look: &Look, cx: &mut Context<Self>) -> Option<Choice> {
        let (label, values) = model.fixed()?;
        Some(Choice::new(
            "color-renderers-parameter",
            label,
            look,
            labels(values),
            model.fixed_index(hsv),
            cx,
            |this: &mut Self, index, cx| this.select_color(this.model.with_fixed(this.hsv(), index), cx),
        ))
    }

    fn field(model: Model, hsv: Hsv, name: &str) -> ColorFieldState {
        let [first, second] = model.axes().map(crate::language::ui);
        ColorFieldState::new(format!("color-renderers-{name}"), hsv, model.domain(), model.sdk())
            .aria_label(crate::language::ui(name))
            .axis_labels(first, second)
            .rounded(px(0.))
            .inside_field()
            .vector()
    }

    fn fields(
        model: Model,
        hsv: Hsv,
        shader: Option<&FieldShader>,
        cx: &mut Context<Self>,
    ) -> [Entity<ColorFieldState>; 3] {
        let [vector, raster, mut gpu] = RENDERERS.map(|name| Self::field(model, hsv, name));
        if let Some(shader) = shader {
            gpu = gpu.background_painter(Self::report_errors(shader.painter(model), model, cx));
        }
        [vector, raster.raster_image(), gpu].map(|state| {
            let field = cx.new(|_| state);
            cx.subscribe(&field, |this, _, event, cx| {
                if let ColorFieldEvent::ValueChanged(hsv) | ColorFieldEvent::Commit(hsv) = event {
                    this.select_color(*hsv, cx);
                }
            })
            .detach();
            field
        })
    }

    fn report_errors(
        painter: ColorFieldBackgroundPainter,
        model: Model,
        cx: &Context<Self>,
    ) -> ColorFieldBackgroundPainter {
        let page = cx.weak_entity();
        Arc::new(move |bounds, hsv, window, cx| {
            painter(bounds, hsv, window, cx).inspect_err(|error| {
                // The field draws vector on this frame. Remove the failed painter after paint.
                let page = page.clone();
                let message = error.to_string();
                cx.defer(move |cx| {
                    let _ = page.update(cx, |this, cx| {
                        if this.model != model {
                            return;
                        }
                        this.shader_error = Some(message);
                        this.fields[2].update(cx, |field, cx| field.set_background_painter(None, cx));
                        cx.notify();
                    });
                });
            })
        })
    }

    fn select_color(&mut self, hsv: Hsv, cx: &mut Context<Self>) {
        if self.hsv() != hsv {
            self.colors[self.model as usize] = hsv;
            self.sync_visible(cx);
        }
    }

    fn sync_visible(&self, cx: &mut Context<Self>) {
        // Updating a hidden raster field can synchronously rebuild its image.
        for (index, field) in self.fields.iter().enumerate() {
            if self.solo.is_none_or(|i| i == index) && field.read(cx).hsv != self.hsv() {
                field.update(cx, |field, cx| field.set_hsv(self.hsv(), cx));
            }
        }
        cx.notify();
    }

    fn pane(&self, index: usize) -> ComparePane {
        let name = RENDERERS[index];
        let title = if index == 2 && self.shader_error.is_some() {
            "Vector fallback"
        } else {
            name
        };
        let mut visual = div().w_full().h(px(240.));
        if self.model.is_wheel() {
            // The SDK's wheel raster and pointer mapping both require square bounds.
            let side = if self.solo.is_some() { px(360.) } else { px(240.) };
            visual = div().size(side).mx_auto();
        }
        let visual = visual.child(self.fields[index].clone());
        ComparePane::new(title, visual).without_surface()
    }
}

impl Render for FieldDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hero = match self.solo {
            Some(index) => Hero::stage(self.pane(index)),
            None => Hero::compare_all((0..self.fields.len()).map(|index| self.pane(index))),
        };
        let sdk = self.fields[0].read(cx).model.as_ref();
        let screen = LabScreen::new("color-renderers", self.look.clone())
            .crumb(APP.label, "Color Fields")
            .title(APP.label)
            .lede("Drag in any field to compare the same color across renderers. Choose one renderer to inspect it on its own.")
            .hero(hero)
            .caption(self.model.caption(sdk, self.hsv()))
            .control(labeled_control(&self.look, self.model_picker.clone().into_element()))
            .control(labeled_control(&self.look, self.renderer.clone().into_element()))
            .action(self.reset.clone())
            .section(self.benchmarks.panel(self.model, &self.look))
            .notice(self.shader_error.as_ref().map(|error| format!("Shader unavailable. Using vector rendering. {error}")))
            .note("Each model remembers its selection. Reset restores the current model’s starting color.");
        match &self.parameter {
            Some(choice) => screen.control(labeled_control(&self.look, choice.clone().into_element())),
            None => screen,
        }
    }
}

impl MiniApp for FieldDemo {
    fn enter(&mut self, _: &'static str, _: &mut Context<Self>) {}
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.benchmarks.cancel(cx);
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, MouseButton, TestAppContext, point};
    use xgpui_luma_color::color_field::ColorFieldRenderer;

    #[test]
    fn switching_models_keeps_each_selection_and_uses_matching_domains() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|_, cx| FieldDemo::new(crate::theme::default_look(), cx));
        let (picker, mode) = cx.update(|_, cx| {
            let demo = page.read(cx);
            (demo.model_picker.clone(), demo.renderer.clone())
        });
        cx.update(|_, cx| mode.select(3, cx));
        cx.run_until_parked();
        let mut colors = Vec::new();
        for (index, model) in Model::ALL.into_iter().enumerate() {
            cx.update(|_, cx| picker.select(index, cx));
            cx.run_until_parked();
            let bounds = cx.update(|_, cx| {
                let demo = page.read(cx);
                assert_eq!(demo.model, model);
                assert_eq!(demo.shader_error, None);
                assert_eq!(demo.parameter.is_some(), model.fixed().is_some());
                for field in &demo.fields {
                    let field = field.read(cx);
                    assert_eq!(field.hsv, model.initial());
                    assert_eq!(field.model.kind(), model.sdk().kind());
                    assert_eq!(field.model.cache_key_part(), model.sdk().cache_key_part());
                    assert_eq!(field.domain.is_circle(), model.is_wheel());
                    assert_eq!(field.domain.is_rect(), model.domain().is_rect());
                }
                demo.fields[2].read(cx).bounds
            });
            if model.is_wheel() {
                assert_eq!(bounds.size.width, bounds.size.height);
            }
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
            let color = cx.update(|_, cx| page.read(cx).hsv());
            assert_ne!(color, model.initial(), "{model:?} accepts pointer input");
            colors.push(color);
        }
        for (index, color) in colors.into_iter().enumerate() {
            cx.update(|_, cx| picker.select(index, cx));
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(page.read(cx).hsv(), color));
        }
    }

    #[test]
    fn fields_share_selection_across_renderer_changes_and_fallback() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            FieldDemo::new(crate::theme::default_look(), cx)
        });
        cx.run_until_parked();
        let (mode, saturation) = cx.update(|_, cx| {
            let demo = page.read(cx);
            assert_eq!(demo.fields[0].read(cx).renderer, ColorFieldRenderer::Vector);
            assert_eq!(demo.fields[1].read(cx).renderer, ColorFieldRenderer::RasterImage);
            assert_eq!(demo.shader_error, None);
            (demo.renderer.clone(), demo.parameter.clone().unwrap())
        });
        let bounds = cx.update(|_, cx| page.read(cx).fields[0].read(cx).bounds);
        let end = point(bounds.left() + bounds.size.width * 0.4, bounds.center().y);
        cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Default::default());
        cx.simulate_mouse_move(end, MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let demo = page.read(cx);
            assert!((demo.hsv().h - 144.).abs() < 8.);
            for field in &demo.fields {
                assert_eq!(field.read(cx).hsv, demo.hsv(), "all thumbs follow the drag before release");
            }
        });
        cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
        cx.run_until_parked();
        for index in 0..RENDERERS.len() {
            let before = cx.update(|_, cx| page.read(cx).hsv());
            cx.update(|_, cx| mode.select(index + 1, cx));
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(page.read(cx).fields[index].read(cx).hsv, before));
            let bounds = cx.update(|_, cx| page.read(cx).fields[index].read(cx).bounds);
            let u = 0.25 * (index + 1) as f32;
            cx.simulate_click(point(bounds.left() + bounds.size.width * u, bounds.center().y), Default::default());
            cx.run_until_parked();
            let hue = cx.update(|_, cx| page.read(cx).hsv().h);
            assert!((hue - 360. * u).abs() < 8.);
            let keystroke = Keystroke::parse("right").unwrap();
            cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            cx.simulate_event(KeyUpEvent { keystroke });
            cx.run_until_parked();
            cx.update(|_, cx| assert!((page.read(cx).hsv().h - hue - 3.6).abs() < 0.01));
        }
        cx.update(|_, cx| saturation.select(2, cx));
        cx.run_until_parked();
        page.update(cx, |demo, cx| {
            assert_eq!(demo.hsv().s, 0.5);
            assert_eq!(demo.fields[1].read(cx).hsv.s, 1., "hidden raster stays idle");
            let failing =
                FieldDemo::report_errors(Arc::new(|_, _, _, _| anyhow::bail!("test failure")), demo.model, cx);
            demo.fields[2].update(cx, |field, cx| field.set_background_painter(Some(failing), cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| mode.select(0, cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let demo = page.read(cx);
            assert_eq!(demo.shader_error.as_deref(), Some("test failure"));
            for field in &demo.fields {
                assert_eq!(field.read(cx).hsv, demo.hsv());
            }
        });
    }
}
