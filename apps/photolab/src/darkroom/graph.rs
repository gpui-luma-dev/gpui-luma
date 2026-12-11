//! Concept 03, "Node graph & stack": the preview on top with a before/after wipe and a floating card
//! for the selected node's controls, and the processing pipeline below as a graph of node cards.
//!
//! A skeleton: the nodes, wire and wipe hold the mockup's positions, the selected node is fixed (Tone
//! Curve), the values follow the viewport, and the buttons do nothing yet. Both sides of the wipe
//! show the edit; the left is not the original yet.
use std::sync::Arc;

use gpui::{
    Bounds, Context, Div, Entity, Hsla, IntoElement, PathBuilder, Pixels, Render, Subscription, Window, canvas, div,
    point, prelude::*, px, relative, rgb,
};
use xgpui_luma::controls::button::Button;
use xgpui_luma::prelude::HasPresenter;
use xgpui_luma_look_radix::{self as radix, ButtonSize, Look, ScaleFamily};

use super::vector::{MONO, Palette, SANS, outlined, photo_frame};
use crate::engine::adjust::Adjustments;
use crate::viewport::Viewport;

/// The share of the height the preview takes; the graph has the rest.
const PREVIEW_SHARE: f32 = 0.58;
/// A node card's width, and the height of its port row from its top.
const NODE_WIDTH: f32 = 144.0;
const PORT_Y: f32 = 24.0;
const PORT: f32 = 10.0;
/// Where the wipe starts, as a fraction of the preview's width.
const WIPE: f32 = 0.5;
/// The node the floating card shows.
const SELECTED: usize = 1;

/// One parameter a node shows: its label, and its value as the node reads it from the adjustments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeParam {
    Gain,
    Contrast,
    MicroContrast,
    Kelvin,
    Chroma,
    OpticVignette,
}

impl NodeParam {
    fn label(self) -> &'static str {
        match self {
            Self::Gain => "Gain EV",
            Self::Contrast => "Contrast",
            Self::MicroContrast => "Micro-Cont",
            Self::Kelvin => "Kelvin",
            Self::Chroma => "Chroma",
            Self::OpticVignette => "Optic Vig",
        }
    }

    /// The value as the node shows it; `None` where the engine has no such adjustment yet.
    pub(crate) fn display(self, adjust: &Adjustments) -> Option<String> {
        match self {
            Self::Gain => Some(format!("{:.2}", adjust.exposure)),
            Self::Contrast => Some(format!("{:.0}", adjust.contrast * 100.0)),
            Self::MicroContrast => Some(format!("{:.0}", adjust.clarity * 100.0)),
            Self::Kelvin => Some(format!("{:.0}", adjust.temperature)),
            Self::Chroma => Some(format!("{:.0}", adjust.saturation * 100.0)),
            Self::OpticVignette => None,
        }
    }

    fn value(self, adjust: &Adjustments) -> String {
        self.display(adjust).unwrap_or_else(|| "—".into())
    }
}

/// A node of the pipeline: its title, dot color, place in the graph and parameters.
pub(crate) struct Node {
    title: &'static str,
    color: u32,
    at: (f32, f32),
    params: &'static [NodeParam],
}

/// The starting pipeline, in order, at the mockup's positions.
pub(crate) const PIPELINE: [Node; 4] = [
    Node { title: "RAW Input", color: 0x71717a, at: (45.0, 110.0), params: &[NodeParam::Gain] },
    Node {
        title: "Tone Curve",
        color: 0x38bdf8,
        at: (255.0, 75.0),
        params: &[NodeParam::Contrast, NodeParam::MicroContrast],
    },
    Node {
        title: "Color Vector",
        color: 0xf59e0b,
        at: (475.0, 125.0),
        params: &[NodeParam::Kelvin, NodeParam::Chroma],
    },
    Node { title: "Display Out", color: 0x10b981, at: (695.0, 105.0), params: &[NodeParam::OpticVignette] },
];

/// The nodes on offer: a label and its color.
const ADDABLE: [(&str, &str, u32); 3] = [
    ("photolab-darkroom-add-halation", "+ Halation", 0xf59e0b),
    ("photolab-darkroom-add-dehaze", "+ Dehaze", 0x38bdf8),
    ("photolab-darkroom-add-vignette", "+ Vignette", 0xc084fc),
];

/// The wire between two nodes, from the output port of `from` to the input port of `to`: a cubic
/// that leaves and enters horizontally. Returns the start, both controls and the end.
pub(crate) fn wire(from: (f32, f32), to: (f32, f32)) -> [(f32, f32); 4] {
    let start = (from.0 + NODE_WIDTH, from.1 + PORT_Y);
    let end = (to.0, to.1 + PORT_Y);
    let reach = (end.0 - start.0).abs().max(40.0 / 0.45) * 0.45;
    [start, (start.0 + reach, start.1), (end.0 - reach, end.1), end]
}

pub(crate) struct NodeGraphView {
    look: Arc<Look>,
    viewport: Entity<Viewport>,
    blueprint: bool,
    bypass: Entity<Button>,
    add: [Entity<Button>; 3],
    _observe: Subscription,
}

impl NodeGraphView {
    pub fn new(look: &Arc<Look>, viewport: Entity<Viewport>, cx: &mut Context<Self>) -> Self {
        let bypass = radix::Button::new("photolab-darkroom-bypass")
            .look(look)
            .soft()
            .size(ButtonSize::One)
            .label("ACTIVE")
            .spawn(cx);
        let add = ADDABLE.map(|(id, label, color)| {
            radix::Button::new(id)
                .look(look)
                .outline()
                .gray()
                .size(ButtonSize::One)
                .content(move |_, _| div().text_color(rgb(color)).child(label))
                .spawn(cx)
        });
        Self {
            look: look.clone(),
            blueprint: false,
            bypass,
            add,
            _observe: cx.observe(&viewport, |_, _, cx| cx.notify()),
            viewport,
        }
    }

    pub fn set_blueprint(&mut self, blueprint: bool, cx: &mut Context<Self>) {
        self.blueprint = blueprint;
        cx.notify();
    }

    /// A small label over a corner of the preview.
    fn badge(palette: Palette, text: &'static str, color: Hsla, border: Hsla) -> Div {
        div()
            .absolute()
            .top(px(12.0))
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .bg(palette.void.opacity(0.8))
            .border_1()
            .border_color(border)
            .text_size(px(10.0))
            .text_color(color)
            .child(text)
    }

    /// The divider between the original on the left and the pipeline's output on the right.
    fn wipe(palette: Palette) -> Div {
        div()
            .debug_selector(|| "photolab-darkroom-wipe".into())
            .absolute()
            .top_0()
            .bottom_0()
            .left(relative(WIPE))
            .ml(px(-1.0))
            .w(px(2.0))
            .bg(palette.accent)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex_none()
                    .size(px(28.0))
                    .rounded_full()
                    .bg(palette.void)
                    .border_1()
                    .border_color(palette.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.0))
                    .text_color(palette.accent)
                    .child("↔"),
            )
    }

    /// The selected node's controls, floating over the preview's corner.
    fn node_card(&self, palette: Palette, adjust: &Adjustments) -> Div {
        let node = &PIPELINE[SELECTED];
        let card = div()
            .debug_selector(|| "photolab-darkroom-node-card".into())
            .w(px(256.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(palette.void.opacity(0.9))
            .border_1()
            .border_color(palette.wire)
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .pb(px(6.0))
                    .border_b_1()
                    .border_color(palette.hairline)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().size(px(8.0)).rounded_full().bg(rgb(node.color)))
                            .child(div().text_size(px(11.0)).font_weight(gpui::FontWeight::SEMIBOLD).child(node.title)),
                    )
                    .child(self.bypass.clone()),
            )
            .children(node.params.iter().map(|param| {
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.hairline)
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .items_center()
                            .child(div().font_family(SANS).text_size(px(11.0)).child(param.label()))
                            .child(div().text_size(px(9.0)).text_color(palette.dim).child("↔")),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.accent)
                            .child(param.value(adjust)),
                    )
            }));
        div()
            .absolute()
            .right(px(12.0))
            .bottom(px(12.0))
            .child(outlined(div().rounded(px(8.0)), self.blueprint, palette.accent).child(card))
    }

    fn preview(&self, palette: Palette, adjust: &Adjustments) -> Div {
        photo_frame(&self.viewport, palette, self.blueprint)
            .child(Self::wipe(palette))
            .child(Self::badge(palette, "RAW LOG (BYPASSED)", palette.muted, palette.hairline).left(px(12.0)))
            .child(
                Self::badge(palette, "NODE PIPELINE OUTPUT", palette.accent, palette.accent.opacity(0.4))
                    .right(px(12.0)),
            )
            .child(self.node_card(palette, adjust))
    }

    /// A node card with its ports; the selected one is outlined in the accent.
    fn node(palette: Palette, index: usize, node: &Node, adjust: &Adjustments) -> Div {
        let selected = index == SELECTED;
        let preview = node
            .params
            .first()
            .map_or_else(|| "LINEAR".to_string(), |param| format!("{}: {}", param.label(), param.value(adjust)));
        let port = |left: bool| {
            div()
                .absolute()
                .top(px(PORT_Y - PORT / 2.0))
                .when(left, |port| port.left(px(-PORT / 2.0 - 1.0)))
                .when(!left, |port| port.right(px(-PORT / 2.0 - 1.0)))
                .size(px(PORT))
                .rounded_full()
                .border_1()
                .border_color(if left { palette.muted } else { palette.void })
                .bg(if left { palette.surface } else { palette.accent })
        };
        div()
            .absolute()
            .left(px(node.at.0))
            .top(px(node.at.1))
            .w(px(NODE_WIDTH))
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(palette.void.opacity(0.95))
            .border_1()
            .border_color(if selected { palette.accent } else { palette.wire })
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(div().flex_none().size(px(8.0)).rounded_full().bg(rgb(node.color)))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(node.title),
                            ),
                    )
                    .child(div().text_size(px(9.0)).text_color(palette.dim).child(format!("{:02}", index + 1))),
            )
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.hairline)
                    .text_size(px(9.0))
                    .text_color(palette.muted)
                    .child(preview),
            )
            .child(port(true))
            .child(port(false))
    }

    fn graph(&self, palette: Palette, adjust: &Adjustments) -> Div {
        let wire_color = self.look.resolve_step(ScaleFamily::Gray, 8).hsla();
        let header = div()
            .absolute()
            .top(px(10.0))
            .left(px(12.0))
            .right(px(12.0))
            .flex()
            .justify_between()
            .items_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(palette.void)
                            .border_1()
                            .border_color(palette.hairline)
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("PIPELINE GRAPH"),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(palette.dim)
                            .child("DRAG NODES · CLICK TO INSPECT · DBL-CLICK TO BYPASS"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().mr(px(4.0)).text_size(px(10.0)).text_color(palette.muted).child("+ ADD NODE:"))
                    .children(self.add.iter().cloned()),
            );
        let wires = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let at = |(x, y): (f32, f32)| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                for pair in PIPELINE.windows(2) {
                    let [start, a, b, end] = wire(pair[0].at, pair[1].at);
                    let mut path = PathBuilder::stroke(px(2.0));
                    path.move_to(at(start));
                    path.cubic_bezier_to(at(end), at(a), at(b));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, wire_color);
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let graph = div()
            .debug_selector(|| "photolab-darkroom-graph".into())
            .relative()
            .size_full()
            .rounded(px(12.0))
            .border_1()
            .border_color(palette.hairline)
            .bg(palette.panel.opacity(0.9))
            .overflow_hidden()
            .child(header)
            .child(wires)
            .children(PIPELINE.iter().enumerate().map(|(index, node)| Self::node(palette, index, node, adjust)));
        if self.blueprint {
            graph.border_dashed().border_color(palette.accent.opacity(0.55))
        } else {
            graph
        }
    }
}

impl Render for NodeGraphView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(&self.look);
        let adjust = self.viewport.read(cx).adjustments();
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family(MONO)
            .text_color(palette.text)
            .child(
                div()
                    .h(relative(PREVIEW_SHARE))
                    .flex_none()
                    .p(px(12.0))
                    .pb(px(6.0))
                    .child(self.preview(palette, &adjust)),
            )
            .child(div().flex_1().min_h_0().p(px(12.0)).pt(px(6.0)).child(self.graph(palette, &adjust)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wires_leave_and_enter_the_ports_horizontally_and_nodes_read_the_adjustments() {
        // Start at the output port, end at the input port, controls level with each.
        let [start, a, b, end] = wire((45.0, 110.0), (255.0, 75.0));
        assert_eq!(start, (45.0 + NODE_WIDTH, 110.0 + PORT_Y));
        assert_eq!(end, (255.0, 75.0 + PORT_Y));
        assert_eq!((a.1, b.1), (start.1, end.1));
        assert!(a.0 > start.0 && b.0 < end.0);
        // Close nodes still bend out by the minimum reach.
        let [start, a, ..] = wire((0.0, 0.0), (NODE_WIDTH + 10.0, 0.0));
        assert!((a.0 - start.0 - 40.0).abs() < 1e-4, "{a:?}");

        let adjust = Adjustments { exposure: -0.38, contrast: 0.12, temperature: 5500.0, ..Default::default() };
        let shown: Vec<_> = PIPELINE.iter().map(|node| node.params[0].display(&adjust)).collect();
        assert_eq!(shown, [Some("-0.38".into()), Some("12".into()), Some("5500".into()), None]);
    }

    #[test]
    fn the_preview_sits_over_the_graph_with_every_node_inside_it() {
        let mut app = gpui::TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (_, cx) = app.add_window_view(|_, cx| {
            let look = crate::darkroom::darkroom_look();
            let viewport = cx.new(|_| Viewport::new(look.clone()));
            NodeGraphView::new(&look, viewport, cx)
        });
        cx.simulate_resize(gpui::size(px(1400.0), px(900.0)));
        cx.run_until_parked();
        let preview = cx.debug_bounds("photolab-darkroom-frame").expect("the preview is laid out");
        let graph = cx.debug_bounds("photolab-darkroom-graph").expect("the graph is laid out");
        assert!(preview.bottom() < graph.top(), "{preview:?} above {graph:?}");
        assert!(preview.size.height > graph.size.height, "the preview takes the larger share");
        let wipe = cx.debug_bounds("photolab-darkroom-wipe").expect("the wipe is laid out");
        assert!((wipe.center().x - preview.center().x).abs() <= px(2.0), "{wipe:?}");
        let card = cx.debug_bounds("photolab-darkroom-node-card").expect("the node card is laid out");
        assert!(preview.contains(&card.origin) && preview.contains(&card.bottom_right()), "{card:?}");
        let last = &PIPELINE[PIPELINE.len() - 1];
        assert!(graph.left() + px(last.at.0 + NODE_WIDTH) < graph.right(), "the last node fits the graph");
    }
}
