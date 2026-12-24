use std::sync::Arc;

use gpui::SharedString;
use xgpui_luma::style::PartRead;
use xgpui_luma::controls::textarea::TextAreaState;
use xgpui_luma::theme::StandardBoxScale;
use crate::theme::{Look, ColorVizLookExt, TextSize};

use super::model::EventLogViewBuilder;
use super::theme::{EventLogTheme, compose_event_log_look};

struct LookEventLogTheme {
    look: Arc<Look>,
}

impl EventLogTheme for LookEventLogTheme {
    fn metrics(&self) -> xgpui_luma::theme::MetricTokens {
        self.look.metrics()
    }

    fn resolve_look(&self, rows: usize, scale: &StandardBoxScale, focused: bool) -> super::theme::EventLogLook {
        let textarea_style = self
            .look
            .textarea_theme()
            .resolve_style(TextAreaState { focused, focus_visible: focused, ..Default::default() }, true);
        let textarea = textarea_style.root();
        let typography = self.look.typography_scale(TextSize::Xs);

        compose_event_log_look(
            textarea.color("background"),
            textarea.color("foreground"),
            textarea.color("border"),
            textarea.color("placeholder"),
            typography,
            textarea.font_family_name().to_string(),
            rows,
            scale,
            textarea.number("border_width"),
        )
    }
}

pub trait EventLogViewLookExt {
    fn event_log_view(&self, id: impl Into<SharedString>) -> EventLogViewBuilder;
}

impl EventLogViewLookExt for Arc<Look> {
    fn event_log_view(&self, id: impl Into<SharedString>) -> EventLogViewBuilder {
        EventLogViewBuilder::with_parts(id, look_event_log_theme(Arc::clone(self)), self.scrollbar_template())
    }
}

pub fn look_event_log_theme(look: Arc<Look>) -> Arc<dyn EventLogTheme> {
    Arc::new(LookEventLogTheme { look })
}
