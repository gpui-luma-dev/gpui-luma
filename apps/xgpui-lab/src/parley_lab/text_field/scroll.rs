//! The SDK's interaction policies, copied for the lab (#105): `WheelScrollPolicy`, `ScrollBoundaryPolicy`,
//! `WheelFocusScope` and `PointerFocusPolicy` are public but the methods that apply them are crate-private. The lab uses
//! the SDK's types, so the setting names and meanings are the SDK text area's.
use gpui::{App, FocusHandle, Window};
use xgpui_luma::interaction::{PointerFocusPolicy, ScrollBoundaryPolicy, WheelFocusScope, WheelScrollPolicy};

/// Take keyboard focus for a pointer press, unless the policy leaves it with its owner. The press itself (placing the
/// caret, selecting) happens either way.
pub(super) fn apply_pointer_focus(policy: PointerFocusPolicy, focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    if policy == PointerFocusPolicy::Focus {
        focus.focus(window, cx);
    }
}

/// Whether wheel input applies, given whether the configured focus scope owns focus.
pub(super) fn wheel_accepts(policy: WheelScrollPolicy, focused: bool) -> bool {
    match policy {
        WheelScrollPolicy::Pointer => true,
        WheelScrollPolicy::RequireFocus => focused,
        WheelScrollPolicy::PassThrough => false,
    }
}

/// Whether an applicable wheel event is consumed: any that moved the text, and every one under `Contain`.
pub(super) fn boundary_consumes(policy: ScrollBoundaryPolicy, moved: bool) -> bool {
    moved || policy == ScrollBoundaryPolicy::Contain
}

/// Whether focus is where `scope` requires for focus-required wheel input.
pub(super) fn scope_focused(
    scope: WheelFocusScope,
    owner: &FocusHandle,
    scrollbar: Option<&FocusHandle>,
    window: &Window,
    cx: &App,
) -> bool {
    match scope {
        WheelFocusScope::Owner => owner.is_focused(window),
        WheelFocusScope::OwnerAndScrollbar => {
            owner.is_focused(window) || scrollbar.is_some_and(|bar| bar.is_focused(window))
        }
        WheelFocusScope::Descendants => owner.contains_focused(window, cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policies_mean_what_the_sdk_documents() {
        for (policy, focused, expected) in [
            (WheelScrollPolicy::Pointer, false, true),
            (WheelScrollPolicy::RequireFocus, false, false),
            (WheelScrollPolicy::RequireFocus, true, true),
            (WheelScrollPolicy::PassThrough, true, false),
        ] {
            assert_eq!(wheel_accepts(policy, focused), expected, "{policy:?} focused={focused}");
        }
        for (policy, moved, expected) in [
            (ScrollBoundaryPolicy::Contain, false, true),
            (ScrollBoundaryPolicy::Contain, true, true),
            (ScrollBoundaryPolicy::Chain, false, false),
            (ScrollBoundaryPolicy::Chain, true, true),
        ] {
            assert_eq!(boundary_consumes(policy, moved), expected, "{policy:?} moved={moved}");
        }
    }
}
