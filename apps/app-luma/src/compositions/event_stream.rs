use std::sync::Arc;

use gpui::{App, Context, Entity, div, prelude::*};
use xgpui_luma_l10n::{L10nExt, Message};
use crate::language::messages::{msg_comp_event_log_placeholder, msg_comp_events};
use crate::screen::PanelShell;
use crate::theme::Look;

use super::template::controls_mono_font;
use super::event_log_view::{EventLogView, EventLogViewLookExt, radix_event_log_theme};

pub struct ControlEventStream {
    intro: fn() -> Message<'static>,
    event_log: Entity<EventLogView>,
    next_index: usize,
}

impl ControlEventStream {
    pub fn new(cx: &mut Context<Self>, look: Arc<Look>, log_id: &'static str, intro: fn() -> Message<'static>) -> Self {
        let event_log = look
            .event_log_view(log_id)
            .placeholder(crate::language::text(msg_comp_event_log_placeholder))
            .name(crate::language::text(msg_comp_events))
            .full_width(true)
            .rows(6)
            .font_family(controls_mono_font())
            .spawn(cx);

        Self { intro, event_log, next_index: 1 }
    }

    pub fn sync_look(&mut self, look: Arc<Look>, cx: &mut Context<Self>) {
        self.event_log.update(cx, |log, cx| {
            log.set_theme(radix_event_log_theme(look), cx);
            log.set_font_family(controls_mono_font(), cx);
        });
        cx.notify();
    }

    pub fn append_line(&mut self, line: &str, cx: &mut Context<Self>) {
        let line = format!("[{}] {line}", self.next_index);
        self.next_index += 1;
        self.event_log.update(cx, |log, cx| log.append_line(&line, cx));
        cx.notify();
    }
}

impl ControlEventStream {
    /// The page's Events panel: what the log records, then the log.
    pub fn panel(&self, cx: &App) -> PanelShell {
        PanelShell::new(cx.tr_message(msg_comp_events()))
            .subtitle(cx.tr_message((self.intro)()))
            .child(div().w_full().child(self.event_log.clone()))
    }
}
