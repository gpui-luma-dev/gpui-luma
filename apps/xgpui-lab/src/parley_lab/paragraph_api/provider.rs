//! Comparisons that need the application's Parley plain-text layout provider.
use super::{FONT_SIZE, ParagraphApiPage, font};
use crate::{
    lab_controls::Choice,
    screen::{PanelShell, TextRole, text},
    theme::ColorVizLookExt,
};
use gpui::{Context, StyledText, div, prelude::*, px};
use xgpui_luma_look_radix::Look;
use xgpui_parley::{BaseDir, TextLayoutDirection, selectable_text, set_text_layout_direction, typeset};

const POLICIES: [(&str, TextLayoutDirection); 5] = [
    ("Auto", TextLayoutDirection::Auto),
    ("Auto or LTR", TextLayoutDirection::AutoOr(BaseDir::Ltr)),
    ("Auto or RTL", TextLayoutDirection::AutoOr(BaseDir::Rtl)),
    ("Fixed LTR", TextLayoutDirection::Fixed(BaseDir::Ltr)),
    ("Fixed RTL", TextLayoutDirection::Fixed(BaseDir::Rtl)),
];

const REPORT: &str = "Search hits for report in שלום עולם and مرحبا: open the link. Old price 40 € now 32 €.";
const PRICE: &str = "Report שלום עולם — original price 40 € — now 32 €";

fn options() -> Vec<String> {
    POLICIES.iter().map(|(label, _)| label.to_string()).collect()
}

pub(super) fn choice(look: &Look, cx: &mut Context<ParagraphApiPage>) -> Choice {
    Choice::new("plain-text-direction", "Plain text direction", look, options(), 0, cx, |_, index, cx| {
        set_text_layout_direction(POLICIES[index].1, cx);
    })
}

impl ParagraphApiPage {
    pub(in crate::parley_lab) fn reset_plain_direction(&self, cx: &mut gpui::App) {
        // This policy affects every plain label, including the navigation.
        if self.typeset_active {
            set_text_layout_direction(TextLayoutDirection::Auto, cx);
            self.plain_direction.sync(options(), 0, cx);
        }
    }

    pub(super) fn selection_panel(&mut self) -> PanelShell {
        let panel = PanelShell::new("Select and copy");
        if !self.typeset_active {
            return panel.child(text(
                &self.look,
                TextRole::Caption,
                "Run with --text-system=parley to select plain text and change its base direction.",
            ));
        }
        let wrapped = StyledText::new(REPORT);
        let cut = StyledText::new(PRICE);
        #[cfg(all(test, feature = "test-support"))]
        {
            self.selection_layouts = Some([wrapped.layout().clone(), cut.layout().clone()]);
        }
        let column = |label, width| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .w(px(width))
                .flex_none()
                .child(text(&self.look, TextRole::Label, label))
        };
        let specimen = || div().font(font()).text_size(FONT_SIZE).line_height(px(30.)).w_full();
        panel
            .subtitle(
                "Drag from 32 back into the Hebrew text and copy. The shortened price copies only the visible ends.",
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_6()
                    .child(column("Wrapped", 220.).child(specimen().child(selectable_text("search-report", wrapped))))
                    .child(
                        column("Middle ellipsis", 210.).child(
                            specimen()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_middle()
                                .child(selectable_text("report-price", cut)),
                        ),
                    ),
            )
    }

    pub(super) fn direction_panel(&self) -> PanelShell {
        let frame = || {
            div()
                .flex_1()
                .min_w_0()
                .px_2()
                .h(px(32.))
                .line_height(px(32.))
                .bg(self.look.chrome().content_background)
                .text_left()
                .font(font())
                .text_size(px(18.))
        };
        let row = || div().flex().items_center().gap_2();
        let heading = |label| div().flex_1().child(text(&self.look, TextRole::Label, label));
        PanelShell::new("Base direction")
            .subtitle(
                "Change plain text across the app. The reference stays left to right. Leaving this page restores Auto.",
            )
            .child(self.plain_direction.clone())
            .child(row().child(heading("Plain GPUI text")).child(heading("Explicit LTR")))
            .child(
                div().flex().flex_col().gap_1().children(
                    ["שמור", "42 קבצים", "Luma הגדרות", "42", "—", "", "Save…"]
                        .map(|sample| row().child(frame().child(sample)).child(frame().child(typeset(sample).ltr()))),
                ),
            )
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::parley_lab::{ParleyPage, application_text_system, paragraph_api::install_typeset};
    use gpui::{MouseButton, TestAppContext, TestDispatcher, point, size};

    #[test]
    fn reverse_drag_copies_logical_text_and_only_visible_price_fragments() {
        let backend = application_text_system().unwrap();
        let mut app = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend.clone());
        app.update(|cx| {
            xgpui_luma::init(cx).unwrap();
            install_typeset(backend.clone(), cx);
            xgpui_parley::install_text_layout(backend, cx);
        });
        let (lab, cx) = app.add_window_view(|_, cx| ParleyPage::new(crate::theme::default_look(), cx));
        cx.simulate_resize(size(px(1280.), px(2600.)));
        lab.update(cx, |lab, cx| lab.activate("Paragraph API".into(), cx));
        cx.run_until_parked();
        let page = lab.read_with(cx, |lab, _| lab.paragraph_api.clone());
        let [wrapped, cut] = page.read_with(cx, |page, _| page.selection_layouts.clone().unwrap());
        let mut copy = |from, to| {
            cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
            cx.simulate_mouse_move(to, MouseButton::Left, Default::default());
            cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
            cx.simulate_keystrokes("secondary-c");
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()).unwrap())
        };
        let start = REPORT.find('ל').unwrap();
        let end = REPORT.find("32").unwrap() + 2;
        let at = |index| wrapped.position_for_index(index).unwrap() + point(px(0.), wrapped.line_height() / 2.);
        assert!(at(start).y < at(end).y);
        assert_eq!(copy(at(end), at(start)), REPORT[start..end]);
        let shown = cut.wrapped_text();
        let (prefix, suffix) = shown.split_once('…').expect("middle cut");
        assert!(PRICE.starts_with(prefix) && PRICE.ends_with(suffix));
        assert!(!prefix.is_empty() && !suffix.is_empty());
        let bounds = cut.bounds();
        let edge = |x| point(x, bounds.center().y);
        assert_eq!(copy(edge(bounds.right() - px(0.1)), edge(bounds.left() + px(0.1))), format!("{prefix}{suffix}"));

        let report_start = |layout: &gpui::TextLayout| layout.position_for_index(0).unwrap().x - layout.bounds().left();
        let auto = report_start(&wrapped);
        let choice = page.read_with(cx, |page, _| page.plain_direction.clone());
        cx.update(|_, cx| choice.select(4, cx));
        cx.run_until_parked();
        let selected = |cx: &gpui::App| choice.selector.read(cx).selected_id().unwrap().to_string();
        assert_eq!(cx.update(|_, cx| selected(cx)), "4");
        let start_x =
            |page: &ParagraphApiPage, _: &gpui::App| report_start(&page.selection_layouts.as_ref().unwrap()[0]);
        assert_ne!(page.read_with(cx, start_x), auto);
        lab.update(cx, |lab, cx| lab.activate("Text Field".into(), cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| selected(cx)), "0");
        lab.update(cx, |lab, cx| lab.activate("Paragraph API".into(), cx));
        cx.run_until_parked();
        assert_eq!(page.read_with(cx, start_x), auto);
    }
}
