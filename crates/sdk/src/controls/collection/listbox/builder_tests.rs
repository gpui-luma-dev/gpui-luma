//! Custom chrome and content use the same shared builder as the look adapters.
use std::{cell::RefCell, rc::Rc};
use gpui::{Render, TestAppContext, VisualTestContext};
use super::*;
use crate::controls::listbox::{ListBoxDragLook, ListBoxItemState, ListBoxMotion, ListBoxSnapshot, SelectionMode};

struct Template;
impl ListBoxTemplate for Template {
    fn render(&self, model: &ListBoxRenderModel, _: &mut App) -> Surface {
        div().id(model.id).debug_selector(|| "custom-surface".into()).relative().p(px(7.0))
    }
    fn render_row(&self, model: &ListBoxRowRenderModel, _: &mut App) -> Surface {
        div().id(model.id.clone()).size_full().pl(px(13.0))
    }
    fn drag_look(&self) -> ListBoxDragLook {
        ListBoxDragLook {
            marker_color: gpui::white(),
            marker_width: 3.0,
            surface_color: None,
            preview: crate::controls::tooltip::resolve_tooltip(
                &crate::controls::tooltip::default_tooltip_theme().style(),
            ),
        }
    }
    fn motion_defaults(&self) -> ListBoxMotion {
        ListBoxMotion::default()
    }
}
struct Harness {
    list: ListBoxControl<Self, u32, u32>,
    rendered: Rc<RefCell<Vec<(u32, ListBoxItemState)>>>,
    /// Build with the SDK's own chrome (`build_default`) instead of [`Template`].
    sdk_chrome: bool,
    context_key: Option<u32>,
}
impl Harness {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            list: ListBoxControl::new(
                ListBoxState::from_snapshot(
                    ListBoxSnapshot::try_new(1..=100, |key| *key).unwrap(),
                    SelectionMode::Extended,
                ),
                Self::input,
                |key| ("row", *key).into(),
                |key| key.to_string().into(),
                cx,
            )
            .virtualization(ListBoxVirtualization::Uniform { overscan: 1 }),
            rendered: Rc::default(),
            sdk_chrome: false,
            context_key: None,
        }
    }
    fn input(&mut self, input: ListBoxInput<u32>, _: &mut Window, cx: &mut Context<Self>) {
        if let ListBoxInput::RequestContext { key, .. } = &input {
            self.context_key = Some(*key);
        }
        self.list.apply(input, cx);
    }
}
impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rendered.borrow_mut().clear();
        let rendered = self.rendered.clone();
        let layout = ListBoxFlow::Vertical { visible_items: 3, item_height: 36.0, gap: 4.0 }.layout((0.0, 0.0));
        let builder = ListBoxBuilder::from_control("custom-list", &mut self.list, layout, move |surface, item, _| {
            rendered.borrow_mut().push((item.key, item.state));
            surface.child(div().debug_selector(|| format!("custom-content-{}", item.key)).size(px(10.0)))
        })
        .empty(div().debug_selector(|| "custom-empty".into()).size(px(20.0)));
        let surface = if self.sdk_chrome {
            builder.build_default(window, cx)
        } else {
            builder.build(&Template, window, cx)
        };
        surface.w(px(200.0))
    }
}
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..10 {
        cx.run_until_parked();
        if cx.update(|window, app| window.simulate_next_frame(app)) == 0 {
            return;
        }
    }
    panic!("custom listbox layout did not settle");
}
#[test]
fn shared_builder_preserves_custom_surface_row_content_and_empty_hooks() {
    let mut app = TestAppContext::single();
    let (view, cx) = app.add_window_view(|_, cx| Harness::new(cx));
    settle(cx);
    let surface = cx.debug_bounds("custom-surface").unwrap();
    let viewport = cx.debug_bounds("custom-list-viewport").unwrap();
    let row = cx.debug_bounds("custom-list-item-0").unwrap();
    cx.simulate_click(row.center(), Default::default());
    settle(cx);
    cx.simulate_keystrokes("shift-f10");
    cx.update(|_, app| assert_eq!(view.read(app).context_key, Some(1)));
    let content = cx.debug_bounds("custom-content-1").unwrap();
    assert_eq!(viewport.left() - surface.left(), px(7.0));
    assert_eq!(content.left() - row.left(), px(13.0));
    cx.update(|_, app| assert!(view.read(app).rendered.borrow().len() <= 5));
    cx.update(|_, app| view.update(app, |host, cx| host.list.apply(ListBoxInput::Select(1), cx)));
    settle(cx);
    cx.update(|_, app| {
        assert!(view.read(app).rendered.borrow().iter().any(|(key, state)| *key == 1 && state.selected));
        view.update(app, |host, cx| {
            host.list.set_projection([], cx).unwrap();
        });
    });
    settle(cx);
    let surface = cx.debug_bounds("custom-surface").unwrap();
    let empty = cx.debug_bounds("custom-empty").unwrap();
    assert_eq!(surface.center(), empty.center());
    cx.update(|_, app| {
        assert!(view.read(app).rendered.borrow().is_empty());
        assert_eq!(view.read(app).list.state.snapshot().items().len(), 100);
    });
}

#[test]
fn accessible_text_uses_the_mounted_label_and_never_the_list_id() {
    use gpui::{Element, Role, accesskit::Node};
    use std::cell::Cell;

    let mut app = TestAppContext::single();
    let (view, cx) = app.add_window_view(|_, cx| Harness::new(cx));
    cx.update(|window, app| {
        view.update(app, |_, cx| {
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let mut list = ListBoxControl::new_with_labels(
                ListBoxState::try_new(1..=100, |key| *key, SelectionMode::SingleRequired).unwrap(),
                Harness::input,
                |key| ("option", *key).into(),
                move |_| {
                    let count = count.clone();
                    Label::new(UiText::localized(move |_| {
                        count.set(count.get() + 1);
                        "جودة عالية".into()
                    }))
                    .description("تفاصيل")
                },
                cx,
            )
            .virtualization(ListBoxVirtualization::Measured { estimated_height: 40., overscan: 1 });
            let flow = ListBoxFlow::VerticalContent { viewport_height: 90., gap: 2. };
            for named in [false, true] {
                let mounted = Cell::new(0);
                let builder = ListBoxBuilder::from_control(
                    "private-list-id",
                    &mut list,
                    flow.layout((0., 0.)),
                    |row, item, _| {
                        let label = item.label.as_ref().unwrap();
                        let mut node = Node::new(Role::ListBoxOption);
                        row.write_a11y_info(&mut node);
                        assert_eq!(node.position_in_set(), Some(item.visible_index));
                        assert_eq!(node.label(), Some(label.title.as_ref()));
                        assert_eq!(node.description(), Some("تفاصيل"));
                        mounted.set(mounted.get() + 1);
                        row
                    },
                )
                .flow(flow, (0., 0.));
                let mut builder = if named {
                    builder.aria_label(UiText::localized(|_| "الجودة".into()))
                } else {
                    builder
                };
                // Inspect the list element itself, inside the optional motion wrapper.
                builder.drop_layout = None;
                let surface = builder.build_default(window, cx);
                assert_eq!(surface.a11y_role(), Some(Role::ListBox));
                let mut node = Node::new(Role::ListBox);
                surface.write_a11y_info(&mut node);
                assert_eq!(node.size_of_set(), Some(100));
                assert_eq!(node.label(), named.then_some("الجودة"));
                assert!((1..100).contains(&mounted.get()));
                assert_eq!(calls.replace(0), mounted.get());
            }
        })
    });
}

/// Without a look, `build_default` draws the SDK's `listbox.lss`: its surface, and a selected row's fill (#397).
#[test]
fn build_default_draws_the_sdk_listbox_lss() {
    let mut app = TestAppContext::single();
    let (view, cx) = app.add_window_view(|_, cx| Harness { sdk_chrome: true, ..Harness::new(cx) });
    cx.update(|_, app| view.update(app, |host, cx| host.list.apply(ListBoxInput::Select(1), cx)));
    settle(cx);
    let styled = crate::controls::listbox::StyledListBox::sdk();
    use crate::style::PartRead;
    let surface = styled.resolve_surface(true, false).root().color("background");
    let selected =
        styled.resolve_row(ListBoxItemState { selected: true, active: true, enabled: true }, false, false, false);
    let selected = selected.part(crate::style::lss::PartId::new("row")).color("background");
    let fills: Vec<gpui::Hsla> =
        cx.update(|window, _| window.painted_quads().iter().filter_map(|quad| quad.background.as_solid()).collect());
    assert!(fills.contains(&surface), "the surface: {fills:?}");
    assert!(fills.contains(&selected), "the selected row: {fills:?}");
}

/// A press on the first row with focus elsewhere: whether anything in the window then has keyboard focus, and
/// whether the press selected the row.
fn press_row_while_unfocused(policy: crate::interaction::PointerFocusPolicy) -> (bool, bool) {
    let mut app = TestAppContext::single();
    let (view, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let mut harness = Harness::new(cx);
        harness.list = harness.list.pointer_focus_policy(policy);
        harness
    });
    settle(cx);
    cx.update(|window, app| window.blur(app));
    settle(cx);
    let row = cx.debug_bounds("custom-list-item-0").unwrap();
    cx.simulate_click(row.center(), Default::default());
    settle(cx);
    cx.update(|window, app| {
        let selected = view.read(app).rendered.borrow().iter().any(|(key, state)| *key == 1 && state.selected);
        (window.focused(app).is_some(), selected)
    })
}

#[test]
fn a_row_press_takes_keyboard_focus_unless_the_policy_preserves_it() {
    use crate::interaction::PointerFocusPolicy;
    let (focused, selected) = press_row_while_unfocused(PointerFocusPolicy::Focus);
    assert!(focused, "by default a press focuses the list");
    assert!(selected, "and selects the row");

    // `Preserve` runs the press (the row is still selected) but leaves keyboard focus where it was.
    let (focused, selected) = press_row_while_unfocused(PointerFocusPolicy::Preserve);
    assert!(!focused, "a preserving list does not take keyboard focus");
    assert!(selected, "but the press still selected the row");
}

#[test]
fn keyboard_reorder_of_virtual_rows_uses_keyed_gaps_and_host_policy() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let (_, cx) = app.add_window_view(|window, cx| {
        window.activate_window();
        let mut host = Harness::new(cx);
        host.list = host.list.drag_drop(crate::controls::listbox::ListBoxDragDrop::new(
            cx.entity_id(),
            move |_: &mut Harness, proposal, _, cx| {
                log.borrow_mut().push((proposal.keys().to_vec(), proposal.before().copied()));
                proposal.rejected("policy", cx);
            },
        ));
        host
    });
    settle(cx);
    let point = cx.debug_bounds("custom-list-item-1").unwrap().center();
    cx.simulate_click(point, Default::default());
    settle(cx);
    cx.simulate_keystrokes("alt-shift-down alt-shift-up");
    settle(cx);
    assert_eq!(*seen.borrow(), [(vec![2], Some(4)), (vec![2], Some(1))]);
}
