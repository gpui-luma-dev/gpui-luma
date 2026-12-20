//! Custom Control Examples: how an app restyles an SDK control locally, without rewriting it.
//!
//! One page per control family; Slider Styles is the first. Every page is a grid of cards, and every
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
use xgpui_luma_look_radix::Look;

use crate::language::{self, Named, messages::*};
use crate::theme::ColorVizLookExt;
use xgpui_luma_l10n::Message;

/// The pages of this destination, in order.
const PAGES: [fn() -> Message<'static>; 2] = [msg_cc_page_sliders, msg_cc_page_switches];

/// The destination's page entity: one gallery per page, showing the selected one.
pub(crate) struct Pages {
    galleries: Vec<Entity<kit::Gallery>>,
    /// The selected page's index, shared with the sidebar so its rows can show it.
    selected: Arc<AtomicUsize>,
}

/// The destination's page entity.
pub(crate) type Page = Pages;

/// Builds the destination's pages. `selected` is the sidebar's copy of the selected index.
pub(crate) fn page(look: Arc<Look>, selected: Arc<AtomicUsize>, cx: &mut Context<Page>) -> Page {
    let slider = cx.new(|cx| {
        let spec = pages::slider_styles::page(&look, cx);
        kit::Gallery::new(look.clone(), spec)
    });
    let switch = cx.new(|cx| {
        let spec = pages::switch_styles::page(&look, cx);
        kit::Gallery::new(look.clone(), spec)
    });
    Pages { galleries: vec![slider, switch], selected }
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
            let button = xgpui_luma_look_radix::Button::new(format!("custom-controls-page-{index}"))
                .look(look.as_ref())
                .ghost()
                .gray()
                .size(xgpui_luma_look_radix::ButtonSize::One)
                .content(move |_, _| {
                    let step = if label_selected.load(Ordering::Relaxed) == index {
                        12
                    } else {
                        11
                    };
                    div()
                        .text_color(label_look.resolve_step(xgpui_luma_look_radix::ScaleFamily::Gray, step).hsla())
                        .child(language::label(name))
                })
                .with_template_modifier(|row, _| row.w_full())
                .on_activate(cx, move |this: &mut M, cx| on_select(this, index, cx))
                .spawn(cx)
                .named(language::text(name), cx);
            let template = xgpui_luma_look_radix::button_template_for::<()>(
                look,
                xgpui_luma_look_radix::ButtonVariant::Ghost,
                xgpui_luma_look_radix::Paint::gray(),
            )
            .with_modifier(move |row, model| {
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
}
