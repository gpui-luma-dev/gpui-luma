use std::sync::Arc;

use gpui_luma::controls::table::{StyledTable, TableTheme, table_template_with_theme};

use crate::look::ShadcnLook;

/// The Shadcn table: frame, header and rows from `.lss` (`style/table.lss`); the drag preview is the look's
/// `.lss` drag preview.
struct ShadcnTableTheme {
    theme: ShadcnLook,
    styled: StyledTable,
}

impl TableTheme for ShadcnTableTheme {
    fn drag_style(&self) -> Arc<gpui_luma::style::lss::Resolved> {
        super::drag::drag_style(&self.theme)
    }

    fn drag_geometry(&self) -> gpui_luma::controls::table::TableGeometry {
        self.styled.drag_geometry()
    }

    fn style(&self) -> gpui_luma::style::StyleBinding {
        self.styled.binding()
    }

    fn metrics(&self) -> gpui_luma::theme::MetricTokens {
        self.theme.mode_tokens().metrics_for(self.theme.size())
    }
}

pub fn table_theme(theme: ShadcnLook) -> Arc<dyn TableTheme> {
    let size = theme.size();
    let style = theme.clone();
    let binding = gpui_luma::style::StyleBinding::new(
        "table",
        gpui_luma::style::ThemeSource::Live(Arc::new(move || style.style_theme())),
    );
    let binding = if size != crate::ShadcnSize::Md {
        binding.attr("size", size.key())
    } else {
        binding
    };
    Arc::new(ShadcnTableTheme { theme, styled: StyledTable::new(binding) })
}

pub fn table_template(theme: ShadcnLook) -> Arc<dyn gpui_luma::controls::table::TableTemplate> {
    table_template_with_theme(table_theme(theme))
}
