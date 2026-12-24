//! Lightweight startup page. Only a chosen example mounts its workspace.
use super::{REGISTRY, navigation};
use crate::{
    mini_app::{Definition, Group, MiniApp, Workspace},
    screen::{Hero, LabScreen, TextRole, text},
    theme::{ColorVizLookExt, TypographyExt},
};
use gpui::{Context, Div, Entity, EventEmitter, PathBuilder, Render, Window, canvas, div, hsla, point, prelude::*, px};
use std::sync::Arc;
use xgpui_luma::{controls::button::Button, prelude::HasPresenter, theme::LumaTextStyle};
use xgpui_luma_l10n::L10nExt;
use xgpui_luma_look_radix::{self as radix, Look};

pub(super) const APP: Definition = Definition {
    id: Workspace::new("introduction"),
    label: "XGPUI Lab",
    group: Group::Introduction,
    pages: &[("Introduction", "Introduction")],
    warm: None,
    mount: |services, cx| Box::new(cx.new(|cx| Introduction::new(services.look.clone(), cx))),
};

pub(super) struct RevealExtension(pub &'static str);

pub(super) struct Introduction {
    look: Arc<Look>,
    extensions: Vec<(&'static str, Entity<Button>)>,
}

impl EventEmitter<RevealExtension> for Introduction {}

impl Introduction {
    fn new(look: Arc<Look>, cx: &mut Context<Self>) -> Self {
        let extensions = REGISTRY
            .iter()
            .filter(|app| app.group == Group::Extension)
            .map(|app| {
                let label = app.label;
                let theme = look.clone();
                let button = radix::Button::new(format!("intro-{label}"))
                    .look(&look)
                    .content_only()
                    .compact()
                    .size(radix::ButtonSize::One)
                    .with_template_modifier(move |row, _| row.debug_selector(move || format!("intro-{label}")))
                    .content(move |face, _| {
                        // The sidebar translation also includes a long category prefix.
                        // Keep the crate ID visible at narrow widths and localize the accessible name.
                        let mut label =
                            TextRole::Name.apply(&theme, div()).text_color(theme.chrome().body_text).child(label);
                        if face.state.hovered || face.state.focused {
                            label = label.bg(theme.interaction_colors().hovered).rounded_sm();
                        }
                        label
                    })
                    .on_activate(cx, move |_, cx| cx.emit(RevealExtension(label)))
                    .spawn(cx);
                button.update(cx, |button, cx| button.set_aria_label(Some(crate::language::ui(label)), cx));
                (label, button)
            })
            .collect();
        Self { look, extensions }
    }

    fn prose(&self) -> LumaTextStyle {
        LumaTextStyle { weight: TextRole::Lede.style(&self.look).weight, ..TextRole::Name.style(&self.look) }
    }

    fn extension_guide(&self, cx: &gpui::App) -> Div {
        div().flex().flex_col().gap_4().pt_2().children(self.extensions.iter().map(|(label, button)| {
            let description = cx.tr(&format!("lab-intro-{label}"));
            div()
                .flex()
                .flex_wrap()
                .gap_x_4()
                .gap_y_1()
                .items_start()
                .child(div().w_40().flex().child(button.clone()))
                .child(
                    TextRole::Caption
                        .apply(&self.look, div())
                        .typography_style(self.prose())
                        .flex_grow(1.)
                        .flex_basis(gpui::rems(22.))
                        .min_w_0()
                        .child(description),
                )
        }))
    }

    fn section(&self, title: &'static str, description: gpui::SharedString) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .child(text(&self.look, TextRole::Section, title))
            .child(text(&self.look, TextRole::Lede, description).typography_style(self.prose()))
    }
}

// A spectrum of curves drawn with GPUI paths. No renderer or image assets
// need to be initialized before the first page appears.
fn spectrum() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            use std::f32::consts::TAU;
            for line in 0..64 {
                let t = line as f32 / 63.;
                let mut path = PathBuilder::stroke(px(1.55));
                for sample in 0..=144 {
                    let x = sample as f32 / 144.;
                    let phase = TAU * (x * 1.15 + t * 0.38);
                    let y = 0.5 + 0.30 * phase.sin() + 0.12 * (TAU * (x * 1.9 - t * 0.42)).sin();
                    let p = bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
                    if sample == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, hsla((0.48 + 0.6 * t).fract(), 0.86, 0.61, 0.84));
                }
            }
        },
    )
    .w_full()
    .h(px(196.))
}

impl Render for Introduction {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        LabScreen::new("lab-intro", self.look.clone())
            .title("XGPUI Lab")
            .prose_style(self.prose())
            .lede(cx.tr("lab-intro-lede"))
            .hero(Hero::full(spectrum()))
            .section(self.section(navigation::EXPLORER, cx.tr("lab-intro-explorer")).child(self.extension_guide(cx)))
            .section(self.section(navigation::DEMOS, cx.tr("lab-intro-demos")))
            .section(self.section("Benchmarks", cx.tr("lab-intro-benchmarks")))
            .note(cx.tr("lab-intro-navigation"))
    }
}

impl MiniApp for Introduction {
    fn enter(&mut self, _: &'static str, _: &mut Context<Self>) {}
    fn leave(&mut self, _: &mut Context<Self>) {}
}
