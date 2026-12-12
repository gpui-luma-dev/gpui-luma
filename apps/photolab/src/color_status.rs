//! What the window is actually showing, in words. The app asks for wide gamut; the platform and the
//! display decide what it gets, so the viewport says which it is.
use gpui::{WindowColorFallback, WindowColorMode, WindowColorStatus};

pub(crate) fn describe(status: WindowColorStatus) -> String {
    if status.is_pending() {
        return "Display: negotiating…".into();
    }
    if status.effective() != WindowColorMode::WideGamutSdr {
        return match status.fallback() {
            Some(WindowColorFallback::SdrDisplay) => "sRGB preview · this display has no wide gamut".into(),
            Some(WindowColorFallback::PlatformPolicy) => "sRGB preview · the platform restricts wide gamut".into(),
            _ => "sRGB preview".into(),
        };
    }
    if status.fallback() == Some(WindowColorFallback::ColorManagementDisabled) {
        return "sRGB output · OS color management is off".into();
    }
    if status.display_wide_gamut() == Some(false) {
        return "Display P3 window · sRGB display".into();
    }
    let bits = status.display().and_then(|display| display.bits_per_channel);
    match bits {
        Some(bits) => format!("Display P3 · wide gamut · {bits}-bit"),
        None => "Display P3 · wide gamut".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_outcome_is_named_for_what_reaches_the_screen() {
        use WindowColorFallback::*;
        use WindowColorMode::*;
        let status =
            |effective, display, fallback| WindowColorStatus::new(WideGamutSdr, effective, true, display, fallback);
        for (case, expected) in [
            (status(WideGamutSdr, Some(true), None), "Display P3 · wide gamut"),
            (status(WideGamutSdr, None, None), "Display P3 · wide gamut"),
            (status(WideGamutSdr, Some(false), None), "Display P3 window · sRGB display"),
            (
                status(WideGamutSdr, Some(true), Some(ColorManagementDisabled)),
                "sRGB output · OS color management is off",
            ),
            (status(Default, Some(false), Some(SdrDisplay)), "sRGB preview · this display has no wide gamut"),
            (status(Default, None, Some(PlatformPolicy)), "sRGB preview · the platform restricts wide gamut"),
            (status(Default, None, None), "sRGB preview"),
            (status(Default, None, None).with_pending(true), "Display: negotiating…"),
        ] {
            assert_eq!(describe(case), expected, "{case:?}");
        }
    }
}
