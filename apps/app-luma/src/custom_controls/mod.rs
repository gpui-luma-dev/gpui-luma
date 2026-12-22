//! Custom Control Examples: how an app restyles an SDK control locally, without rewriting it.
//!
//! One page per control family; Button Styles is the first. Every page is a grid of cards, and every
//! card holds one live sample. See `README.md` in this folder for where things live and how to add a
//! sample or a control family.
//!
//! - `kit/` is the framework: the card, the type scale, the backdrop and the gallery.
//! - `samples/<control>/<sample>/` is one folder per sample, with its body and any custom template.
//! - `pages/` lists each page's samples.
mod kit;
mod pages;
mod samples;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use gpui::{AnyElement, Context, Entity, ParentElement, Render, Styled, Window, div, prelude::*, px};
use xgpui_luma::controls::button::Button;
use xgpui_luma::prelude::HasPresenter;
use crate::theme::Look;

use crate::language::{self, Named, messages::*};
use crate::theme::ColorVizLookExt;
use xgpui_luma_l10n::Message;

/// The pages of this destination, in order.
const PAGES: [fn() -> Message<'static>; 7] = [
    msg_cc_page_buttons,
    msg_cc_page_sliders,
    msg_cc_page_switches,
    msg_cc_page_look_buttons,
    msg_cc_page_look_choices,
    msg_cc_page_look_fields,
    msg_cc_page_look_collections,
];

/// The destination's page entity: one gallery per page, showing the selected one.
pub(crate) struct Pages {
    galleries: Vec<Entity<kit::Gallery>>,
    /// The selected page's index, shared with the sidebar so its rows can show it.
    selected: Arc<AtomicUsize>,
}

/// The destination's page entity.
pub(crate) type Page = Pages;

/// Builds one gallery page from the look.
type BuildPage = fn(&Arc<Look>, &mut Context<kit::Gallery>) -> kit::PageSpec;

/// Builds the destination's pages. `selected` is the sidebar's copy of the selected index.
pub(crate) fn page(look: Arc<Look>, selected: Arc<AtomicUsize>, cx: &mut Context<Page>) -> Page {
    let button = cx.new(|cx| {
        let spec = pages::button_styles::page(&look, cx);
        kit::Gallery::new(look.clone(), spec)
    });
    let slider = cx.new(|cx| {
        let spec = pages::slider_styles::page(&look, cx);
        kit::Gallery::new(look.clone(), spec)
    });
    let switch = cx.new(|cx| {
        let spec = pages::switch_styles::page(&look, cx);
        kit::Gallery::new(look.clone(), spec)
    });
    let look_pages: [BuildPage; 4] = [
        pages::look_styles::buttons_page,
        pages::look_styles::choices_page,
        pages::look_styles::fields_page,
        pages::look_styles::collections_page,
    ];
    let mut galleries = vec![button, slider, switch];
    for build in look_pages {
        galleries.push(cx.new(|cx| {
            let spec = build(&look, cx);
            kit::Gallery::new(look.clone(), spec)
        }));
    }
    Pages { galleries, selected }
}

impl Pages {
    /// Shows page `index`.
    pub(crate) fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.galleries.len() && self.selected.load(Ordering::Relaxed) != index {
            self.selected.store(index, Ordering::Relaxed);
            cx.notify();
        }
    }

    /// The destination is being left.
    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        for gallery in self.galleries.clone() {
            gallery.update(cx, |gallery, cx| gallery.leave(cx));
        }
    }
}

impl Render for Pages {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.galleries[self.selected.load(Ordering::Relaxed)].clone())
    }
}

/// The sidebar's rows, one per page: each selects its page through `on_select`, which gets the
/// page's index.
pub(crate) fn sidebar_rows<M: 'static>(
    look: &Arc<Look>,
    selected: &Arc<AtomicUsize>,
    cx: &mut Context<M>,
    on_select: impl Fn(&mut M, usize, &mut Context<M>) + Clone + 'static,
) -> Vec<Entity<Button>> {
    PAGES
        .iter()
        .enumerate()
        .map(|(index, &name)| {
            let (row_look, paint_selected, label_selected) = (look.clone(), selected.clone(), selected.clone());
            let label_look = look.clone();
            let on_select = on_select.clone();
            let button = look
                .button(format!("custom-controls-page-{index}"))
                .content(move |_, _| {
                    let step = if label_selected.load(Ordering::Relaxed) == index {
                        12
                    } else {
                        11
                    };
                    div()
                        .text_color(label_look.resolve_step(crate::theme::ScaleFamily::Gray, step).hsla())
                        .child(language::label(name))
                })
                .with_template_modifier(|row, _| row.w_full())
                .on_activate(cx, move |this: &mut M, cx| on_select(this, index, cx))
                .spawn(cx)
                .named(language::text(name), cx);
            let template = look.ghost_button_template::<()>().with_modifier(move |row, model| {
                row.w_full().justify_start().text_align(gpui::TextAlign::Left).when_some(
                    row_look
                        .interaction_colors()
                        .background(paint_selected.load(Ordering::Relaxed) == index, model.state),
                    |row, color| row.bg(color),
                )
            });
            button.update(cx, |button, cx| button.set_template(Arc::new(template), cx));
            button
        })
        .collect()
}

/// The destination's sidebar: its heading and one row per page.
pub(crate) fn sidebar(look: &Look, rows: &[Entity<Button>]) -> AnyElement {
    let chrome = look.chrome();
    div()
        .id("custom-controls-sidebar")
        .size_full()
        .overflow_y_scroll()
        .p(px(8.))
        .text_color(chrome.body_text)
        .child(
            div()
                .px_2()
                .py_3()
                .text_size(px(11.))
                .text_color(chrome.muted_text)
                .child(language::label(msg_cc_heading)),
        )
        .child(div().flex().flex_col().gap_1().children(rows.to_vec()))
        .into_any_element()
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[test]
    fn both_pages_render_in_every_language() {
        let mut app = TestAppContext::single();
        app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            crate::language::install_messages(cx).unwrap();
        });
        let (pages, cx) =
            app.add_window_view(|_, cx| page(crate::theme::default_look(), Arc::new(AtomicUsize::new(0)), cx));
        for tag in ["en", "ar"] {
            cx.update(|_, cx| {
                xgpui_luma_l10n::set_locale(tag.parse().unwrap(), cx);
            });
            for index in 0..PAGES.len() {
                pages.update(cx, |pages, cx| pages.select(index, cx));
                cx.run_until_parked();
            }
        }
    }

    /// Pointer input is mirrored right to left, so the full templates must draw the handle there too.
    #[test]
    fn full_template_handles_follow_the_pointer_in_every_language() {
        // (track, the handles that may answer the click, half a handle's width)
        const SLIDERS: [(&str, &[&str], f32); 3] = [
            ("cc-range-track", &["cc-range-handle-0", "cc-range-handle-1"], 7.5),
            ("cc-steps-track", &["cc-steps-handle"], 10.),
            ("cc-emoji-track", &["cc-emoji-handle"], 15.),
        ];
        let mut app = TestAppContext::single();
        app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            crate::language::install_messages(cx).unwrap();
        });
        let (pages, cx) =
            app.add_window_view(|_, cx| page(crate::theme::default_look(), Arc::new(AtomicUsize::new(0)), cx));
        pages.update(cx, |pages, cx| pages.select(1, cx));
        cx.simulate_resize(gpui::size(px(1400.), px(1200.)));
        for tag in ["en", "ar"] {
            cx.update(|window, cx| {
                xgpui_luma_l10n::set_locale(tag.parse().unwrap(), cx);
                window.refresh();
            });
            cx.run_until_parked();
            let rtl = tag == "ar";
            let mut x_of = |selector| cx.debug_bounds(selector).unwrap().center().x;
            assert_eq!(x_of("cc-range-handle-0") > x_of("cc-range-handle-1"), rtl, "{tag}: Range minimum side");
            assert_eq!(x_of("cc-steps-label-0") > x_of("cc-steps-label-4"), rtl, "{tag}: Steps minimum side");
            // The Emoji track is inset from its root by half a handle.
            let (fill, root) = (cx.debug_bounds("cc-emoji-fill").unwrap(), cx.debug_bounds("cc-emoji-track").unwrap());
            let gap = if rtl {
                root.right() - fill.right()
            } else {
                fill.left() - root.left()
            };
            assert!((gap - px(15.)).abs() < px(1.), "{tag}: Emoji fill starts at its minimum side, gap {gap:?}");
            for (track, handles, half) in SLIDERS {
                let bounds = cx.debug_bounds(track).unwrap_or_else(|| panic!("{track} is rendered"));
                // A quarter of the way along from the left, which is one of the Steps stops.
                let x = bounds.left() + px(half) + (bounds.size.width - px(2. * half)) * 0.25;
                cx.simulate_click(gpui::point(x, bounds.center().y), gpui::Modifiers::none());
                cx.run_until_parked();
                let centers: Vec<_> =
                    handles.iter().map(|handle| cx.debug_bounds(handle).unwrap().center().x).collect();
                assert!(
                    centers.iter().any(|center| (*center - x).abs() < px(3.)),
                    "{tag} {track}: clicked at {x:?}, handles are at {centers:?}"
                );
            }
        }
    }
}
