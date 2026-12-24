//! Lab page: Parley text fields and text areas, on six screens. In the
//! standalone Parley window each screen is one of the window's own tabs; in
//! XGPUI Lab's "Text Field" tab a tab bar on the page chooses them.
use crate::language::LabLabel as _;
use std::sync::Arc;

use gpui::{Context, Entity, EntityInputHandler, Font, FontFallbacks, Render, Window, div, prelude::*, px};
use xgpui_luma::controls::{
    button as radix_button,
    tabs::{Tabs, TabsItem},
};
use xgpui_luma_look_radix::{self as radix, Look};

use super::{ParleyTextField, ParleyTextFieldEvent};
use crate::screen::{Hero, LabScreen, PanelShell, TextRole, properties, text};

/// Index of the field that starts disabled.
const DISABLED: usize = 1;
/// Index of the field with a digits-only validator.
const DIGITS: usize = 2;
/// Index of the compact search field.
const SEARCH: usize = 3;
/// Index of the long text area, filled with [`long_text`].
const LONG_AREA: usize = 11;

/// A screen of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    Fields,
    Composition,
    RightToLeft,
    TextAreas,
    Scrolling,
    States,
}

impl Screen {
    /// (screen, id, label); the label is also the screen's tab in the standalone window.
    pub(crate) const ALL: [(Self, &'static str, &'static str); 6] = [
        (Self::Fields, "fields", "Text Fields"),
        (Self::Composition, "composition", "Composition"),
        (Self::RightToLeft, "rtl", "Text Right-to-left"),
        (Self::TextAreas, "areas", "Text Areas"),
        (Self::Scrolling, "scrolling", "Text Scrolling"),
        (Self::States, "states", "Text States"),
    ];

    fn from_id(id: &str) -> Self {
        Self::ALL.iter().find(|(_, key, _)| *key == id).map_or(Self::Fields, |(screen, ..)| *screen)
    }

    fn title(self) -> &'static str {
        Self::ALL.iter().find(|(screen, ..)| *screen == self).map_or("", |(_, _, label)| label)
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Fields => {
                "Left/Right move visually; Alt moves by word; Home/End go to the ends. Backspace removes whole \
                 characters. Double-click selects a word, triple-click all. Enter submits. Cmd/Ctrl-Z undoes \
                 a run of typing or deleting; Cmd/Ctrl-Shift-Z redoes."
            }
            Self::Composition => {
                "On a U.S. Mac keyboard, press Option-E in A, click B and type e. B should contain e without an accent. With a Japanese IME, start a phrase in A, click B before committing and type a. The phrase should stay in A."
            }
            Self::RightToLeft => {
                "Right-to-left text starts at the right edge; Left/Right still move visually. In the text area \
                 each line has its own direction. Selection is logical, so across a change of direction it can \
                 show in pieces."
            }
            Self::TextAreas => {
                "Enter adds a line break; Up/Down move by line and keep the column; Home/End go to the line's \
                 ends; Cmd-Up/Down on macOS and Ctrl-Home/End elsewhere go to the start or end."
            }
            Self::Scrolling => {
                "Long field: the caret scrolls into view; press inside and drag past the right edge, then hold \
                 still: it keeps scrolling and selecting. Long area: the wheel or trackpad scrolls; press inside \
                 and drag below the bottom edge, then hold still: it keeps scrolling, faster the further out."
            }
            Self::States => {
                "The button toggles the disabled field; its size must not change. Type a letter in the digits \
                 field for the invalid state. The search field is compact with an icon; Escape clears it."
            }
        }
    }
}

/// (label, initial value, placeholder, text area rows, screen)
pub(crate) const FIELDS: [(&str, &str, &str, Option<usize>, Screen); 14] = [
    ("Empty", "", "Type here; try an IME, emoji or Hebrew", None, Screen::Fields),
    ("Disabled (toggle above)", "Not editable while disabled", "", None, Screen::States),
    ("Digits only (validator; type a letter for the invalid state)", "12345", "", None, Screen::States),
    ("Search: compact, prefix icon, Escape clears", "", "Search", None, Screen::States),
    ("Latin, combining marks and emoji", "office café e\u{301} 👍🏽 🇮🇹 done", "", None, Screen::Fields),
    ("Hebrew (right-to-left base)", "שלום עולם 123 office", "", None, Screen::RightToLeft),
    ("Arabic (right-to-left base)", "مرحبا بالعالم 456", "", None, Screen::RightToLeft),
    (
        "Long text (scrolls to follow the caret)",
        "The quick brown fox jumps over the lazy dog, then keeps going past the end of the field so the caret has to scroll.",
        "",
        None,
        Screen::Scrolling,
    ),
    ("Text area: empty", "", "Several lines; Enter adds a line break", Some(4), Screen::TextAreas),
    (
        "Text area: wrapping and line breaks",
        "The quick brown fox jumps over the lazy dog. Long lines wrap at the area's width, \
         and Up/Down keep the caret's column.\nA hard line break starts this line.\n\n\
         An empty line came before this one; keep typing to scroll the area.",
        "",
        Some(4),
        Screen::TextAreas,
    ),
    (
        "Text area: Hebrew, Arabic and English",
        "שלום עולם, this line mixes directions 123.\nمرحبا بالعالم and some English words that wrap across lines.\n\
         office café 👍🏽",
        "",
        Some(4),
        Screen::RightToLeft,
    ),
    ("Text area: long (60 lines)", "", "", Some(6), Screen::Scrolling),
    ("Field A", "", "Start composing here", None, Screen::Composition),
    ("Field B", "", "Click here and type", None, Screen::Composition),
];

/// Sixty numbered lines, some long enough to wrap, for the long text area.
fn long_text() -> String {
    (1..=60)
        .map(|line| {
            if line % 5 == 0 {
                format!("Line {line}: a longer line that wraps at the area's width, to mix soft and hard breaks.")
            } else {
                format!("Line {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn font() -> Font {
    let mut font = gpui::font("IBM Plex Sans");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec!["Noto Sans Hebrew".into(), "Noto Sans Arabic".into()]));
    font
}

pub struct TextFieldPage {
    look: Arc<Look>,
    pub(crate) fields: Vec<Entity<ParleyTextField>>,
    /// Toggles the "Disabled" field.
    toggle: Entity<radix_button::Button>,
    clear: Entity<radix_button::Button>,
    /// Chooses the screen in XGPUI Lab; the standalone window uses its own tabs.
    tabs: Option<Entity<Tabs>>,
    pub(crate) screen: Screen,
    last_event: String,
}

impl TextFieldPage {
    /// Fields draw with `look`, the application's active look. `invert_colors`
    /// swaps their text and background for contrast (the standalone window), and
    /// `tab_bar` adds a bar to choose screens (XGPUI Lab).
    pub fn new(look: Arc<Look>, invert_colors: bool, tab_bar: bool, cx: &mut Context<Self>) -> Self {
        let fields: Vec<_> = FIELDS
            .iter()
            .enumerate()
            .map(|(index, (label, value, placeholder, rows, _))| {
                let label = *label;
                let builder = radix::ParleyTextField::new(format!("parley-text-field-{index}"))
                    .look(&look)
                    .surface()
                    .font(font())
                    .full_width(true)
                    .value(*value)
                    .placeholder(crate::language::ui(*placeholder))
                    .aria_label(crate::language::ui(label))
                    .enabled(index != DISABLED)
                    .invert_colors(invert_colors)
                    .on_event(cx, move |this: &mut Self, event, cx| {
                        this.last_event = match event {
                            ParleyTextFieldEvent::ValueChanged { value } => format!("{label}: changed to {value:?}"),
                            ParleyTextFieldEvent::Submit { value } => format!("{label}: submitted {value:?}"),
                            ParleyTextFieldEvent::Commit { value } => format!("{label}: committed {value:?}"),
                            ParleyTextFieldEvent::FocusChanged { focused } => format!("{label}: focused {focused}"),
                            // Hover is too noisy for the last-event line.
                            ParleyTextFieldEvent::HoverChanged { .. } => return,
                            _ => return,
                        };
                        cx.notify();
                    });
                let builder = match index {
                    LONG_AREA => builder.value(long_text()),
                    DIGITS => builder.validator(Arc::new(|text: &str| text.chars().all(|ch| ch.is_ascii_digit()))),
                    SEARCH => builder.compact().prefix_icon(lucide_svg_static::Icon::Search).clean_on_escape(true),
                    _ => builder,
                };
                match rows {
                    Some(rows) => builder.rows(*rows),
                    None => builder,
                }
                .spawn(cx)
            })
            .collect();
        let toggle = radix::Button::new("parley-text-field-toggle-enabled")
            .look(look.as_ref())
            .outline()
            .lab_label("Enable / disable")
            .on_activate(cx, |this: &mut Self, cx| {
                let field = this.fields[DISABLED].clone();
                field.update(cx, |field, cx| field.set_enabled(!field.is_enabled(), cx));
            })
            .spawn(cx);
        // Unmarking doesn't change the string, so ValueChanged alone misses it.
        for (field, spec) in fields.iter().zip(FIELDS) {
            if spec.4 == Screen::Composition {
                cx.observe(field, |page: &mut Self, _, cx| {
                    if page.screen == Screen::Composition {
                        cx.notify();
                    }
                })
                .detach();
            }
        }
        let clear = radix::Button::new("parley-clear-composition")
            .look(look.as_ref())
            .outline()
            .lab_label("Clear fields")
            .on_activate(cx, |page: &mut Self, cx| {
                for (field, spec) in page.fields.iter().zip(FIELDS) {
                    if spec.4 == Screen::Composition {
                        field.update(cx, |field, cx| field.set_value("", cx));
                    }
                }
            })
            .spawn(cx);
        let tabs = tab_bar.then(|| {
            radix::Tabs::new("parley-text-field-screens")
                .look(look.as_ref())
                .line()
                .items(Screen::ALL.iter().map(|(_, id, label)| TabsItem::new(*id).label(crate::language::ui(*label))))
                .active(Screen::ALL[0].1)
                .on_selection_changed(cx, |this: &mut Self, id, _, cx| {
                    this.screen = Screen::from_id(id);
                    cx.notify();
                })
                .spawn(cx)
        });
        Self { look, fields, toggle, clear, tabs, screen: Screen::Fields, last_event: "No events yet".into() }
    }

    pub(crate) fn set_screen(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        cx.notify();
    }
}

/// The handler supplies UTF-16 offsets, including for text after an emoji.
#[derive(Debug, PartialEq)]
struct Composition {
    focused: bool,
    marked: String,
    committed: String,
}

impl Composition {
    fn read(field: &Entity<ParleyTextField>, window: &mut Window, cx: &mut gpui::App) -> Self {
        field.update(cx, |field, cx| {
            let mut committed = field.value();
            let mut marked = String::new();
            if let Some(range) = field.marked_text_range(window, cx) {
                let mut units: Vec<_> = committed.encode_utf16().collect();
                marked = String::from_utf16_lossy(&units[range.clone()]);
                units.drain(range);
                committed = String::from_utf16_lossy(&units);
            }
            Self { focused: field.is_focused(), marked, committed }
        })
    }

    fn readout(self, look: &Look) -> gpui::Div {
        let row = |label, value: String| {
            div().flex().gap_2().child(text(look, TextRole::Label, label).w(px(148.)).flex_none()).child(
                TextRole::Value
                    .apply(look, div().flex_1().min_w_0().overflow_wrap_anywhere())
                    .child(if value.is_empty() { "—".to_owned() } else { value }),
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div().flex().gap_2().child(text(look, TextRole::Label, "Focus").w(px(148.)).flex_none()).child(text(
                    look,
                    TextRole::Field,
                    if self.focused { "Active" } else { "Inactive" },
                )),
            )
            .child(row("Marked text", self.marked))
            .child(row("Committed text", self.committed))
    }
}

impl Render for TextFieldPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let support = window.text_system().paragraph_support();
        if !support.supports_layout() {
            return LabScreen::new("parley-fields", self.look.clone()).crumb("xgpui-parley", "Text Field").title("Text Field")
                .lede("Explore editable text fields, text areas and mixed-direction input.")
                .hero(Hero::full(div().flex().flex_col().gap_2().child(text(&self.look,TextRole::Name,"Paragraph layout unavailable")).child(text(&self.look,TextRole::Caption,
                    "These controls use GPUI’s paragraph API, which this text backend doesn't support. Relaunch the application with the Parley text system to edit the samples."))))
                .caption("Current application backend: no paragraph support")
                .section_panel(PanelShell::new("Launch command").child(text(&self.look,TextRole::Value,"cargo run -p xgpui-lab -- --text-system=parley")))
                .note("The shaping, line layout and paragraph previews use an isolated Parley engine and remain available on the native backend.")
                .into_any_element();
        }
        let screen = self.screen;
        let rows = self.fields.iter().zip(FIELDS).filter(|(_, field)| field.4 == screen).map(|(field, (label, ..))| {
            let row =
                div().flex().flex_col().gap_1().child(text(&self.look, TextRole::Label, label)).child(
                    div().debug_selector(move || label.to_owned()).w_full().max_w(px(600.)).child(field.clone()),
                );
            if screen == Screen::Composition {
                return row.child(Composition::read(field, window, cx).readout(&self.look));
            }
            let state = field.read(cx);
            let (anchor, caret) = state.selection();
            let status = match state.layout_error() {
                Some(error) => format!("Layout error: {error}"),
                None => format!(
                    "{}{} bytes · anchor {} {:?} · caret {} {:?} · scroll {:.0}px",
                    if state.is_invalid() { "invalid · " } else { "" },
                    state.value().len(),
                    anchor.byte_index,
                    anchor.affinity,
                    caret.byte_index,
                    caret.affinity,
                    f32::from(state.scroll()),
                ),
            };
            row.child(text(&self.look, TextRole::Value, status))
        });
        let mut page = LabScreen::new("parley-fields", self.look.clone())
            .crumb("xgpui-parley", "Text Field")
            .title("Text Field")
            .lede("Explore editable text fields, text areas and mixed-direction input.")
            .hero(Hero::full(div().id("parley-text-field-page").flex().flex_col().gap_4().children(rows)))
            .caption(format!(
                "{} · {}",
                screen.title(),
                if support.supports_bidi() {
                    "bidirectional paragraphs (Parley)"
                } else {
                    "native fallback paragraphs: right-to-left lines align right; mixed text keeps the native line order"
                }
            ))
            .note(screen.hint());
        if screen == Screen::Composition {
            page = page.action(self.clear.clone());
        } else {
            page = page.section_panel(
                PanelShell::new("Events / live")
                    .child(properties(&self.look, [("Last event", self.last_event.clone())])),
            );
        }
        if let Some(tabs) = &self.tabs {
            page = page.control(tabs.read(cx).tab_list());
        }
        if screen == Screen::States {
            page = page.action(self.toggle.clone());
        }
        page.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, Entity, EntityInputHandler, Render, TestAppContext, TestDispatcher, VisualTestContext, Window, div,
        point, px, size,
    };

    use super::*;

    /// Draws the lab page; reports whether its first field was laid out, and
    /// whether it tried and failed.
    fn page_lays_out_fields(parley: bool) -> (bool, bool) {
        let mut cx = if parley {
            let backend = crate::parley_lab::Engine::new().unwrap().backend.clone();
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend)
        } else {
            TestAppContext::single()
        };
        cx.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let window =
            cx.open_window(size(px(600.0), px(900.0)), move |_, cx| TextFieldPage::new(look, false, false, cx));
        let page = window.root(&mut cx).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        visual.run_until_parked();
        let page = page.clone();
        visual.draw(point(px(0.0), px(0.0)), size(px(600.0), px(900.0)), move |_, _| {
            div().size_full().child(page.clone())
        });
        window
            .update(&mut cx, |page, _, cx| {
                let field = page.fields[0].read(cx);
                (field.is_laid_out(), field.layout_error().is_some())
            })
            .unwrap()
    }

    #[test]
    fn lab_page_edits_on_parley_and_on_the_native_text_system() {
        assert_eq!(page_lays_out_fields(true), (true, false), "on Parley, the fields are live");
        // xgpui#325 A4: native backends lay out left-to-right paragraphs.
        assert_eq!(page_lays_out_fields(false), (true, false), "on the native text system, the fields are live too");
    }

    /// Opens the lab page on Parley at `screen` and reports which fields were laid
    /// out, plus whether the long text area can scroll.
    fn screen_layout(screen: Screen) -> (Vec<usize>, bool) {
        let backend = crate::parley_lab::Engine::new().unwrap().backend.clone();
        let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
        cx.update(|cx| xgpui_luma::init(cx).unwrap());
        let look = crate::theme::default_look();
        let window = cx.open_window(size(px(600.0), px(1200.0)), move |_, cx| {
            let mut page = TextFieldPage::new(look, false, false, cx);
            page.screen = screen;
            page
        });
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        visual.run_until_parked();
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
        window
            .update(&mut cx, |page, _, cx| {
                let shown = (0..page.fields.len()).filter(|index| page.fields[*index].read(cx).is_laid_out()).collect();
                let long = page.fields[LONG_AREA].read(cx);
                let scrolls = long.max_scroll() > px(0.0);
                (shown, scrolls)
            })
            .unwrap()
    }

    #[test]
    fn switching_fields_finishes_composition_without_transferring_it() {
        for parley in [true, false] {
            let mut app = if parley {
                let backend = crate::parley_lab::application_text_system().unwrap();
                TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend)
            } else {
                TestAppContext::single()
            };
            app.update(|cx| xgpui_luma::init(cx).unwrap());
            let (page, cx) = app.add_window_view(|_, cx| {
                let mut page = TextFieldPage::new(crate::theme::default_look(), false, false, cx);
                page.screen = Screen::Composition;
                page
            });
            cx.simulate_resize(size(px(900.), px(1100.)));
            cx.run_until_parked();
            let [a, b] = page.read_with(cx, |page, _| {
                ["Field A", "Field B"]
                    .map(|label| page.fields[FIELDS.iter().position(|spec| spec.0 == label).unwrap()].clone())
            });
            let click = |cx: &mut VisualTestContext, label| {
                let center = cx.debug_bounds(label).unwrap().center();
                cx.simulate_click(center, Default::default());
                cx.run_until_parked();
            };
            click(cx, "Field A");
            cx.simulate_input("🌸");
            cx.update(|window, cx| {
                a.update(cx, |field, cx| field.replace_and_mark_text_in_range(None, "にほん", None, window, cx));
            });
            cx.run_until_parked();
            let read = |cx: &mut VisualTestContext, field: &Entity<ParleyTextField>| {
                cx.update(|window, cx| Composition::read(field, window, cx))
            };
            assert_eq!(read(cx, &a), Composition { focused: true, marked: "にほん".into(), committed: "🌸".into() });
            click(cx, "Field B");
            cx.simulate_input("a");
            cx.run_until_parked();
            assert_eq!(
                read(cx, &a),
                Composition { focused: false, marked: String::new(), committed: "🌸にほん".into() }
            );
            assert_eq!(read(cx, &b), Composition { focused: true, marked: String::new(), committed: "a".into() });
        }
    }

    #[test]
    fn each_screen_shows_only_its_own_fields() {
        for (screen, ..) in Screen::ALL {
            let expected: Vec<usize> = (0..FIELDS.len()).filter(|index| FIELDS[*index].4 == screen).collect();
            assert!(!expected.is_empty(), "{screen:?} has fields");
            let (shown, scrolls) = screen_layout(screen);
            assert_eq!(shown, expected, "{screen:?}");
            assert_eq!(
                scrolls,
                screen == Screen::Scrolling,
                "{screen:?}: the long area is on Text Scrolling and scrolls"
            );
        }
    }

    /// Each look crate's builder spawns a control that lays out and paints on Parley, as a one-line field and as an
    /// area.
    #[test]
    fn both_look_crates_builders_spawn_fields_and_areas_that_paint() {
        struct Host(Vec<Entity<ParleyTextField>>);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().w(px(400.0)).children(self.0.clone())
            }
        }
        let backend = crate::parley_lab::Engine::new().unwrap().backend.clone();
        let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, backend);
        cx.update(|cx| xgpui_luma::init(cx).unwrap());
        let shadcn_look =
            xgpui_luma_look_shadcn::ShadcnLook::from_css_str(xgpui_luma_look_shadcn::FALLBACK_CSS).unwrap();
        let window = cx.open_window(size(px(400.0), px(600.0)), move |_, cx| {
            let fields = vec![
                radix::ParleyTextField::new("radix-line").value("hello").spawn(cx),
                radix::ParleyTextField::new("radix-area").value("hello").rows(3).spawn(cx),
                xgpui_luma_look_shadcn::ParleyTextField::new("shadcn-line")
                    .look(&shadcn_look)
                    .value("hello")
                    .spawn(cx),
                xgpui_luma_look_shadcn::ParleyTextField::new("shadcn-area")
                    .look(&shadcn_look)
                    .value("hello")
                    .rows(3)
                    .spawn(cx),
            ];
            Host(fields)
        });
        let host = window.root(&mut cx).unwrap();
        let mut visual = VisualTestContext::from_window(window.into(), &cx);
        let drawn = host.clone();
        visual.draw(point(px(0.0), px(0.0)), size(px(400.0), px(600.0)), move |_, _| div().child(drawn));
        let painted: Vec<bool> =
            visual.update(|_, cx| host.read(cx).0.iter().map(|field| field.read(cx).is_laid_out()).collect());
        assert_eq!(painted, [true; 4]);
    }
}
