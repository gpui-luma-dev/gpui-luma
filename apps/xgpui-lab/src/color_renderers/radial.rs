//! The SDK owns hit testing, keyboard steps, mirrored value maps and focus.
mod paint;
use super::*;
use gpui::{App, Focusable};
use slider::{SliderControl, SliderEvent};
use xgpui_luma_color::{
    color_arc::{ColorArcBuilder, ColorArcRenderer},
    color_ring::{ColorRingBuilder, ColorRingRenderer},
};

const THUMB: f32 = 22.;
const WIDTH: f32 = 30.;
const HUE: f32 = 210.;
const START: f32 = 225.;
const SWEEP: f32 = 270.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    HueRing,
    SaturationRing,
    LightnessRing,
    HueArc,
    SaturationArc,
    LightnessArc,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::HueRing,
        Self::SaturationRing,
        Self::LightnessRing,
        Self::HueArc,
        Self::SaturationArc,
        Self::LightnessArc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::HueRing => "Hue Ring",
            Self::SaturationRing => "Saturation Ring",
            Self::LightnessRing => "Lightness Ring",
            Self::HueArc => "Hue Arc",
            Self::SaturationArc => "Saturation Arc",
            Self::LightnessArc => "Lightness Arc",
        }
    }

    pub fn thumb_point(self, side: f32, t: f32) -> (f32, f32) {
        let angle = match self {
            Self::HueRing | Self::SaturationRing | Self::LightnessRing => t * std::f32::consts::TAU,
            _ => (START + t * SWEEP).to_radians(),
        };
        let radius = (side - WIDTH) / 2.;
        (radius * angle.sin(), -radius * angle.cos())
    }

    fn initial(self) -> f32 {
        match self {
            Self::HueRing | Self::HueArc => HUE / 360.,
            Self::SaturationRing | Self::LightnessRing => 0.75,
            Self::SaturationArc | Self::LightnessArc => 0.5,
        }
    }

    fn value(self, position: f32) -> f32 {
        match self {
            Self::HueRing | Self::HueArc => position * 360.,
            Self::SaturationRing => 1. - (2. * position - 1.).abs(),
            Self::LightnessRing => (2. * position - 1.).abs(),
            Self::SaturationArc | Self::LightnessArc => position,
        }
    }

    fn format(self, value: f32) -> String {
        match self {
            Self::HueRing | Self::HueArc => format!("{value:.0}°"),
            _ => format!("{:.1}%", value * 100.),
        }
    }

    fn color(self, position: f32) -> gpui::Hsla {
        let value = self.value(position);
        match self {
            Self::HueRing | Self::HueArc => gpui::hsla(position, 1., 0.5, 1.),
            Self::SaturationRing | Self::SaturationArc => Hsv { h: HUE, s: value, v: 1., a: 1. }.to_hsla_ext(),
            Self::LightnessRing | Self::LightnessArc => gpui::hsla(HUE / 360., 1., value, 1.),
        }
    }
}

pub(super) struct Dial {
    pub slider: Entity<SliderControl>,
    track: Arc<paint::Track>,
    pub visual: Visual,
}

impl Dial {
    pub fn new(kind: Kind, renderer: usize, space: Space, side: f32, cx: &mut App) -> Self {
        let track = Arc::new(paint::Track::new(kind, renderer, space, cx));
        let id = format!("color-radial-{}", RENDERERS[renderer]);
        let native = renderer == 0 && space == Space::Srgb;
        let slider = match kind {
            Kind::HueRing | Kind::SaturationRing | Kind::LightnessRing => {
                let builder = match kind {
                    Kind::HueRing => ColorRingBuilder::hue_with_renderer(id, HUE, 1., 0.5, ColorRingRenderer::Vector),
                    Kind::SaturationRing => {
                        ColorRingBuilder::saturation_with_renderer(id, 0.5, HUE, 1., ColorRingRenderer::Vector)
                    }
                    _ => ColorRingBuilder::lightness_with_renderer(id, 0.5, HUE, 1., ColorRingRenderer::Vector),
                }
                .dial_size(side)
                .ring_thickness(WIDTH)
                .thumb_size(THUMB)
                .aria_label(crate::language::ui(RENDERERS[renderer]))
                .value_text(move |v| kind.format(v));
                if !native {
                    builder.domain_renderer().set_delegate(track.clone());
                }
                builder.spawn(cx)
            }
            Kind::HueArc | Kind::SaturationArc | Kind::LightnessArc => {
                let builder = match kind {
                    Kind::HueArc => ColorArcBuilder::hue_with_renderer(id, HUE, 1., 0.5, ColorArcRenderer::Vector),
                    Kind::SaturationArc => {
                        ColorArcBuilder::saturation_with_renderer(id, 0.5, HUE, 1., ColorArcRenderer::Vector)
                    }
                    _ => ColorArcBuilder::lightness_with_renderer(id, 0.5, HUE, 1., ColorArcRenderer::Vector),
                }
                .dial_size(side)
                .arc_thickness(WIDTH)
                .thumb_size(THUMB)
                .start_degrees(START)
                .sweep_degrees(SWEEP)
                .end_radius(WIDTH / 2.)
                .border_color(gpui::hsla(0., 0., 0.5, 1.))
                .aria_label(crate::language::ui(RENDERERS[renderer]))
                .value_text(move |v| kind.format(v));
                if !native {
                    builder.domain_renderer().set_delegate(track.clone());
                }
                builder.spawn(cx)
            }
        };
        // Peer thumbs and benchmark drags must use the current position on this frame.
        slider.update(cx, |s, cx| s.set_motion_enabled(false, cx));
        let cleanup = track.clone();
        cx.observe_release(&slider, move |_, cx| cleanup.release(cx)).detach();
        let view = slider.clone().into();
        let visual = if renderer == COMBINED {
            let source = slider.clone();
            let track = track.clone();
            Visual::Combined(
                view,
                Rc::new(move |bounds, window, cx| {
                    let slider = source.read(cx);
                    let focused = slider.focus_handle(cx).is_focused(window);
                    track.combined(bounds, slider.thumbs()[0].position, focused, window);
                }),
            )
        } else {
            Visual::Sdk(view)
        };
        Self { slider, track, visual }
    }

    pub fn error(&self) -> Option<&String> {
        self.track.error.get()
    }

    pub fn set(&self, position: f32, cx: &mut App) {
        self.slider.update(cx, |s, cx| s.set_thumb_position(s.primary_thumb_id(), position, cx));
    }
}

pub(super) struct Radial {
    pub kind: Kind,
    pub picker: Choice,
    positions: [f32; Kind::ALL.len()],
    pub dials: [Dial; COUNT],
}

impl Radial {
    pub fn new(look: &Look, space: Space, solo: Option<usize>, cx: &mut Context<FieldDemo>) -> Self {
        let kind = Kind::HueRing;
        let picker = Choice::new(
            "color-radial-model",
            "Model",
            look,
            labels(&Kind::ALL.map(Kind::label)),
            0,
            cx,
            |page: &mut FieldDemo, i, cx| {
                if let Some(radial) = &mut page.radial {
                    radial.kind = Kind::ALL[i];
                    radial.refresh(page.space, page.solo, cx);
                }
            },
        );
        let dials = Self::mount(kind, space, solo, cx);
        Self { kind, picker, positions: Kind::ALL.map(Kind::initial), dials }
    }

    pub fn side(solo: Option<usize>) -> f32 {
        if solo.is_some() { 360. } else { 240. }
    }

    fn mount(kind: Kind, space: Space, solo: Option<usize>, cx: &mut Context<FieldDemo>) -> [Dial; COUNT] {
        std::array::from_fn(|index| {
            let dial = Dial::new(kind, index, space, Self::side(solo), cx);
            cx.subscribe(&dial.slider, move |page, source, event, cx| {
                if matches!(event, SliderEvent::ValueChanged { .. } | SliderEvent::Commit { .. })
                    && let Some(radial) = &mut page.radial
                    && radial.dials[index].slider == source
                {
                    radial.select(source.read(cx).thumbs()[0].position, cx);
                }
            })
            .detach();
            dial
        })
    }

    pub fn refresh(&mut self, space: Space, solo: Option<usize>, cx: &mut Context<FieldDemo>) {
        self.dials = Self::mount(self.kind, space, solo, cx);
        self.select(self.positions[self.kind as usize], cx);
    }

    pub fn select(&mut self, position: f32, cx: &mut Context<FieldDemo>) {
        self.positions[self.kind as usize] = position;
        for dial in &self.dials {
            dial.set(position, cx);
        }
        cx.notify();
    }

    pub fn reset(&mut self, cx: &mut Context<FieldDemo>) {
        self.select(self.kind.initial(), cx);
    }

    pub fn caption(&self, space: Space) -> String {
        let kind = self.kind;
        let t = self.positions[kind as usize];
        let value = kind.format(kind.value(t));
        let rgb = kind.color(t).to_rgb();
        let color = match space {
            Space::P3 => format!("color(display-p3 {:.3} {:.3} {:.3})", rgb.r, rgb.g, rgb.b),
            Space::Srgb => {
                let [r, g, b] = [rgb.r, rgb.g, rgb.b].map(|v| (v * 255.).round() as u8);
                format!("sRGB #{r:02X}{g:02X}{b:02X}")
            }
        };
        format!("{} · {value} · {color}", kind.label())
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point};

    #[test]
    fn pointer_and_model_changes_preserve_mirrored_positions_across_renderers_and_spaces() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|window, cx| {
            window.activate_window();
            let mut page = FieldDemo::new(crate::theme::default_look(), cx);
            page.enter("Radial", cx);
            page
        });
        cx.run_until_parked();
        let (picker, space, mode, reset) = cx.update(|_, cx| {
            let demo = page.read(cx);
            (
                demo.active_radial().unwrap().picker.clone(),
                demo.space_picker.clone(),
                demo.renderer.clone(),
                demo.reset.clone(),
            )
        });
        let thumb = cx.debug_bounds("color-radial-Vector-thumb").unwrap();
        let center = thumb.center();
        // The initial 210° hue is down and left. Click the rightmost point.
        let radius = (Radial::side(None) - WIDTH) / 2.;
        cx.simulate_click(
            point(center.x + px(1.5 * radius), center.y - px(radius * 30_f32.to_radians().cos())),
            Default::default(),
        );
        cx.run_until_parked();
        cx.update(|_, cx| {
            let r = page.read(cx).active_radial().unwrap();
            for dial in &r.dials {
                assert!((dial.slider.read(cx).value() - 90.).abs() < 2.);
            }
        });
        let start = cx.debug_bounds("color-radial-Shader + Thumb-thumb").unwrap().center();
        let end = point(start.x - px(radius), start.y + px(radius));
        cx.simulate_mouse_down(start, gpui::MouseButton::Left, Default::default());
        cx.simulate_mouse_move(
            point(start.x - px(30.), start.y + px(75.)),
            gpui::MouseButton::Left,
            Default::default(),
        );
        cx.simulate_mouse_move(end, gpui::MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            for dial in &page.read(cx).active_radial().unwrap().dials {
                assert!((dial.slider.read(cx).value() - 180.).abs() < 2., "thumb follows a live drag");
            }
        });
        cx.simulate_mouse_up(end, gpui::MouseButton::Left, Default::default());
        cx.run_until_parked();
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            cx.update(|_, cx| picker.select(i, cx));
            cx.run_until_parked();
            let source = cx.update(|_, cx| page.read(cx).active_radial().unwrap().dials[i % COUNT].slider.clone());
            source.update(cx, |s, cx| crate::lab_controls::move_thumb(s, 0.2, cx));
            cx.run_until_parked();
            cx.update(|_, cx| {
                let r = page.read(cx).active_radial().unwrap();
                assert_eq!(r.kind, kind);
                for dial in &r.dials {
                    assert_eq!(dial.error(), None);
                    let slider = dial.slider.read(cx);
                    assert_eq!(slider.thumbs()[0].position, 0.2);
                    assert!((slider.value() - kind.value(0.2)).abs() < 0.01, "{kind:?}");
                }
            });
        }
        cx.update(|_, cx| mode.select(COMBINED + 1, cx));
        cx.run_until_parked();
        cx.update(|_, cx| space.select(1, cx));
        cx.run_until_parked();
        cx.update(|_, cx| picker.select(Kind::SaturationRing as usize, cx));
        cx.run_until_parked();
        cx.update(|_, cx| mode.select(0, cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let demo = page.read(cx);
            assert_eq!(demo.presentation(cx), Presentation::WIDE_GAMUT);
            for dial in &demo.active_radial().unwrap().dials {
                assert_eq!(dial.error(), None);
                assert_eq!(dial.slider.read(cx).thumbs()[0].position, 0.2);
            }
        });
        reset.update(cx, |_, cx| cx.emit(xgpui_luma::controls::button::ButtonEvent::Activate));
        cx.run_until_parked();
        page.update(cx, |demo, cx| {
            for dial in &demo.active_radial().unwrap().dials {
                assert_eq!(dial.slider.read(cx).thumbs()[0].position, 0.75);
            }
            demo.enter("Field", cx);
            assert!(demo.active_radial().is_none());
        });
    }
}
