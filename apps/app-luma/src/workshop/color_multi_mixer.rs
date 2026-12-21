//! Multi mixer exposition: one color, edited in any color space.

use std::sync::Arc;

use gpui::{Context, Entity, Render, Window, div, prelude::*, px};

mod demo;

use crate::theme::Look;
use demo::MultiMixerDemo;

pub struct ColorMultiMixerControlExposition {
    look: Arc<Look>,
    demo: Entity<MultiMixerDemo>,
}

impl ColorMultiMixerControlExposition {
    pub fn new(cx: &mut Context<Self>, look: Arc<Look>) -> Self {
        let demo = cx.new(|cx| MultiMixerDemo::new(look.clone(), cx));
        Self { look, demo }
    }

    pub fn sync_look(&mut self, look: Arc<Look>, cx: &mut Context<Self>) {
        self.look = look.clone();
        self.demo.update(cx, |demo, cx| demo.sync_look(look, cx));
        cx.notify();
    }
}

impl Render for ColorMultiMixerControlExposition {
    /// A converted page: it follows the app's light and dark, and paints its own background.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        use crate::theme::ColorVizLookExt;
        let chrome = self.look.chrome();
        div()
            .id("workshop-multi-mixer-scroll")
            .size_full()
            .overflow_y_scroll()
            .bg(chrome.content_background)
            .text_color(chrome.body_text)
            .p(px(20.0))
            .child(self.demo.clone())
    }
}
