//! The Darkroom studio: its own window, after the "pro darkroom" wireframes. A header names the studio
//! and switches between three layout concepts; the workspace below shows the selected one on a
//! blueprint grid: 01 (`spatial`), 02 (`vector`) and 03 (`graph`).
//!
//! It shares photolab's engine and viewport, and none of its shell: no rail, sidebar or title bar. Its
//! look and local controls are in `chrome`.
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, IntoElement, Render, WeakEntity, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, size,
};
use xgpui_luma::controls::button::Button;
use xgpui_luma::controls::radio_group::{self, RadioGroup, RadioGroupItem};
use xgpui_luma::controls::toggle::Toggle;
use xgpui_luma::focus::LumaFocusScopeExt;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma_look_radix::{self as radix, Badge, BadgeVariant, ButtonSize, Look, Tone};
use xgpui_shell::{ShellApp, ShellColors, ShellDragRegion, ShellOptions, ShellWindowTitle};

use crate::viewport::Viewport;

mod chrome;
mod graph;
mod scrubber;
mod spatial;
mod targets;
mod vector;

pub(crate) use chrome::darkroom_look;
use chrome::{MONO, Palette, SANS, blueprint_grid, dot_toggle, numbered_item, tag};
use graph::NodeGraphView;
use spatial::SpatialView;
use vector::VectorView;

const WINDOW_TITLE: &str = "Darkroom";

/// The three layout concepts of the wireframes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Concept {
    SpatialCanvas,
    Vector,
    NodeGraph,
}

impl Concept {
    const ALL: [Concept; 3] = [Self::SpatialCanvas, Self::Vector, Self::NodeGraph];

    fn id(self) -> &'static str {
        match self {
            Self::SpatialCanvas => "spatial-canvas",
            Self::Vector => "vector",
            Self::NodeGraph => "node-graph",
        }
    }

    /// The switcher numbers the concepts in this order.
    fn label(self) -> &'static str {
        match self {
            Self::SpatialCanvas => "Spatial Canvas & HUD",
            Self::Vector => "2D Vector & Scrubbers",
            Self::NodeGraph => "Node Graph & Stack",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|concept| concept.id() == id)
    }
}

/// Open the studio window, and the file if one is given.
pub(crate) fn open(cx: &mut App, path: Option<std::path::PathBuf>) -> anyhow::Result<Entity<DarkroomStudio>> {
    let bounds = Bounds::centered(None, size(px(1400.0), px(900.0)), cx);
    let look = darkroom_look();
    let palette = Palette::new(&look);
    let colors = ShellColors {
        header: shell_rgb(palette.void),
        text: shell_rgb(palette.text),
        border: shell_rgb(palette.hairline),
        hover: shell_rgb(palette.surface),
    };
    let mut content = None;
    cx.open_shell_window_with_titlebar(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            #[cfg(target_os = "macos")]
            window_background: gpui::WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(900.0), px(560.0))),
            ..Default::default()
        },
        ShellOptions { titlebar_background: Some(colors.header), colors: Some(colors), ..Default::default() },
        |window, cx| {
            window.set_shell_title(WINDOW_TITLE);
            let studio = cx.new(|cx| DarkroomStudio::new(look.clone(), window, cx));
            content = Some(studio.clone());
            let header = cx.new(|cx| DarkroomHeader::new(&look, &studio, cx));
            (header, studio)
        },
    )?;
    let studio = content.ok_or_else(|| anyhow::anyhow!("the shell did not build the Darkroom"))?;
    if let Some(path) = path {
        studio.update(cx, |studio, cx| studio.viewport.update(cx, |viewport, cx| viewport.open_path(path, cx)));
    }
    cx.activate(true);
    Ok(studio)
}

/// The workspace under the header: the selected concept on the blueprint grid.
pub(crate) struct DarkroomStudio {
    look: Arc<Look>,
    focus_scope: FocusHandle,
    viewport: Entity<Viewport>,
    vector: Entity<VectorView>,
    spatial: Entity<SpatialView>,
    graph: Entity<NodeGraphView>,
    concept: Concept,
    blueprint: bool,
}

impl DarkroomStudio {
    pub fn new(look: Arc<Look>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_scope = cx.focus_handle();
        window.focus(&focus_scope, cx);
        let _ = window.set_color_mode(gpui::WindowColorMode::WideGamutSdr);
        let viewport = cx.new(|_| Viewport::new(look.clone()));
        let vector = cx.new(|cx| VectorView::new(&look, viewport.clone(), cx));
        let spatial = cx.new(|cx| SpatialView::new(&look, viewport.clone(), cx));
        let graph = cx.new(|cx| NodeGraphView::new(&look, viewport.clone(), cx));
        Self { look, focus_scope, viewport, vector, spatial, graph, concept: Concept::Vector, blueprint: false }
    }

    fn select(&mut self, concept: Concept, cx: &mut Context<Self>) {
        self.concept = concept;
        // The spatial canvas's legend runs along the bottom, where the viewport puts its status.
        let status = concept != Concept::SpatialCanvas;
        self.viewport.update(cx, |viewport, cx| viewport.set_show_status(status, cx));
        cx.notify();
    }

    fn set_blueprint(&mut self, blueprint: bool, cx: &mut Context<Self>) {
        self.blueprint = blueprint;
        self.vector.update(cx, |vector, cx| vector.set_blueprint(blueprint, cx));
        self.spatial.update(cx, |spatial, cx| spatial.set_blueprint(blueprint, cx));
        self.graph.update(cx, |graph, cx| graph.set_blueprint(blueprint, cx));
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.viewport.update(cx, |viewport, cx| viewport.reset_adjustments(cx));
    }

    fn open_file(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open raw photo".into()),
        });
        let viewport = self.viewport.downgrade();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = viewport.update(cx, |viewport, cx| viewport.open_path(path, cx));
            }
        })
        .detach();
    }
}

impl Render for DarkroomStudio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(&self.look);
        let content = match self.concept {
            Concept::Vector => self.vector.clone().into_any_element(),
            Concept::SpatialCanvas => self.spatial.clone().into_any_element(),
            Concept::NodeGraph => self.graph.clone().into_any_element(),
        };
        div()
            .luma_focus_scope(&self.focus_scope)
            .on_action(cx.listener(|this, _: &crate::Open, _, cx| this.open_file(cx)))
            .on_action(cx.listener(|this, _: &crate::ToggleOriginal, _, cx| {
                this.viewport.update(cx, |viewport, cx| viewport.toggle_original(cx));
            }))
            // Holding M shows the chosen colour target's mask.
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if is_mask_key(&event.keystroke) {
                    this.vector.update(cx, |vector, cx| vector.hold_overlay(true, cx));
                }
                // Esc puts back the spatial canvas's edited value or closes its pie; Return keeps the value.
                if this.concept == Concept::SpatialCanvas && !event.keystroke.modifiers.modified() {
                    match event.keystroke.key.as_str() {
                        "escape" => this.spatial.update(cx, |spatial, cx| spatial.escape(cx)),
                        "enter" => this.spatial.update(cx, |spatial, cx| spatial.keep(cx)),
                        _ => {}
                    }
                }
            }))
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                if is_mask_key(&event.keystroke) {
                    this.vector.update(cx, |vector, cx| vector.hold_overlay(false, cx));
                }
            }))
            .size_full()
            .relative()
            .bg(palette.void)
            .font_family(MONO)
            .text_color(palette.text)
            .child(blueprint_grid(gpui::white().opacity(0.025), palette.accent.opacity(0.05)))
            .child(div().relative().size_full().child(content))
    }
}

/// M, unmodified: held, it shows the chosen colour target's mask.
fn is_mask_key(keystroke: &gpui::Keystroke) -> bool {
    keystroke.key == "m" && !keystroke.modifiers.modified()
}

/// The title bar: the studio's name, the concept switcher, and the reset and blueprint controls.
pub(crate) struct DarkroomHeader {
    look: Arc<Look>,
    focus_scope: FocusHandle,
    switcher: RadioGroup<RadioGroupItem>,
    reset: Entity<Button>,
    blueprint: Toggle,
    #[cfg(target_os = "macos")]
    native_synced: bool,
}

impl DarkroomHeader {
    fn new(look: &Arc<Look>, studio: &Entity<DarkroomStudio>, cx: &mut Context<Self>) -> Self {
        let target: WeakEntity<DarkroomStudio> = studio.downgrade();
        let switcher = radio_group::horizontal("photolab-darkroom-concepts")
            .single_required()
            .selection_follows_active(true)
            .items(Concept::ALL.map(|concept| RadioGroupItem::new(concept.id()).label(concept.label())))
            .selected(Concept::Vector.id())
            .template(radix::segmented_radio_template(look))
            .item_template(numbered_item(Palette::new(look)))
            .on_selection_changed(cx, {
                let target = target.clone();
                move |_: &mut Self, id, cx| {
                    if let Some(concept) = id.as_deref().and_then(Concept::from_id) {
                        let _ = target.update(cx, |studio, cx| studio.select(concept, cx));
                    }
                }
            })
            .spawn(cx);
        let reset = radix::Button::new("photolab-darkroom-reset")
            .look(look)
            .outline()
            .gray()
            .size(ButtonSize::One)
            .label("RESET RAW")
            .on_activate(cx, {
                let target = target.clone();
                move |_: &mut Self, cx| {
                    let _ = target.update(cx, |studio, cx| studio.reset(cx));
                }
            })
            .spawn(cx);
        let palette = Palette::new(look);
        let blueprint = dot_toggle(
            "photolab-darkroom-blueprint",
            look,
            ("Blueprint Specs", palette.accent),
            ("Blueprint Specs", palette.dim),
        )
        .on_value_changed(cx, move |_: &mut Self, on, cx| {
            let _ = target.update(cx, |studio, cx| studio.set_blueprint(on, cx));
        })
        .spawn(cx);
        Self {
            look: look.clone(),
            focus_scope: cx.focus_handle(),
            switcher,
            reset,
            blueprint,
            #[cfg(target_os = "macos")]
            native_synced: false,
        }
    }
}

impl Render for DarkroomHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        if !cx.is_test() && !self.native_synced {
            self.native_synced = true;
            // The traffic lights follow the window's appearance; the Darkroom is always dark.
            window.defer(cx, |window, _| {
                if let Err(error) = crate::native_appearance::sync(window, xgpui_luma::theme::ThemeMode::Dark) {
                    log::warn!("could not synchronize the Darkroom's native appearance: {error:#}");
                }
                window.refresh();
            });
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (window, cx);
        let palette = Palette::new(&self.look);
        let brand = div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(8.0))
            .child(tag(Badge::new(&self.look, "UI").variant(BadgeVariant::Surface)).font_weight(gpui::FontWeight::BOLD))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_family(SANS)
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(palette.text)
                    .child("DARKROOM ARCH // WIREFRAME STUDIO"),
            )
            .child(tag(Badge::new(&self.look, "v2.6 DESKTOP").variant(BadgeVariant::Surface).tone(Tone::Gray)));
        div()
            .luma_focus_scope(&self.focus_scope)
            .debug_selector(|| "photolab-darkroom-header".into())
            .size_full()
            .flex()
            .items_center()
            .bg(palette.void)
            .font_family(MONO)
            .child(div().flex_1().min_w_0().h_full().child(ShellDragRegion::new("photolab-darkroom-brand", brand)))
            .child(
                div()
                    .debug_selector(|| "photolab-darkroom-concepts".into())
                    .flex_none()
                    .child(self.switcher.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(ShellDragRegion::new("photolab-darkroom-header-drag", div().size_full()))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .pr(px(10.0))
                            .child(self.reset.clone())
                            .child(self.blueprint.clone()),
                    ),
            )
    }
}

/// The shell API accepts opaque sRGB 0xRRGGBB values.
fn shell_rgb(color: gpui::Hsla) -> u32 {
    let color = color.to_rgb();
    ((color.r * 255.).round() as u32) << 16 | ((color.g * 255.).round() as u32) << 8 | (color.b * 255.).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    #[test]
    fn the_studio_opens_on_the_vector_concept_and_the_switcher_changes_it() {
        let app = TestAppContext::single();
        let studio = app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            open(cx, None).unwrap()
        });
        let window = app.windows()[0];
        let mut cx = VisualTestContext::from_window(window, &app);
        cx.run_until_parked();
        assert!(cx.debug_bounds("photolab-darkroom-header").is_some(), "the studio draws its own header");
        assert!(cx.debug_bounds("photolab-darkroom-concepts").is_some());
        assert!(cx.debug_bounds("photolab-darkroom-inspector").is_some(), "02 is the first concept shown");
        assert!(cx.debug_bounds("photolab-rail-bounds").is_none(), "none of photolab's shell");
        for concept in [Concept::NodeGraph, Concept::SpatialCanvas, Concept::Vector] {
            studio.update(&mut cx, |studio, cx| studio.select(concept, cx));
            cx.run_until_parked();
            assert_eq!(cx.debug_bounds("photolab-darkroom-inspector").is_some(), concept == Concept::Vector);
            assert_eq!(cx.debug_bounds("photolab-darkroom-pill").is_some(), concept == Concept::SpatialCanvas);
            assert_eq!(cx.debug_bounds("photolab-darkroom-graph").is_some(), concept == Concept::NodeGraph);
            // The viewport's status gives way to the spatial canvas's legend.
            assert_eq!(cx.debug_bounds("photolab-color-status").is_some(), concept != Concept::SpatialCanvas);
        }
    }

    #[test]
    fn the_chosen_target_is_outlined_and_m_or_the_toggle_adds_its_x_ray() {
        let app = TestAppContext::single();
        let studio = app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            open(cx, None).unwrap()
        });
        let window = app.windows()[0];
        let mut cx = VisualTestContext::from_window(window, &app);
        cx.simulate_resize(gpui::size(px(1400.0), px(1000.0)));
        let (viewport, vector) = studio.read_with(&cx, |studio, _| (studio.viewport.clone(), studio.vector.clone()));
        viewport.update(&mut cx, |viewport, cx| {
            viewport.pretend_image([600, 400]);
            let mut adjust = viewport.adjustments();
            adjust.targets[0] = Some(crate::engine::mask::ColorTarget::new(30.0));
            viewport.set_adjustments(adjust, cx);
        });
        cx.run_until_parked();
        let chip = cx.debug_bounds("photolab-darkroom-chip-target-0").expect("its chip").center();
        cx.simulate_click(chip, gpui::Modifiers::default());
        cx.run_until_parked();
        let overlay = |cx: &mut VisualTestContext| viewport.read_with(cx, |viewport, _| viewport.overlay());
        assert_eq!(vector.read_with(&cx, |vector, _| vector.selected()), Some(0));
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("m").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        let outline = |xray| Some(crate::engine::gpu::Overlay { slot: 0, xray });
        assert_eq!(overlay(&mut cx), outline(true), "held M shows the X-ray");
        cx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("m").unwrap() });
        assert_eq!(overlay(&mut cx), outline(false), "and the outline stays");
        let toggle = cx.debug_bounds("photolab-darkroom-overlay").expect("the overlay toggle").center();
        cx.simulate_click(toggle, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(overlay(&mut cx), outline(true), "the toggle shows it");
    }
}
