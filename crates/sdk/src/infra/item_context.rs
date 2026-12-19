//! Context requests for item templates that already forward secondary presses.
use gpui::{App, MouseButton, MouseDownEvent, ParentElement, StatefulInteractiveElement, Window};
use std::{cell::Cell, rc::Rc};
use super::ElementExt;

pub(crate) type Request = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type Press = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

// Share the measured position between prepaint, keyboard and AccessKit callbacks.
// Forward directly to the item listener so overlapping content cannot intercept the request.
pub(crate) fn bind<E: ParentElement + StatefulInteractiveElement>(item: E, press: Press, owns_focus: bool) -> E {
    let (item, request) = bind_request(item, press);
    if !owns_focus {
        return item;
    }
    item.on_key_down(move |event, window, cx| {
        if crate::key_handling::context_key(event) {
            request(window, cx);
            cx.stop_propagation();
        }
    })
}

pub(crate) fn bind_request<E: ParentElement + StatefulInteractiveElement>(item: E, press: Press) -> (E, Request) {
    let center = Rc::new(Cell::new(None));
    let measured = center.clone();
    let request: Request = Rc::new(move |window, cx| {
        if let Some(position) = center.get() {
            press(&MouseDownEvent { button: MouseButton::Right, position, ..Default::default() }, window, cx);
        }
    });
    let accessible = request.clone();
    let item = item
        .on_prepaint(move |bounds, _, _| measured.set(Some(bounds.center())))
        .on_a11y_action(gpui::AccessibleAction::ShowContextMenu, move |_, window, cx| accessible(window, cx));
    (item, request)
}
