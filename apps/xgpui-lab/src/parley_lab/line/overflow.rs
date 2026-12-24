//! Use the active window's plain-text backend, independently of the raster preview.
use super::*;
use crate::screen::{TextRole, text};

const WORD: &str = "Aktualisierungsbenachrichtigungen";
const MODES: [(&str, OverflowWrap); 3] = [
    ("Normal", OverflowWrap::Normal),
    ("Anywhere", OverflowWrap::Anywhere),
    ("BreakWord", OverflowWrap::BreakWord),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Measurement {
    label: Size<Pixels>,
    rows: usize,
    provider: bool,
}

impl LinePage {
    pub(super) fn overflow_panel(&self, cx: &Context<Self>) -> PanelShell {
        let look = &self.look;
        let mut panel = PanelShell::new("Overflow wrapping")
            .subtitle("The same German label has 199 px beside a value. Compare its measured box and row count.");
        for (index, (name, mode)) in MODES.into_iter().enumerate() {
            let word = StyledText::new(WORD);
            let layout = word.layout().clone();
            let label = div()
                .id(SharedString::from(format!("wrap-{name}")))
                .debug_selector(move || format!("wrap-{name}"))
                .w(px(199.))
                .flex_none()
                .bg(look.interaction_colors().hovered)
                .child(word);
            let label = match mode {
                OverflowWrap::Normal => label.overflow_wrap_normal(),
                OverflowWrap::Anywhere => label.overflow_wrap_anywhere(),
                OverflowWrap::BreakWord => label.overflow_wrap_break_word(),
            };
            let owner = cx.entity();
            let specimen = div()
                .flex()
                .items_start()
                .gap_2()
                .flex_none()
                .w_full()
                .font_family("IBM Plex Sans")
                .text_size(px(20.))
                .line_height(px(28.))
                .child(label)
                .child(
                    div()
                        .px_1()
                        .bg(look.resolve_role(radix::SemanticRole::Soft).hsla())
                        .text_color(look.resolve_role(radix::SemanticRole::SoftForeground).hsla())
                        .child(crate::language::display("Value")),
                )
                .on_children_prepainted(move |bounds, _, cx| {
                    let measurement = Measurement {
                        label: bounds[0].size,
                        rows: layout.wrapped_text().lines().count(),
                        provider: layout.selection_for_range(0..0).is_some(),
                    };
                    owner.update(cx, |page, cx| {
                        if page.overflow[index] != Some(measurement) {
                            page.overflow[index] = Some(measurement);
                            cx.notify();
                        }
                    });
                });
            let mut heading = div()
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap_3()
                .child(text(look, TextRole::Field, name).w(px(108.)));
            if let Some(m) = self.overflow[index] {
                heading = heading.child(crate::screen::readout(
                    look,
                    [
                        ("", format!("{:.0} × {:.0} px", f32::from(m.label.width), f32::from(m.label.height))),
                        ("Visual rows", m.rows.to_string()),
                    ],
                ));
            }
            panel = panel.child(div().flex().flex_col().gap_1().child(heading).child(specimen));
        }
        match self.overflow[0] {
            Some(m) if m.provider => panel.footer("Parley keeps the word intact in Normal. Anywhere and BreakWord split it. Run with --text-system=native to compare."),
            Some(_) => panel.footer("Native text breaks the word in all three modes. Run with --text-system=parley to compare."),
            None => panel,
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn fixed_label_compares_provider_and_flat_wrapping() {
        for provider in [true, false] {
            let engine = Engine::new().unwrap();
            let mut app = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, engine.backend.clone());
            app.update(|cx| {
                xgpui_luma::init(cx).unwrap();
                if provider {
                    xgpui_parley::install_text_layout(engine.backend.clone(), cx);
                }
            });
            let (page, cx) = app.add_window_view(|_, cx| LinePage::new(engine, crate::theme::default_look(), cx));
            for (width, rem) in [(1200., 16.), (650., 24.)] {
                cx.update(|window, _| window.set_rem_size(px(rem)));
                cx.simulate_resize(size(px(width), px(2000.)));
                cx.run_until_parked();
                let measurements = page.read_with(cx, |page, _| page.overflow.map(Option::unwrap));
                for (index, m) in measurements.iter().enumerate() {
                    assert_eq!(m.provider, provider);
                    assert_eq!(m.label.width, px(199.));
                    assert_eq!(m.rows == 1, provider && index == 0, "{measurements:?}");
                    assert_eq!(m.label.height, px(28. * m.rows as f32));
                }
                assert_eq!(measurements[1], measurements[2]);
            }
        }
    }
}
