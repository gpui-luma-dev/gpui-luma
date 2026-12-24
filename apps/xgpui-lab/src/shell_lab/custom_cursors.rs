//! Custom cursor and scrub comparison adapted from xgpui-ext-lab/shell-lab/custom_cursor_gallery.rs.
use super::{
    ShellPage,
    cursor_gallery::{tile_frame, tiles},
};
use crate::{
    language::LabLabel as _,
    screen::{PanelShell, TextRole, readout, text},
};
use gpui::{prelude::*, *};
use std::sync::Arc;
use xgpui_luma::controls::button::Button;
use xgpui_luma_look_radix::{self as radix, Look};

/// A compact left–right scrub cursor: a short bar with two arrowheads, outlined for contrast.
const SCRUB_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="10" viewBox="0 0 16 10">
<path d="M1 5 L5 1.5 V3.5 H11 V1.5 L15 5 L11 8.5 V6.5 H5 V8.5 Z" fill="#111" stroke="#fff" stroke-width="1" stroke-linejoin="round"/>
</svg>"##;

/// A precise pick cursor: a small ring with a centre dot.
const PICK_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 13 13">
<circle cx="6.5" cy="6.5" r="5" fill="none" stroke="#fff" stroke-width="3"/>
<circle cx="6.5" cy="6.5" r="5" fill="none" stroke="#111" stroke-width="1.2"/>
<circle cx="6.5" cy="6.5" r="1" fill="#e5484d"/>
</svg>"##;

/// A coloured arrow, pointing from its top-left corner.
const ARROW_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="20" viewBox="0 0 14 20">
<path d="M1 1 V16 L5 12.5 L8 19 L10.5 18 L7.5 11.5 H13 Z" fill="#3e63dd" stroke="#fff" stroke-width="1.2" stroke-linejoin="round"/>
</svg>"##;

/// A large badge, to judge how sharp each scale's bitmap is.
const BADGE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">
<circle cx="16" cy="16" r="14" fill="#30a46c" stroke="#fff" stroke-width="2"/>
<path d="M9 16.5 L14 21 L23 11" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##;

/// One cursor in the gallery.
struct CursorSpec {
    name: &'static str,
    svg: &'static [u8],
    /// Logical size in points.
    size: (f32, f32),
    /// Hotspot in points from the top left.
    hotspot: (f32, f32),
}

const CURSORS: [CursorSpec; 4] = [
    CursorSpec { name: "Scrub", svg: SCRUB_SVG, size: (16., 10.), hotspot: (8., 5.) },
    CursorSpec { name: "Pick", svg: PICK_SVG, size: (13., 13.), hotspot: (6.5, 6.5) },
    CursorSpec { name: "Arrow", svg: ARROW_SVG, size: (14., 20.), hotspot: (1., 1.) },
    CursorSpec { name: "Badge", svg: BADGE_SVG, size: (32., 32.), hotspot: (16., 16.) },
];

struct Sample {
    handle: CustomCursor,
    image: CursorImage,
    preview: Arc<RenderImage>,
}

impl Sample {
    fn register(spec: CursorSpec, cx: &App) -> Self {
        let (width, height) = spec.size;
        let (x, y) = spec.hotspot;
        let image = CursorImage::from_svg(spec.svg, size(px(width), px(height)), point(px(x), px(y)))
            .expect("valid bundled cursor SVG and hotspot");
        // The preview uses the same high-resolution bitmap as the cursor, in GPUI's BGRA order.
        let (bitmap, _) = image.for_scale(3.);
        let pixels = bitmap.size();
        let mut bgra = bitmap.rgba().to_vec();
        for pixel in bgra.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let buffer = image::RgbaImage::from_raw(pixels.width.0 as u32, pixels.height.0 as u32, bgra)
            .expect("four channels per cursor pixel");
        let preview = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        Self { handle: cx.register_cursor(image.clone()), image, preview }
    }

    fn preview(&self, hovered: bool) -> Div {
        let size = self.image.size();
        let scale = 40. / f32::from(size.width.max(size.height));
        let hotspot = self.image.hotspot() * scale;
        let image = div()
            .relative()
            .w(size.width * scale)
            .h(size.height * scale)
            .child(img(self.preview.clone()).size_full())
            .when(hovered, |image| {
                image.child(
                    div()
                        .absolute()
                        .left(hotspot.x - px(4.))
                        .top(hotspot.y - px(4.))
                        .size(px(8.))
                        .rounded_full()
                        .bg(rgb(0xe5484d))
                        .border_1()
                        .border_color(rgb(0xffffff)),
                )
            });
        div().flex().items_center().justify_center().size(px(48.)).flex_shrink_0().child(image)
    }
}

/// Cursor registrations live for the app's lifetime, including across Lab windows and theme changes.
struct Registered([Sample; CURSORS.len()]);
impl Global for Registered {}

impl Registered {
    fn ensure(cx: &mut App) {
        if !cx.has_global::<Self>() {
            let samples = CURSORS.map(|spec| Sample::register(spec, cx));
            cx.set_global(Self(samples));
        }
    }
}

pub(super) struct Gallery {
    hovered: Option<usize>,
    value: f32,
    start: (Pixels, f32),
    reset: Entity<Button>,
}

struct ScrubDrag(EntityId);

impl Gallery {
    pub(super) fn new(look: &Look, cx: &mut Context<ShellPage>) -> Self {
        let reset = radix::Button::new("scrub-reset")
            .look(look)
            .outline()
            .size(radix::ButtonSize::One)
            .lab_label("Reset")
            .on_activate(cx, |page: &mut ShellPage, cx| {
                page.cursors.value = 0.;
                cx.notify();
            })
            .spawn(cx);
        Self { hovered: None, value: 0., start: (px(0.), 0.), reset }
    }

    pub(super) fn clear_hover(&mut self) {
        self.hovered = None;
    }

    fn tile(&self, index: usize, sample: &Sample, look: &Look, cx: &Context<ShellPage>) -> Stateful<Div> {
        let spec = &CURSORS[index];
        let (w, h) = spec.size;
        let (x, y) = spec.hotspot;
        tile_frame(look, ("cursor-svg", index))
            .debug_selector(move || format!("cursor-svg-{}", spec.name))
            .flex_row()
            .items_center()
            .justify_start()
            .gap_2()
            .cursor(CursorStyle::Custom(sample.handle))
            .on_hover(cx.listener(move |page, hovered: &bool, _, cx| {
                if *hovered {
                    page.cursors.hovered = Some(index);
                } else if page.cursors.hovered == Some(index) {
                    page.cursors.clear_hover();
                }
                cx.notify();
            }))
            .child(sample.preview(self.hovered == Some(index)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(text(look, TextRole::Name, spec.name))
                    .child(text(look, TextRole::Caption, format!("{w} × {h} pt")))
                    .child(readout(look, [("Hotspot", format!("{x}, {y}"))])),
            )
    }

    fn scrub(&mut self, x: Pixels, cx: &mut Context<ShellPage>) {
        let (origin, initial) = self.start;
        self.value = (initial + f32::from(x - origin) * 0.5).clamp(-100., 100.);
        cx.notify();
    }

    fn field(
        &self,
        look: &Look,
        id: &'static str,
        label: &'static str,
        style: CursorStyle,
        cx: &Context<ShellPage>,
    ) -> Stateful<Div> {
        let owner = cx.entity().downgrade();
        tile_frame(look, id)
            .debug_selector(move || id.into())
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .cursor(style)
            .child(text(look, TextRole::Field, label))
            .child(text(look, TextRole::Value, format!("{:+.0}", self.value)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|page, event: &MouseDownEvent, _, _| {
                    page.cursors.start = (event.position.x, page.cursors.value);
                }),
            )
            // GPUI captures the initiating cursor across other tiles and releases it on mouse-up.
            .on_drag(ScrubDrag(cx.entity_id()), move |_, _, window, cx| {
                let _ = owner.update(cx, |page, cx| page.cursors.scrub(window.mouse_position().x, cx));
                cx.new(|_| Empty)
            })
    }

    pub(super) fn panel(&self, look: &Look, window: &Window, cx: &mut Context<ShellPage>) -> PanelShell {
        Registered::ensure(cx);
        let samples = &cx.global::<Registered>().0;
        let scale = window.scale_factor();
        let gallery = tiles(samples.iter().enumerate().map(|(i, sample)| self.tile(i, sample, look, cx)));
        let detail = if let Some(index) = self.hovered {
            let (bitmap, hotspot) = samples[index].image.for_scale(scale);
            let pixels = bitmap.size();
            readout(
                look,
                [
                    ("Bitmap", format!("{} × {} px", pixels.width.0, pixels.height.0)),
                    ("Hotspot", format!("{}, {} px", hotspot.x.0, hotspot.y.0)),
                ],
            )
        } else {
            text(look, TextRole::Caption, "Hover to inspect the hotspot in device pixels.")
        };
        let fields = tiles([
            self.field(look, "scrub-custom", "Custom SVG", CursorStyle::Custom(samples[0].handle), cx),
            self.field(look, "scrub-platform", "Platform", CursorStyle::ResizeLeftRight, cx),
        ])
        .on_drag_move(cx.listener(|page, event: &DragMoveEvent<ScrubDrag>, _, cx| {
            if event.drag(cx).0 == cx.entity_id() {
                page.cursors.scrub(event.event.position.x, cx);
            }
        }));
        PanelShell::new("Custom SVG cursors")
            .action(text(look, TextRole::Caption, format!("Display scale {scale}×")))
            .subtitle("Each SVG has 1×, 2× and 3× bitmaps. Hotspots are measured from the top left in points.")
            .child(gallery)
            // The code readout has a shorter line height than the idle hint.
            .child(detail.min_h(px(TextRole::Caption.style(look).line_height)))
            .child(text(
                look,
                TextRole::Field,
                "Drag either value sideways to compare cursors. Keep dragging outside the tile to test capture.",
            ))
            .child(fields.items_center().child(self.reset.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::core::prelude::v1::test;

    #[test]
    fn registrations_survive_hover_exit_scale_changes_and_reentry() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|_, cx| ShellPage::new(crate::theme::default_look(), cx));
        assert!(!cx.update(|_, cx| cx.has_global::<Registered>()));
        cx.simulate_resize(size(px(1400.), px(1000.)));
        page.update(cx, |page, cx| page.activate("Cursor Gallery".into(), cx));
        cx.run_until_parked();
        let handles = cx.update(|_, cx| cx.global::<Registered>().0.each_ref().map(|s| s.handle));
        let scrub_bounds = cx.debug_bounds("scrub-custom").unwrap();
        for (i, name) in ["cursor-svg-Scrub", "cursor-svg-Pick", "cursor-svg-Arrow", "cursor-svg-Badge"]
            .into_iter()
            .enumerate()
        {
            assert!(!handles[..i].contains(&handles[i]));
            let tile = cx.debug_bounds(name).unwrap();
            cx.simulate_mouse_move(tile.center(), None, Default::default());
            cx.run_until_parked();
            assert_eq!(page.read_with(cx, |page, _| page.cursors.hovered), Some(i));
            assert_eq!(cx.debug_bounds("scrub-custom").unwrap(), scrub_bounds, "hover must not move the scrub target");
        }
        let title = cx.debug_bounds("cursor-gallery-title").unwrap();
        cx.simulate_mouse_move(title.center(), None, Default::default());
        cx.run_until_parked();
        assert_eq!(page.read_with(cx, |page, _| page.cursors.hovered), None);
        let pick = cx.debug_bounds("cursor-svg-Pick").unwrap().center();
        cx.simulate_mouse_move(pick, None, Default::default());
        for (scale, side, center) in [(1., 13, 7), (1.5, 20, 10), (2., 26, 13), (3., 39, 20)] {
            cx.simulate_scale_factor_change(scale);
            cx.run_until_parked();
            cx.update(|window, cx| {
                let samples = &cx.global::<Registered>().0;
                assert_eq!(window.scale_factor(), scale);
                assert_eq!(samples.each_ref().map(|s| s.handle), handles);
                let (bitmap, hotspot) = samples[1].image.for_scale(window.scale_factor());
                assert_eq!(bitmap.size(), size(DevicePixels(side), DevicePixels(side)));
                assert_eq!(hotspot, point(DevicePixels(center), DevicePixels(center)));
                for (s, spec) in samples.iter().zip(CURSORS) {
                    assert_eq!(s.image.bitmaps().len(), 3);
                    assert_eq!(s.image.hotspot(), point(px(spec.hotspot.0), px(spec.hotspot.1)));
                    assert!(s.image.bitmaps().iter().all(|b| b.rgba().chunks_exact(4).any(|p| p[3] > 0)));
                }
            });
        }
        for name in ["Shell Lab", "Cursor Gallery"] {
            page.update(cx, |page, cx| page.activate(name.into(), cx));
            cx.run_until_parked();
        }
        cx.update(|_, cx| assert_eq!(cx.global::<Registered>().0.each_ref().map(|s| s.handle), handles));
        // A second window at 150% UI scale uses the same app registrations.
        let (another, other) = app.add_window_view(|window, cx| {
            window.set_rem_size(px(24.));
            ShellPage::new(crate::theme::default_look(), cx)
        });
        other.simulate_resize(size(px(540.), px(1200.)));
        another.update(other, |page, cx| page.activate("Cursor Gallery".into(), cx));
        other.run_until_parked();
        for id in ["cursor-svg-Badge", "scrub-custom", "scrub-platform"] {
            let bounds = other.debug_bounds(id).unwrap();
            assert!(bounds.left() >= px(0.) && bounds.right() <= px(540.), "{id}: {bounds:?}");
        }
        other.update(|_, cx| assert_eq!(cx.global::<Registered>().0.each_ref().map(|s| s.handle), handles));
    }

    #[test]
    fn scrubs_share_the_value_and_capture_the_initiating_cursor_outside_the_field() {
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|_, cx| ShellPage::new(crate::theme::default_look(), cx));
        cx.simulate_resize(size(px(1400.), px(1000.)));
        page.update(cx, |page, cx| page.activate("Cursor Gallery".into(), cx));
        cx.run_until_parked();
        let custom = cx.update(|_, cx| CursorStyle::Custom(cx.global::<Registered>().0[0].handle));
        for (id, style, dx, expected) in [
            ("scrub-custom", custom, 80., 40.),
            ("scrub-platform", CursorStyle::ResizeLeftRight, -120., -20.),
            ("scrub-custom", custom, 400., 100.),
            ("scrub-platform", CursorStyle::ResizeLeftRight, -410., -100.),
        ] {
            let start = cx.debug_bounds(id).unwrap().center();
            let end = start + point(px(dx), px(120.));
            cx.simulate_mouse_move(start, None, Default::default());
            cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
            cx.simulate_mouse_move(start + point(px(12.), px(0.)), MouseButton::Left, Default::default());
            cx.simulate_mouse_move(end, MouseButton::Left, Default::default());
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| cx.active_drag_cursor_style()), Some(style));
            assert_eq!(page.read_with(cx, |page, _| page.cursors.value), expected);
            cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
            cx.simulate_mouse_move(start, None, Default::default());
            cx.run_until_parked();
            assert!(!cx.update(|_, cx| cx.has_active_drag()));
            assert_eq!(page.read_with(cx, |page, _| page.cursors.value), expected);
        }
        let reset = page.read_with(cx, |page, _| page.cursors.reset.clone());
        reset.update(cx, |_, cx| cx.emit(xgpui_luma::controls::button::ButtonEvent::Activate));
        cx.run_until_parked();
        assert_eq!(page.read_with(cx, |page, _| page.cursors.value), 0.);
    }
}
