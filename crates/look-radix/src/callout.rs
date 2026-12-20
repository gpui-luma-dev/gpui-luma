//! Soft informational callout built from the current Radix accent scale.

use gpui::{Div, prelude::*};
use xgpui_luma::controls::{button::ControlIcon, callout::Callout};
use xgpui_luma::prelude::UiText;

use crate::Look;

/// Draw a full-width message using the Radix accent colors and the SDK's directional layout.
pub fn callout(look: &Look, text: impl Into<UiText>, icon: impl Into<ControlIcon>) -> Div {
    Callout::new(text).icon(icon).styled(callout_style(look)).into_element().w_full()
}

/// The callout's `.lss` (`style/callout.lss`) for `look` (#433).
pub fn callout_style(look: &Look) -> xgpui_luma::controls::callout::StyledCallout {
    xgpui_luma::controls::callout::StyledCallout::new(xgpui_luma::style::StyleBinding::new(
        "callout",
        crate::textfield::live_source(look),
    ))
}
