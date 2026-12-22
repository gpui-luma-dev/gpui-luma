//! Compare the SDK's hue/value field with the Lab's sRGB shader.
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
    pages: &[("Field", "Hue & Value Field")],
    warm: None,
    mount: |services, cx| Box::new(cx.new(|cx| FieldDemo::new(services.look.clone(), cx))),
};

const INITIAL: Hsv = Hsv { h: 212., s: 1., v: 0.82, a: 1. };
const SATURATION: [&str; 5] = ["0%", "25%", "50%", "75%", "100%"];
const RENDERERS: [&str; 3] = ["Vector", "Raster", "Shader"];

struct FieldDemo {
    look: Arc<Look>,
    fields: [Entity<ColorFieldState>; 3],
    hsv: Hsv,
    solo: Option<usize>,
    renderer: Choice,
    saturation: Choice,
    reset: Entity<Button>,
    shader_error: Option<String>,
}

impl FieldDemo {
    fn new(look: Arc<Look>, cx: &mut Context<Self>) -> Self {
        let [vector, raster, mut gpu] = RENDERERS.map(|name| {
            ColorFieldState::hue_value(format!("color-renderers-{name}"), INITIAL, 16.)
                .rounded(px(0.))
                .inside_field()
                .vector()
        });
        let shader = crate::color_demos::hue_value_painter();
        let shader_error = shader.as_ref().err().map(ToString::to_string);
        if let Ok(painter) = shader {
            gpu = gpu.background_painter(Self::report_errors(painter, cx));
        }
        let fields = [vector, raster.raster_image(), gpu].map(|state| {
            let field = cx.new(|_| state);
            cx.subscribe(&field, |this, _, event, cx| {
                if let ColorFieldEvent::ValueChanged(hsv) | ColorFieldEvent::Commit(hsv) = event {
                    this.select_color(*hsv, cx);
                }
            })
            .detach();
            field
        });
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
        // Discrete steps avoid regenerating the built-in CPU image on every slider tick.
        let saturation = Choice::new(
            "color-renderers-saturation",
            "Saturation",
            &look,
            labels(&SATURATION),
            4,
            cx,
            |this: &mut Self, index, cx| this.select_color(Hsv { s: index as f32 / 4., ..this.hsv }, cx),
        );
        let reset = radix::Button::new("color-renderers-reset")
            .look(&look)
            .outline()
            .lab_label("Reset")
            .on_activate(cx, |this: &mut Self, cx| {
                this.saturation.sync(labels(&SATURATION), 4, cx);
                this.select_color(INITIAL, cx);
            })
            .spawn(cx);
        Self { look, fields, hsv: INITIAL, solo: None, renderer, saturation, reset, shader_error }
    }

    fn report_errors(painter: ColorFieldBackgroundPainter, cx: &Context<Self>) -> ColorFieldBackgroundPainter {
        let page = cx.weak_entity();
        Arc::new(move |bounds, hsv, window, cx| {
            painter(bounds, hsv, window, cx).inspect_err(|error| {
                // The field draws vector on this frame. Remove the failed painter after paint.
                let page = page.clone();
                let message = error.to_string();
                cx.defer(move |cx| {
                    let _ = page.update(cx, |this, cx| {
                        this.shader_error = Some(message);
                        this.fields[2].update(cx, |field, cx| field.set_background_painter(None, cx));
                        cx.notify();
                    });
                });
            })
        })
    }

    fn select_color(&mut self, hsv: Hsv, cx: &mut Context<Self>) {
        if self.hsv != hsv {
            self.hsv = hsv;
            self.sync_visible(cx);
        }
    }

    fn sync_visible(&self, cx: &mut Context<Self>) {
        // Updating a hidden raster field can synchronously rebuild its image.
        for (index, field) in self.fields.iter().enumerate() {
            if self.solo.is_none_or(|i| i == index) && field.read(cx).hsv != self.hsv {
                field.update(cx, |field, cx| field.set_hsv(self.hsv, cx));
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
        let visual = div().w_full().h(px(240.)).child(self.fields[index].clone());
        ComparePane::new(title, visual).without_surface()
    }
}

impl Render for FieldDemo {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let hero = match self.solo {
            Some(index) => Hero::stage(self.pane(index)),
            None => Hero::compare_all((0..self.fields.len()).map(|index| self.pane(index))),
        };
        let rgb: gpui::Rgba = self.hsv.to_hsla_ext().into();
        let [r, g, b] = [rgb.r, rgb.g, rgb.b].map(|channel| (channel * 255.).round() as u8);
        LabScreen::new("color-renderers", self.look.clone())
            .crumb(APP.label, "Hue & Value Field")
            .title(APP.label)
            .lede("Drag in any field to compare the same color across renderers. Choose one renderer to see it at full width.")
            .hero(hero)
            .caption(format!("Hue {:.0}° · Saturation {:.0}% · Value {:.0}% · #{r:02X}{g:02X}{b:02X}",
                self.hsv.h, self.hsv.s * 100., self.hsv.v * 100.))
            .control(labeled_control(&self.look, self.renderer.clone().into_element()))
            .control(labeled_control(&self.look, self.saturation.clone().into_element()))
            .action(self.reset.clone())
            .notice(self.shader_error.as_ref().map(|error| format!("Shader unavailable. Using vector rendering. {error}")))
            .note("Hue increases from left to right. Value decreases from top to bottom. Changing saturation redraws the background.")
    }
}

impl MiniApp for FieldDemo {
    fn enter(&mut self, _: &'static str, _: &mut Context<Self>) {}
    fn leave(&mut self, _: &mut Context<Self>) {}
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, MouseButton, TestAppContext, point};
    use xgpui_luma_color::color_field::ColorFieldRenderer;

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
            (demo.renderer.clone(), demo.saturation.clone())
        });
        let bounds = cx.update(|_, cx| page.read(cx).fields[0].read(cx).bounds);
        let end = point(bounds.left() + bounds.size.width * 0.4, bounds.center().y);
        cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Default::default());
        cx.simulate_mouse_move(end, MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let demo = page.read(cx);
            assert!((demo.hsv.h - 144.).abs() < 8.);
            for field in &demo.fields {
                assert_eq!(field.read(cx).hsv, demo.hsv, "all thumbs follow the drag before release");
            }
        });
        cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
        cx.run_until_parked();
        for index in 0..RENDERERS.len() {
            let before = cx.update(|_, cx| page.read(cx).hsv);
            cx.update(|_, cx| mode.select(index + 1, cx));
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(page.read(cx).fields[index].read(cx).hsv, before));
            let bounds = cx.update(|_, cx| page.read(cx).fields[index].read(cx).bounds);
            let u = 0.25 * (index + 1) as f32;
            cx.simulate_click(point(bounds.left() + bounds.size.width * u, bounds.center().y), Default::default());
            cx.run_until_parked();
            let hue = cx.update(|_, cx| page.read(cx).hsv.h);
            assert!((hue - 360. * u).abs() < 8.);
            let keystroke = Keystroke::parse("right").unwrap();
            cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            cx.simulate_event(KeyUpEvent { keystroke });
            cx.run_until_parked();
            cx.update(|_, cx| assert!((page.read(cx).hsv.h - hue - 3.6).abs() < 0.01));
        }
        cx.update(|_, cx| saturation.select(2, cx));
        cx.run_until_parked();
        page.update(cx, |demo, cx| {
            assert_eq!(demo.hsv.s, 0.5);
            assert_eq!(demo.fields[1].read(cx).hsv.s, 1., "hidden raster stays idle");
            let failing = FieldDemo::report_errors(Arc::new(|_, _, _, _| anyhow::bail!("test failure")), cx);
            demo.fields[2].update(cx, |field, cx| field.set_background_painter(Some(failing), cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| mode.select(0, cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let demo = page.read(cx);
            assert_eq!(demo.shader_error.as_deref(), Some("test failure"));
            for field in &demo.fields {
                assert_eq!(field.read(cx).hsv, demo.hsv);
            }
        });
    }
}
