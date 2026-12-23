//! Transient opaque editor. The plane authors Display P3 like the Mesh workshop. The anchor stays put during coordinate edits.
use super::*;
use crate::color_stop::{InlineColorPicker, InlineColorPickerEvent};
use gpui::{Anchor, FocusHandle, KeyDownEvent, Subscription, anchored, deferred};
use xgpui_color::RgbSpace;
use xgpui_luma::controls::textfield::TextField;

#[derive(Clone, Copy)]
enum Format {
    Hex,
    Rgb,
    Hsl,
    P3,
}

impl Format {
    fn format(self, source: ColorValue) -> String {
        let color = channels(source, OutputSpace::wide(matches!(self, Self::P3)));
        match self {
            Self::Hex => hex(color),
            Self::Rgb | Self::P3 => {
                let [r, g, b] = color.map(|c| (c * 255.).round() as u8);
                format!("{r}, {g}, {b}")
            }
            Self::Hsl => {
                let [r, g, b] = color;
                let h: gpui::Hsla = gpui::Rgba { r, g, b, a: 1. }.into();
                format!("{:.0}° {:.0}% {:.0}%", h.h * 360., h.s * 100., h.l * 100.)
            }
        }
    }

    fn parse(self, input: &str) -> Option<ColorValue> {
        let input = input.trim();
        match self {
            Self::Hex => {
                let hex = input.strip_prefix('#').unwrap_or(input);
                if !matches!(hex.len(), 3 | 6) {
                    return None;
                }
                let ColorValue::Srgb([r, g, b, _]) = ColorValue::parse_css(&format!("#{hex}")).ok()? else {
                    return None;
                };
                Some(ColorValue::srgb(r, g, b, 1.))
            }
            Self::Rgb | Self::Hsl | Self::P3 => {
                let clean = input.replace([',', '°', '%'], " ");
                let mut fields = clean.split_whitespace();
                let mut components = [0.; 3];
                for n in &mut components {
                    *n = fields.next()?.parse::<f32>().ok()?;
                }
                if fields.next().is_some() {
                    return None;
                }
                let [a, b, c] = components;
                if matches!(self, Self::Rgb | Self::P3) {
                    return components.iter().all(|v| (0. ..=255.).contains(v)).then(|| {
                        let [r, g, b] = components.map(|v| v / 255.);
                        if matches!(self, Self::P3) {
                            ColorValue::display_p3(r, g, b, 1.)
                        } else {
                            ColorValue::srgb(r, g, b, 1.)
                        }
                    });
                }
                if !(0. ..=360.).contains(&a) || !(0. ..=100.).contains(&b) || !(0. ..=100.).contains(&c) {
                    return None;
                }
                let rgb = hsla(a / 360., b / 100., c / 100., 1.).to_rgb();
                Some(ColorValue::srgb(rgb.r, rgb.g, rgb.b, 1.))
            }
        }
    }
}

pub(super) struct Picker {
    pub(super) open: bool,
    anchor: P,
    focus: FocusHandle,
    pub(super) focus_pending: bool,
    original: ColorValue,
    plane: Entity<InlineColorPicker>,
    format: Format,
    cycle: Entity<Button>,
    code: TextField,
    coords: [TextField; 2],
    restore: Entity<Button>,
    done: Entity<Button>,
    _subscription: Subscription,
}

impl Picker {
    pub(super) fn new(look: &Look, color: ColorValue, cx: &mut Context<LatticeWorkshop>) -> Self {
        let plane = InlineColorPicker::spawn("lattice-color", look, color, RgbSpace::DisplayP3, cx);
        plane.update(cx, |p, cx| p.set_show_alpha(false, cx));
        let subscription = cx.subscribe(&plane, |lab, _, event: &InlineColorPickerEvent, cx| {
            let InlineColorPickerEvent::Change(value) = *event;
            lab.colors[lab.selected] = value;
            lab.picker.show_p3(cx);
            lab.picker.sync_code(value, cx);
            cx.notify();
        });
        let cycle = radix::Button::new("lattice-format")
            .look(look)
            .outline()
            .lab_label("HEX")
            .on_activate(cx, |lab, cx| {
                let p = &mut lab.picker;
                let (next, name) = match p.format {
                    Format::Hex => (Format::Rgb, "RGB"),
                    Format::Rgb => (Format::Hsl, "HSL"),
                    Format::Hsl => (Format::P3, "P3"),
                    Format::P3 => (Format::Hex, "HEX"),
                };
                p.format = next;
                p.cycle.update(cx, |button, cx| button.set_label(name, cx));
                p.sync_code(lab.colors[lab.selected], cx);
            })
            .spawn(cx);
        let code = radix::TextField::new("lattice-code")
            .look(look)
            .surface()
            .full_width(true)
            .aria_label(ui("Node color"))
            .select_all_on_tab_focus(true)
            .on_value_changed(cx, |lab, s, cx| {
                if let Some(color) = lab.picker.format.parse(s) {
                    lab.colors[lab.selected] = color;
                    lab.picker.sync_plane(color, cx);
                    cx.notify();
                }
            })
            .on_submit(cx, |lab, _, cx| lab.picker.sync_code(lab.colors[lab.selected], cx))
            .on_focus_changed(cx, |lab, focused, cx| {
                if !focused {
                    lab.picker.sync_code(lab.colors[lab.selected], cx)
                }
            })
            .spawn(cx);
        let coords = ["X", "Y"].map(|axis| {
            radix::TextField::new(format!("lattice-{axis}"))
                .look(look)
                .surface()
                .full_width(true)
                .aria_label(format!("{axis} %"))
                .select_all_on_tab_focus(true)
                .on_value_changed(cx, move |lab, s, cx| {
                    if let Ok(value) = s.trim().trim_end_matches('%').parse::<f64>()
                        && (0. ..=100.).contains(&value)
                    {
                        let mut point = lab.selected_point();
                        if axis == "X" {
                            point.x = value / 100.
                        } else {
                            point.y = value / 100.
                        }
                        let _ = lab.editor.lattice.set_point(lab.selected / COLS, lab.selected % COLS, point);
                        cx.notify();
                    }
                })
                .on_focus_changed(cx, move |lab, focused, cx| {
                    if !focused {
                        lab.picker.sync_coord(axis, lab.selected_point(), cx)
                    }
                })
                .spawn(cx)
        });
        let restore = crate::theme::icon_button("lattice-restore", Icon::Undo2)
            .look(look)
            .ghost()
            .on_activate(cx, |lab, cx| {
                let c = lab.picker.original;
                lab.colors[lab.selected] = c;
                lab.picker.sync_plane(c, cx);
                lab.picker.sync_code(c, cx);
                cx.notify();
            })
            .spawn(cx);
        restore.update(cx, |b, cx| b.set_aria_label(Some(ui("Restore color")), cx));
        let done = radix::Button::new("lattice-done")
            .look(look)
            .soft()
            .lab_label("Done")
            .with_template_modifier(|row, _| row.debug_selector(|| "lattice-done".into()))
            .on_activate(cx, |lab, cx| {
                lab.picker.open = false;
                lab.focus_pin = true;
                cx.notify()
            })
            .spawn(cx);
        Self {
            open: false,
            anchor: P::ZERO,
            focus: cx.focus_handle(),
            focus_pending: false,
            original: color,
            plane,
            format: Format::Hex,
            cycle,
            code,
            coords,
            restore,
            done,
            _subscription: subscription,
        }
    }

    fn sync_coord(&self, axis: &str, p: P, cx: &mut App) {
        let (index, v) = if axis == "X" { (0, p.x) } else { (1, p.y) };
        self.coords[index].update(cx, |f, cx| f.set_value(format!("{:.1}", v * 100.), cx));
    }

    fn sync_plane(&self, color: ColorValue, cx: &mut App) {
        self.plane.update(cx, |p, cx| p.set_color(color, cx));
    }

    fn show_p3(&mut self, cx: &mut App) {
        if !matches!(self.format, Format::P3) {
            self.format = Format::P3;
            self.cycle.update(cx, |button, cx| button.set_label("P3", cx));
        }
    }

    fn sync_code(&self, color: ColorValue, cx: &mut App) {
        self.code.update(cx, |f, cx| f.set_value(self.format.format(color), cx));
    }

    pub(super) fn show(&mut self, color: ColorValue, at: P, cx: &mut App) {
        self.anchor = at;
        self.open = true;
        self.original = color;
        if matches!(color, ColorValue::DisplayP3(_)) {
            self.show_p3(cx);
        }
        self.focus_pending = true;
        self.sync_plane(color, cx);
        self.sync_code(color, cx);
        for axis in ["X", "Y"] {
            self.sync_coord(axis, at, cx)
        }
    }

    pub(super) fn overlay(
        &mut self,
        selected: usize,
        bounds: Bounds<Pixels>,
        look: &Look,
        inspector: Option<Div>,
        window: &mut Window,
        cx: &mut Context<LatticeWorkshop>,
    ) -> Div {
        if self.focus_pending {
            self.focus_pending = false;
            window.focus(&self.focus, cx);
        }
        let chrome = look.chrome();
        let size = window.viewport_size();
        let x = bounds.left() + bounds.size.width * self.anchor.x as f32;
        let width = px(316.).min(size.width - px(24.));
        // Prefer the canvas side with room, then use the sidebar side if needed.
        let left = x < width + px(34.) || (self.anchor.x < 0.5 && size.width - x >= width + px(34.));
        let panel = div()
            .id("lattice-editor")
            .track_focus(&self.focus)
            .occlude()
            .on_mouse_down_out(cx.listener(|lab, event: &MouseDownEvent, _, cx| {
                if lab.inspecting && lab.inspect_button.get().contains(&event.position) {
                    return;
                }
                lab.inspecting = false;
                lab.picker.open = false;
                cx.notify()
            }))
            .capture_key_down(cx.listener(|lab, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    lab.inspecting = false;
                    lab.picker.open = false;
                    cx.stop_propagation();
                    cx.notify()
                }
            }))
            .rounded_lg()
            .shadow_lg()
            .bg(chrome.content_background)
            .border_1()
            .border_color(chrome.border)
            .w(width);
        let content = div().w_full().flex().flex_col().gap_3().p_4();
        let scroll = |body| crate::screen::popup_scroll("lattice-editor-scroll", look, size.height - px(26.), body);
        if let Some(inspector) = inspector {
            let popup = anchored()
                .anchor(Anchor::TopRight)
                .snap_to_window_with_margin(px(12.))
                .child(panel.child(scroll(content.child(inspector))));
            return div().absolute().right_0().top_0().child(deferred(popup).with_priority(1));
        }
        let content = content
            .child(text(look, TextRole::Name, format!("Node {}", selected + 1)))
            .child(div().w_full().flex_shrink_0().debug_selector(|| "lattice-plane".into()).child(self.plane.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(self.cycle.clone())
                    .child(div().min_w_0().flex_1().child(self.code.clone()))
                    .child(self.restore.clone()),
            )
            .child(
                control_row()
                    .gap_2()
                    .children(["X %", "Y %"].into_iter().zip(&self.coords).map(|(axis, f)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(text(look, TextRole::Label, axis))
                            .child(div().w(px(66.)).child(f.clone()))
                    }))
                    .child(div().flex_1())
                    .child(self.done.clone()),
            );
        let popup = anchored()
            .anchor(if left { Anchor::TopLeft } else { Anchor::TopRight })
            .offset(point(px(if left { 22. } else { -22. }), px(-154.)))
            .snap_to_window_with_margin(px(12.))
            .child(panel.debug_selector(|| "lattice-picker".into()).child(scroll(content)));
        div()
            .absolute()
            .left(relative(self.anchor.x as f32))
            .top(relative(self.anchor.y as f32))
            .child(deferred(popup).with_priority(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_accept_opaque_colors_and_reject_invalid_input() {
        for format in [Format::Hex, Format::Rgb, Format::Hsl, Format::P3] {
            let c = if matches!(format, Format::P3) {
                ColorValue::display_p3(1., 0., 0., 1.)
            } else {
                ColorValue::srgb(1., 0., 0., 1.)
            };
            assert_eq!(format.parse(&format.format(c)), Some(c));
            for invalid in ["", "NaN", "Nope", "#deadbeef", "999,0,0", "0 NaN 1"] {
                assert_eq!(format.parse(invalid), None)
            }
        }
    }
}
