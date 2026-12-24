use std::sync::Arc;

use gpui::SharedString;
use xgpui_luma::style::PartRead;
use xgpui_luma::controls::textarea::TextAreaState;
use xgpui_luma::theme::StandardBoxScale;

use super::model::EventLogViewBuilder;
use super::theme::{EventLogColors, EventLogTheme, compose_event_log_look};

pub trait EventLogViewLookExt {
    fn event_log_view(&self, id: impl Into<SharedString>) -> EventLogViewBuilder;
}

struct LookEventLogTheme {
    look: Arc<crate::theme::Look>,
}
impl EventLogTheme for LookEventLogTheme {
    fn metrics(&self) -> xgpui_luma::theme::MetricTokens {
        self.look.metrics()
    }
    fn resolve_look(&self, rows: usize, scale: &StandardBoxScale, focused: bool) -> super::theme::EventLogLook {
        use crate::theme::ColorVizLookExt;
        let textarea_style = self
            .look
            .textarea_theme()
            .resolve_style(TextAreaState { focused, focus_visible: focused, ..Default::default() }, true);
        let textarea = textarea_style.root();
        compose_event_log_look(
            EventLogColors {
                background: textarea.color("background"),
                foreground: textarea.color("foreground"),
                border: textarea.color("border"),
                placeholder: textarea.color("placeholder"),
            },
            self.look.typography_scale(crate::theme::TextSize::Xs),
            textarea.font_family_name().to_string(),
            rows,
            scale,
            textarea.number("border_width"),
        )
    }
}
pub fn look_event_log_theme(look: Arc<crate::theme::Look>) -> Arc<dyn EventLogTheme> {
    Arc::new(LookEventLogTheme { look })
}
impl EventLogViewLookExt for Arc<crate::theme::Look> {
    fn event_log_view(&self, id: impl Into<SharedString>) -> EventLogViewBuilder {
        use crate::theme::ColorVizLookExt;
        EventLogViewBuilder::with_parts(id, look_event_log_theme(self.clone()), self.scrollbar_template())
    }
}
