//! Controls shared by the Linear and Mesh workshops.
use super::*;
use crate::{color_stop::swatch_name, language::ui, theme::ColorVizLookExt};
use gpui::{ImageSource, img, Anchor, Div, Window, anchored, deferred, div, point, prelude::*, relative};
use xgpui_luma::{infra::icon::lucide_icon, prelude::HasPresenter};
use xgpui_luma_color::{ColorSwatchButtonTemplate, ColorSwatchData};

pub(super) fn benchmarks(
    id: &'static str,
    look: &Look,
    cx: &mut Context<GradientBuilder>,
    button: fn(&GradientBuilder) -> &Entity<Button<bool>>,
) -> Entity<Button<bool>> {
    let benchmarks = radix::Button::new(id)
        .look(look)
        .ghost()
        .gray()
        .typed(false)
        .with_template_modifier(move |row, _| row.debug_selector(move || id.into()))
        .content(|face, _| {
            let icon = if face.data {
                LucideIcon::ChevronDown
            } else {
                LucideIcon::ChevronRight
            };
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(lucide_icon(icon, face.foreground(), 14.))
                .child(crate::language::display("Renderer benchmarks"))
        })
        .on_activate(cx, move |lab, cx| {
            button(lab).update(cx, |b, cx| b.set_data(!*b.data(), cx));
            cx.notify();
        })
        .spawn(cx);
    benchmarks.update(cx, |b, cx| b.set_aria_label(Some(ui("Renderer benchmarks")), cx));
    benchmarks
}

pub(super) fn swatches(
    prefix: &'static str,
    count: usize,
    cx: &mut Context<GradientBuilder>,
    select: fn(&mut GradientBuilder, usize, &mut Context<GradientBuilder>),
) -> Vec<Entity<Button<ColorSwatchData>>> {
    (0..count)
        .map(|index| {
            Button::new(format!("{prefix}-{index}"))
                .typed(ColorSwatchData {
                    color: ColorValue::srgb(0., 0., 0., 1.),
                    size: 22.,
                    radius: 11.,
                    open: false,
                    checkerboard: true,
                })
                .template(Arc::new(ColorSwatchButtonTemplate))
                .with_template_modifier(move |row, _| row.debug_selector(move || format!("{prefix}-{index}")))
                .on_activate(cx, move |lab, cx| select(lab, index, cx))
                .spawn(cx)
        })
        .collect()
}

pub(super) fn swatch(
    look: &Look,
    button: &Entity<Button<ColorSwatchData>>,
    color: ColorValue,
    open: bool,
    cx: &mut Context<GradientBuilder>,
) -> Div {
    let data = button.read(cx).data();
    if color != data.color || open != data.open {
        button.update(cx, |b, cx| {
            b.set_data(ColorSwatchData { color, open, ..b.data().clone() }, cx);
            b.set_aria_label(Some(swatch_name(color)), cx);
        });
    }
    div()
        .border_1()
        .p(px(2.))
        .rounded_full()
        .border_color(if open {
            look.chrome().title_text
        } else {
            gpui::transparent_black()
        })
        .child(button.clone())
}

pub(super) enum EditorAnchor {
    Inspect(Bounds<Pixels>),
    Stop(f32),
    Point(f32, f32),
}

impl GradientBuilder {
    /// Keep the trigger reachable, including when the inspector needs to scroll.
    pub(super) fn editor_panel(&self, editor: Div, at: EditorAnchor, window: &Window, cx: &mut Context<Self>) -> Div {
        let size = window.viewport_size();
        let width = px(390.).min(size.width - px(24.));
        let trigger = match at {
            EditorAnchor::Inspect(bounds) => Some(bounds),
            _ => None,
        };
        let below = trigger.map_or(size.height, |b| size.height - b.bottom() - px(22.));
        let left = below < px(320.) && trigger.is_some_and(|b| b.left() >= width + px(22.));
        let right = below < px(320.) && trigger.is_some_and(|b| size.width - b.right() >= width + px(22.));
        let max_height = if trigger.is_none() || left || right {
            size.height - px(24.)
        } else {
            below.max(px(120.))
        };
        let chrome = self.look.chrome();
        let panel = div()
            .id("gradient-editor")
            .when(self.selected_tab == BuilderTab::Mesh, |panel| {
                panel.track_focus(&self.mesh_page.editor_focus).capture_key_down(cx.listener(
                    |lab, event: &gpui::KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            lab.dismiss_mesh_editor(cx);
                            cx.stop_propagation();
                        }
                    },
                ))
            })
            .occlude()
            .on_mouse_down_out(cx.listener(move |lab, event: &gpui::MouseDownEvent, window, cx| {
                if trigger.is_some_and(|bounds| bounds.contains(&event.position)) {
                    return;
                }
                match lab.selected_tab {
                    BuilderTab::Mesh => lab.dismiss_mesh_editor(cx),
                    _ => lab.release_stop_editor(window, cx),
                }
            }))
            .w(width)
            .when(trigger.is_some(), |panel| {
                let name = if self.selected_tab == BuilderTab::Mesh {
                    "mesh-inspector"
                } else {
                    "linear-inspector"
                };
                panel.debug_selector(move || name.into())
            })
            .max_h(max_height)
            .overflow_y_scroll()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(chrome.border)
            .bg(chrome.content_background)
            .p_4()
            .child(editor);
        let (origin, anchor, offset) = if let EditorAnchor::Point(u, v) = at {
            let left = u > 0.5;
            (
                div().absolute().left(relative(u)).top(relative(v)),
                if left { Anchor::TopRight } else { Anchor::TopLeft },
                point(px(if left { -24. } else { 24. }), px(-144.)),
            )
        } else if let EditorAnchor::Stop(position) = at {
            (
                div().absolute().top_0().left(relative(position)),
                Anchor::BottomLeft,
                point(-width * position, px(-10.)),
            )
        } else if left {
            (div().absolute().top_0().left_0(), Anchor::TopRight, point(px(-10.), px(0.)))
        } else if right {
            (div().absolute().top_0().left(relative(1.)), Anchor::TopLeft, point(px(10.), px(0.)))
        } else {
            (div().absolute().top(relative(1.)).right_0(), Anchor::TopRight, point(px(0.), px(10.)))
        };
        let popup = anchored().anchor(anchor).offset(offset).snap_to_window_with_margin(px(12.)).child(panel);
        origin.child(deferred(popup).with_priority(1))
    }
}

pub(super) fn thumbnail(
    (prefix, i): (&str, usize),
    label: &str,
    thumbnail: Option<Arc<RenderImage>>,
    look: &Look,
    cx: &mut Context<GradientBuilder>,
    recall: fn(&mut GradientBuilder, usize, &mut Context<GradientBuilder>),
) -> Entity<Button> {
    let id = format!("{prefix}-variation-{i}");
    let button = radix::Button::new(id.clone())
        .look(look)
        .content_only()
        .with_template_modifier(move |row, _| {
            row.relative()
                .w(px(90.))
                .h(px(54.))
                .p_0()
                .debug_selector({
                    let id = id.clone();
                    move || id.clone()
                })
                .when_some(thumbnail.clone(), |row, image| {
                    row.child(img(ImageSource::Render(image)).absolute().inset_0().size_full().rounded_md())
                })
        })
        .on_activate(cx, move |lab, cx| recall(lab, i, cx))
        .spawn(cx)
        .tooltip(Tooltip::new(ui(label.to_owned())), cx);
    button.update(cx, |b, cx| b.set_aria_label(Some(ui(label.to_owned())), cx));
    button
}

pub(super) fn variation_strip<'a>(
    look: &Look,
    active: Option<usize>,
    buttons: impl Iterator<Item = &'a Entity<Button>>,
    save: &Entity<Button>,
    undo: Option<&Entity<Button>>,
    cx: &mut Context<GradientBuilder>,
) -> Div {
    use crate::screen::{control_row, text, TextRole};
    if save.read(cx).is_enabled() != active.is_none() {
        save.update(cx, |b, cx| b.set_enabled(active.is_none(), cx));
    }
    let title = control_row()
        .justify_between()
        .child(text(look, TextRole::Name, "Variations"))
        .when_some(undo, |row, undo| row.child(undo.clone()));
    let thumbs = buttons.enumerate().map(|(i, button)| {
        div()
            .p(px(3.))
            .border_1()
            .rounded_lg()
            .border_color(if active == Some(i) {
                look.chrome().title_text
            } else {
                gpui::transparent_black()
            })
            .child(button.clone())
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(title)
        .child(control_row().gap_2().children(thumbs).child(save.clone()))
}
