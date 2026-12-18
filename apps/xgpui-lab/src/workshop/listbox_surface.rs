//! The SDK listbox on the design surface page (issue #393). The SDK owns the listbox's state, input and
//! scrolling, and draws its surface and rows from `listbox.lss` (`ThemedListBoxTemplate`, #397); looks can supply
//! their own `ListBoxTemplate`. The page draws the SDK's, in the theme it binds. Design mode pins the picked
//! states on the surface and the first row; each State matrix cell draws a short list.

use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, App, Context, Div, ElementId, Entity, SharedString, Stateful, Subscription, Window, div,
    prelude::*, px,
};
use xgpui_luma::controls::listbox::{
    ListBoxBuilder, ListBoxControl, ListBoxDragLook, ListBoxFlow, ListBoxInput, ListBoxItemState, ListBoxMotion,
    ListBoxRenderModel, ListBoxRowRenderModel, ListBoxSnapshot, ListBoxState, ListBoxTemplate, SelectionMode,
    StyledListBox, ThemedListBoxTemplate, ListBoxVirtualization,
};
use xgpui_luma::style::PartRead;
use xgpui_luma::style::lss::{PartId, Resolved, Theme};
use xgpui_luma::style::{StyleBinding, ThemeSource};

use super::surface_control::{OnSurfaceEvent, StateSet, SurfaceControl, SurfaceEvent};
use super::surface_page::ControlSide;
use crate::theme::Look;
use crate::lab_controls::{Choice, labels};
use super::choice_labels::{language_picker, messages};
use super::selection_surface::quality_labels;
use xgpui_luma::prelude::Label;
use xgpui_luma_l10n::Localizer;

struct Item {
    key: &'static str,
    label: Label,
}

fn items(descriptions: bool) -> ListBoxSnapshot<Item, &'static str> {
    let [high, standard, original, saver] = quality_labels(descriptions);
    ListBoxSnapshot::try_with_enabled(
        [
            Item { key: "high", label: high },
            Item { key: "automatic", label: Label::new(messages::msg_automatic()) },
            Item { key: "standard", label: standard },
            Item { key: "original", label: original },
            Item { key: "data-saver", label: saver },
        ],
        |item| item.key,
        |item| item.key != "original",
    )
    .expect("unique quality keys")
}

const WIDTH: f32 = 240.;
const ROW_GAP: f32 = 2.;
const FLOW: ListBoxFlow = ListBoxFlow::VerticalContent { viewport_height: 130., gap: ROW_GAP };

fn styled(theme: &Theme) -> StyledListBox {
    StyledListBox::new(StyleBinding::new("listbox", ThemeSource::Fixed(theme.clone())))
}

fn item_id(key: &&'static str) -> ElementId {
    (*key).into()
}

/// A row's chrome in fixed states, from its resolved style's `row` part: the pinned first row and the matrix
/// cells' rows.
fn fixed_row(resolved: Arc<Resolved>, id: impl Into<ElementId>) -> Stateful<Div> {
    let row = resolved.part(PartId::new("row"));
    let font_family = row.font_family_name();
    div()
        .id(id)
        .bg(row.color("background"))
        .text_color(row.color("foreground"))
        .text_size(px(row.font_size().unwrap_or(14.0)))
        .line_height(px(row.line_height().unwrap_or(20.0)))
        .font_weight(row.font_weight())
        .border(px(row.number("border_width")))
        .border_color(row.color("border"))
        .rounded(px(row.number("radius")))
        .px(px(row.number("padding_x")))
        .when(!font_family.is_empty(), |row| row.font_family(font_family))
}

/// A row's resolved style in picked states.
fn picked_row(styled: &StyledListBox, states: &StateSet) -> Arc<Resolved> {
    let state = ListBoxItemState { selected: states.has("selected"), active: true, enabled: !states.has("disabled") };
    styled.resolve_row(state, states.has("focused"), states.has("hover"), states.has("pressed"))
}

/// The SDK's listbox chrome (`ThemedListBoxTemplate`, from `listbox.lss`); in Design mode the picked states draw on
/// the surface and the first row.
struct PageTemplate {
    themed: ThemedListBoxTemplate,
    pinned: Option<StateSet>,
}

impl ListBoxTemplate for PageTemplate {
    fn render(&self, model: &ListBoxRenderModel, cx: &mut App) -> Stateful<Div> {
        let surface = self.themed.render(model, cx);
        let Some(states) = &self.pinned else {
            return surface;
        };
        let picked = self.themed.styled().resolve_surface(!states.has("disabled"), states.has("focused"));
        let picked = picked.root();
        surface.bg(picked.color("background")).border_color(picked.color("border"))
    }

    fn render_row(&self, model: &ListBoxRowRenderModel, cx: &mut App) -> Stateful<Div> {
        match &self.pinned {
            Some(states) if model.id == item_id(&"high") => {
                fixed_row(picked_row(self.themed.styled(), states), model.id.clone())
                    .w_full()
                    .when(!model.content_sized, |row| row.h_full())
            }
            _ => self.themed.render_row(model, cx),
        }
    }

    fn drag_look(&self) -> ListBoxDragLook {
        self.themed.drag_look()
    }

    fn motion_defaults(&self) -> ListBoxMotion {
        self.themed.motion_defaults()
    }
}

/// What the live listbox reports, as log lines.
struct ListBoxLine(String);

/// The live listbox: the SDK control and the page's template, in the theme last bound.
struct ListBoxHost {
    list: ListBoxControl<Self, Item, &'static str>,
    theme: Option<Theme>,
    pinned: Option<StateSet>,
    enabled: bool,
}

impl gpui::EventEmitter<ListBoxLine> for ListBoxHost {}

impl ListBoxHost {
    fn new(cx: &mut Context<Self>) -> Self {
        let state = ListBoxState::from_snapshot(items(true), SelectionMode::SingleRequired);
        let list = ListBoxControl::new_with_labels(state, Self::on_input, item_id, |item| item.label.clone(), cx)
            .virtualization(ListBoxVirtualization::Measured { estimated_height: 48., overscan: 1 });
        cx.observe_global::<Localizer>(|host, cx| {
            host.list.invalidate_measurements(None, cx);
        })
        .detach();
        Self { list, theme: None, pinned: None, enabled: true }
    }

    fn on_input(&mut self, input: ListBoxInput<&'static str>, _: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        let update = self.list.apply(input, cx);
        for event in update.events {
            cx.emit(ListBoxLine(format!("{event:?}")));
        }
        cx.notify();
    }
}

impl Render for ListBoxHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(theme) = self.theme.clone() else {
            return div().into_any_element();
        };
        let template = PageTemplate { themed: ThemedListBoxTemplate::new(styled(&theme)), pinned: self.pinned.clone() };
        let style = template.themed.styled();
        let list = ListBoxBuilder::from_control(
            "workshop-sdk-listbox",
            &mut self.list,
            FLOW.layout((0., 0.)),
            |surface, item, _| surface.px_2().py_1().children(item.label.as_ref().map(|label| style.label(label))),
        )
        .flow(FLOW, (0., 0.))
        .aria_label(messages::msg_select_quality())
        .build(&template, window, cx);
        div().debug_selector(|| "workshop-sdk-listbox".into()).w_full().child(list).into_any_element()
    }
}

pub(super) struct ListBoxSurface {
    host: Entity<ListBoxHost>,
    language: Choice,
    content: Choice,
}

impl ListBoxSurface {
    pub(super) fn make(look: &Arc<Look>, cx: &mut Context<ControlSide>) -> Box<dyn SurfaceControl> {
        let language = language_picker("listbox", look, cx);
        let host = cx.new(ListBoxHost::new);
        let list = host.clone();
        let content = Choice::new(
            "listbox-content",
            "Content",
            look,
            labels(&["Label only", "Label + description"]),
            1,
            cx,
            move |_, index, cx| {
                list.update(cx, |host, cx| {
                    let update = host.list.state.replace_snapshot(items(index == 1));
                    host.list.handle_update(&update, cx);
                });
                cx.notify();
            },
        );
        Box::new(Self { host, language, content })
    }
}

impl SurfaceControl for ListBoxSurface {
    fn title(&self) -> &'static str {
        "ListBox"
    }

    fn view(&self) -> AnyView {
        self.host.clone().into()
    }

    fn options(&self) -> Option<AnyElement> {
        Some(self.language.clone().into_any_element())
    }

    fn design_options(&self) -> Option<AnyElement> {
        Some(self.content.clone().into_any_element())
    }

    /// Drag the stage width to exercise wrapping inside the measured viewport.
    fn stage_width(&self) -> Option<f32> {
        Some(WIDTH)
    }

    fn bind(&self, theme: Theme, pinned: Option<&StateSet>, cx: &mut App) {
        self.host.update(cx, |host, cx| {
            host.theme = Some(theme);
            host.pinned = pinned.cloned();
            host.list.invalidate_measurements(None, cx);
        });
    }

    fn set_enabled(&self, enabled: bool, cx: &mut App) {
        self.host.update(cx, |host, cx| {
            host.enabled = enabled;
            cx.notify();
        });
    }

    fn template_states(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn subscribe(&self, cx: &mut Context<ControlSide>, on_event: OnSurfaceEvent) -> Subscription {
        cx.subscribe(&self.host, move |side: &mut ControlSide, _, line: &ListBoxLine, cx| {
            on_event(side, SurfaceEvent { line: line.0.clone(), state: None }, cx);
        })
    }

    /// A short list: the first row in the cell's states, the second at rest.
    fn cell(&self, theme: &Theme, id: SharedString, states: &StateSet, _: &mut Window, cx: &mut App) -> AnyElement {
        let styled = styled(theme);
        let surface = styled.resolve_surface(!states.has("disabled"), states.has("focused"));
        let surface = surface.root();
        let rest =
            styled.resolve_row(ListBoxItemState { selected: false, active: false, enabled: true }, false, false, false);
        let items = self.host.read(cx).list.state.snapshot().items();
        let row = |look, item: &Item| {
            fixed_row(look, ElementId::Name(format!("{id}-{}", item.key).into()))
                .px_2()
                .py_1()
                .child(styled.label(&item.label.resolve(cx)))
        };
        div()
            .w(px(180.))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .p_1()
            .bg(surface.color("background"))
            .border(px(surface.number("border_width")))
            .border_color(surface.color("border"))
            .rounded(px(surface.number("radius")))
            .child(row(picked_row(&styled, states), &items[0]))
            .child(row(rest, &items[1]))
            .into_any_element()
    }

    #[cfg(all(test, feature = "test-support"))]
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::workshop::surface_page::WorkMode;
    use crate::workshop::tests_support::open_surface;

    fn settle(cx: &mut gpui::VisualTestContext) {
        for _ in 0..10 {
            cx.run_until_parked();
            if cx.update(|window, app| window.simulate_next_frame(app)) == 0 {
                return;
            }
        }
        cx.run_until_parked();
    }

    #[test]
    fn listbox_remeasures_localized_rows_and_preserves_keyed_selection() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "listbox");
        let side = cx.update(|_, cx| page.read(cx).side());
        let (host, language, content) = cx.update(|_, cx| {
            let surface = side.read(cx).control_as::<ListBoxSurface>().unwrap();
            (surface.host.clone(), surface.language.clone(), surface.content.clone())
        });
        settle(cx);
        let first = cx.debug_bounds("workshop-sdk-listbox-item-0").unwrap();
        let second = cx.debug_bounds("workshop-sdk-listbox-item-1").unwrap();
        assert!(first.size.height > second.size.height);
        assert!(cx.debug_bounds("workshop-surface-design-options").is_none());
        cx.simulate_click(second.center(), Default::default());
        cx.simulate_keystrokes("end space");
        settle(cx);
        let check_last = |cx: &mut gpui::VisualTestContext| {
            let viewport = cx.debug_bounds("workshop-sdk-listbox-viewport").unwrap();
            let last = cx.debug_bounds("workshop-sdk-listbox-item-4").unwrap();
            assert!(
                last.top() >= viewport.top() && last.bottom() <= viewport.bottom() + px(0.5),
                "{last:?} {viewport:?}"
            );
            cx.update(|_, cx| {
                let state = &host.read(cx).list.state;
                assert_eq!(state.active_key(), Some(&"data-saver"));
                assert_eq!(state.selected_key(), Some(&"data-saver"));
            });
            last.size.height
        };
        check_last(cx);
        cx.update(|_, cx| language.select(1, cx));
        settle(cx);
        let described = check_last(cx);
        cx.update(|_, cx| {
            let item = host.read(cx).list.state.snapshot().item(&"data-saver").unwrap();
            let label = item.label.resolve(cx);
            assert_eq!(label.title.as_ref(), "توفير البيانات");
            assert!(label.description.is_some());
        });
        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        settle(cx);
        assert!(cx.debug_bounds("workshop-surface-design-options").is_some());
        for details in [false, true] {
            cx.update(|_, cx| content.select(usize::from(details), cx));
            settle(cx);
            assert_eq!(check_last(cx) == described, details);
        }
    }

    #[test]
    fn the_listbox_page_selects_rows_and_pins_states() {
        let mut app = TestAppContext::single();
        let (page, cx) = open_surface(&mut app, "listbox");
        let side = cx.update(|_, cx| page.read(cx).side());
        assert!(cx.update(|_, cx| side.read(cx).control_as::<ListBoxSurface>().is_some()));
        let second = cx.debug_bounds("workshop-sdk-listbox-item-1").unwrap().center();
        cx.simulate_click(second, gpui::Modifiers::none());
        cx.run_until_parked();
        let text = cx.update(|_, cx| side.read(cx).events_text(cx));
        assert!(text.contains("SelectionChanged"), "{text}");

        side.update(cx, |side, cx| side.choose_work_mode(WorkMode::Design, cx));
        side.update(cx, |side, cx| side.choose_interaction("hover", cx));
        cx.run_until_parked();
        let pinned = cx.update(|_, cx| side.read(cx).pinned()).expect("Design draws picked states");
        assert!(pinned.has("hover"), "{pinned:?}");
        side.update(cx, |side, cx| side.show_matrix(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("workshop-surface-matrix-cell-0-0").is_some(), "the matrix draws lists");
    }
}
