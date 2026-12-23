//! Keep the SDK's layout, hit boxes, event handlers and accessibility tree.
//! Only the combined renderer replaces the control's paint output.
use super::*;
use gpui::{AnyElement, AnyView, App, Bounds, ContentMask, Element, GlobalElementId, InspectorElementId, LayoutId, Pixels};
use std::rc::Rc;

type Paint = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

#[derive(Clone)]
pub(super) enum Visual {
    Sdk(AnyView),
    Combined(AnyView, Paint),
}

impl IntoElement for Visual {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        match self {
            Self::Sdk(view) => view.into_any_element(),
            Self::Combined(view, paint) => Combined { child: view.into_any_element(), paint }.into_any_element(),
        }
    }
}

struct Combined {
    child: AnyElement,
    paint: Paint,
}

impl Element for Combined {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // GPUI installs input listeners during paint. An empty paint-only mask
        // discards the SDK thumb primitives before they enter the scene.
        window.with_content_mask(Some(ContentMask { bounds: Bounds::default() }), |window| {
            self.child.paint(window, cx);
        });
        (self.paint)(bounds, window, cx);
    }
}
