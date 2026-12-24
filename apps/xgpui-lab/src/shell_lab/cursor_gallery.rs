//! Cursor Gallery: hover tiles for every xgpui cursor style, and for this platform's native system
//! cursors (AppKit on macOS, Win32 on Windows). Adapted from `xgpui-ext-lab`'s shell lab
//! (`cursor_gallery.rs`, `macos_cursor_gallery.rs`, xgpui#181). Linux native cursors need their own
//! platform setup, so they stay in that lab.
use gpui::{prelude::*, *};
use xgpui_luma_look_radix::Look;

use crate::screen::{PanelShell, TextRole, text};
use crate::theme::ColorVizLookExt as _;

type Styles = &'static [(CursorStyle, &'static str, &'static str)];

/// xgpui cursor styles: (style, CSS cursor value, what Windows shows for it).
pub(super) const STYLE_GROUPS: &[(&str, Styles)] = &[
    (
        "Hands and dragging",
        &[
            (CursorStyle::Arrow, "default", "Arrow pointer"),
            (CursorStyle::PointingHand, "pointer", "Pointing index finger"),
            (CursorStyle::OpenHand, "grab", "Arrow fallback (IDC_ARROW)"),
            (CursorStyle::ClosedHand, "grabbing", "Arrow fallback (IDC_ARROW)"),
            (CursorStyle::DragCopy, "copy", "Arrow fallback (IDC_ARROW)"),
            (CursorStyle::DragLink, "alias", "Pointing-hand fallback (IDC_HAND)"),
            (CursorStyle::OperationNotAllowed, "not-allowed", "Circle with a slash"),
        ],
    ),
    (
        "Resize",
        &[
            (CursorStyle::ResizeLeft, "w-resize", "Two-way fallback ↔"),
            (CursorStyle::ResizeRight, "e-resize", "Two-way fallback ↔"),
            (CursorStyle::ResizeLeftRight, "ew-resize", "Left–right resize arrows"),
            (CursorStyle::ResizeColumn, "col-resize", "Two-way fallback ↔"),
            (CursorStyle::ResizeUp, "n-resize", "Two-way fallback ↕"),
            (CursorStyle::ResizeDown, "s-resize", "Two-way fallback ↕"),
            (CursorStyle::ResizeUpDown, "ns-resize", "Up–down resize arrows"),
            (CursorStyle::ResizeRow, "row-resize", "Two-way fallback ↕"),
            (CursorStyle::ResizeUpLeftDownRight, "nwse-resize", "Diagonal resize ↖ ↘"),
            (CursorStyle::ResizeUpRightDownLeft, "nesw-resize", "Diagonal resize ↗ ↙"),
        ],
    ),
    (
        "Text and selection",
        &[
            (CursorStyle::IBeam, "text", "Vertical I-beam for text"),
            (CursorStyle::IBeamCursorForVerticalLayout, "vertical-text", "I-beam fallback (IDC_IBEAM)"),
            (CursorStyle::Crosshair, "crosshair", "Crosshair for precise selection"),
            (CursorStyle::ContextualMenu, "context-menu", "Arrow fallback (IDC_ARROW)"),
        ],
    ),
];

const TILE_WIDTH: f32 = 196.;

/// One hover tile: a name and a detail line.
fn tile(
    look: &Look,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Stateful<Div> {
    let name = name.into();
    let selector = name.clone();
    tile_frame(look, id)
        .debug_selector(move || format!("cursor-tile-{selector}"))
        .child(text(look, TextRole::Label, name))
        .child(text(look, TextRole::Caption, detail))
}

pub(super) fn tile_frame(look: &Look, id: impl Into<ElementId>) -> Stateful<Div> {
    let chrome = look.chrome();
    let hovered = look.interaction_colors().hovered;
    div()
        .id(id)
        .w(px(TILE_WIDTH))
        .min_h(px(56.))
        .p_2()
        .flex()
        .flex_col()
        .justify_center()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(chrome.border)
        .bg(chrome.panel_background)
        .hover(move |style| style.bg(hovered))
}

pub(super) fn tiles(children: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div().flex().flex_wrap().gap_2().children(children)
}

/// The xgpui cursor styles, one panel per group. Each tile sets its style with `.cursor()`.
pub(super) fn style_panels(look: &Look, os: OperatingSystem) -> Vec<PanelShell> {
    let windows = os == OperatingSystem::Windows;
    STYLE_GROUPS
        .iter()
        .map(|&(title, styles)| {
            PanelShell::new(format!("xgpui cursor styles · {title}")).child(tiles(styles.iter().map(
                |&(style, css, on_windows)| {
                    let detail = if windows {
                        format!("{css} · {on_windows}")
                    } else {
                        css.to_owned()
                    };
                    tile(look, SharedString::from(format!("cursor-style-{style:?}")), format!("{style:?}"), detail)
                        .cursor(style)
                },
            )))
        })
        .collect()
}

/// This platform's native system cursors, one panel per group, or a note where there are none.
pub(super) fn native_panels(look: &Look, os: OperatingSystem, window: &mut Window, cx: &mut App) -> Vec<PanelShell> {
    native::panels(look, os, window, cx)
}

/// The window-wide native cursor a hovered tile sets, shared by the macOS and Windows galleries.
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod cursor_override {
    use gpui::*;

    use super::native::Cursor;

    /// Which tile's cursor overrides the window's own cursor.
    pub(super) struct CursorOverride {
        active: Option<Cursor>,
    }

    impl CursorOverride {
        /// The gallery's override. It lasts across renders, since hovering a tile renders the page
        /// again, and clears the cursor once the gallery is no longer shown.
        pub(super) fn for_gallery(window: &mut Window, cx: &mut App) -> Entity<Self> {
            window.use_keyed_state("native-cursor-override", cx, |window, cx| {
                cx.on_release_in(window, |this: &mut Self, window, _| this.set(None, window)).detach();
                Self { active: None }
            })
        }

        /// Set `cursor` when its tile is entered. Clear it on leave, unless another tile has set its own.
        pub(super) fn hover(&mut self, cursor: Cursor, hovered: bool, window: &Window) {
            if hovered {
                self.set(Some(cursor), window);
            } else if self.active == Some(cursor) {
                self.set(None, window);
            }
        }

        fn set(&mut self, next: Option<Cursor>, window: &Window) {
            if self.active == next {
                return;
            }
            match apply(window, next) {
                Ok(()) => self.active = next,
                Err(error) => log::warn!("Could not select {next:?}: {error:#}"),
            }
        }
    }

    #[cfg(not(test))]
    fn apply(window: &Window, cursor: Option<Cursor>) -> anyhow::Result<()> {
        Cursor::set_for_window(window, cursor)
    }

    /// Test windows have no native handle, so record the override instead.
    #[cfg(test)]
    fn apply(_: &Window, cursor: Option<Cursor>) -> anyhow::Result<()> {
        APPLIED.set(cursor);
        Ok(())
    }

    #[cfg(test)]
    thread_local! {
        pub(super) static APPLIED: std::cell::Cell<Option<Cursor>> = const { std::cell::Cell::new(None) };
    }
}

#[cfg(target_os = "macos")]
mod native {
    use gpui::{prelude::*, *};
    pub(super) use gpui_macos::system_cursor::MacSystemCursor as Cursor;
    use gpui_macos::system_cursor::{NSCursorFrameResizeDirections as Directions, NSCursorFrameResizePosition as Position};
    use xgpui_luma_look_radix::Look;

    use super::{cursor_override::CursorOverride, tile, tiles};
    use crate::screen::PanelShell;

    const STANDARD: &[(Cursor, &str)] = &[
        (Cursor::Arrow, "Arrow"),
        (Cursor::IBeam, "Text I-beam"),
        (Cursor::VerticalText, "Vertical text"),
        (Cursor::Crosshair, "Crosshair"),
        (Cursor::PointingHand, "Pointing hand"),
        (Cursor::OpenHand, "Open hand"),
        (Cursor::ClosedHand, "Closed hand"),
        (Cursor::OperationNotAllowed, "Operation not allowed"),
        (Cursor::DisappearingItem, "Disappearing item"),
        (Cursor::DragCopy, "Drag copy"),
        (Cursor::DragLink, "Drag link"),
        (Cursor::ContextualMenu, "Contextual menu"),
        (Cursor::ZoomIn, "Zoom in"),
        (Cursor::ZoomOut, "Zoom out"),
    ];
    const DIVIDERS: &[(Cursor, &str)] = &[
        (Cursor::ColumnResize, "Column · both directions"),
        (Cursor::ColumnResizeLeft, "Column · left"),
        (Cursor::ColumnResizeRight, "Column · right"),
        (Cursor::RowResize, "Row · both directions"),
        (Cursor::RowResizeUp, "Row · up"),
        (Cursor::RowResizeDown, "Row · down"),
    ];
    const LEGACY: &[(Cursor, &str)] = &[
        (Cursor::ResizeLeft, "Left"),
        (Cursor::ResizeRight, "Right"),
        (Cursor::ResizeLeftRight, "Left and right"),
        (Cursor::ResizeUp, "Up"),
        (Cursor::ResizeDown, "Down"),
        (Cursor::ResizeUpDown, "Up and down"),
    ];
    const FRAME_POSITIONS: &[(Position, &str)] = &[
        (Position::Top, "Top"),
        (Position::TopRight, "Top right"),
        (Position::Right, "Right"),
        (Position::BottomRight, "Bottom right"),
        (Position::Bottom, "Bottom"),
        (Position::BottomLeft, "Bottom left"),
        (Position::Left, "Left"),
        (Position::TopLeft, "Top left"),
    ];
    const FRAME_DIRECTIONS: &[(Directions, &str)] = &[
        (Directions::Inward, "inward"),
        (Directions::Outward, "outward"),
        (Directions::All, "both directions"),
    ];

    pub(super) fn panels(look: &Look, _os: OperatingSystem, window: &mut Window, cx: &mut App) -> Vec<PanelShell> {
        let cursor_override = CursorOverride::for_gallery(window, cx);
        let list = |cursors: &[(Cursor, &str)]| cursors.iter().map(|&(c, l)| (c, l.to_owned())).collect::<Vec<_>>();
        let frames = FRAME_POSITIONS
            .iter()
            .flat_map(|&(position, edge)| {
                FRAME_DIRECTIONS.iter().map(move |&(directions, direction)| {
                    (Cursor::FrameResize { position, directions }, format!("{edge} · {direction}"))
                })
            })
            .collect();
        [
            ("Standard AppKit cursors", list(STANDARD)),
            ("Row and column dividers", list(DIVIDERS)),
            ("Frame edges and corners", frames),
            ("Legacy AppKit resize cursors", list(LEGACY)),
        ]
        .into_iter()
        .map(|(title, cursors)| {
            PanelShell::new(format!("Native macOS · {title}")).child(tiles(cursors.into_iter().map(
                |(cursor, label)| {
                    let available = cursor.load().is_some();
                    let cursor_override = cursor_override.clone();
                    tile(
                        look,
                        SharedString::from(format!("native-cursor-{label}")),
                        label,
                        if available {
                            "NSCursor"
                        } else {
                            "Unavailable on this macOS"
                        },
                    )
                    .when(available, |tile| {
                        tile.on_hover(move |hovered, window, cx| {
                            cursor_override.update(cx, |current, _| current.hover(cursor, *hovered, window));
                        })
                    })
                },
            )))
        })
        .collect()
    }
}

#[cfg(target_os = "windows")]
mod native {
    use gpui::{prelude::*, *};
    pub(super) use gpui_windows::WindowsSystemCursor as Cursor;
    use xgpui_luma_look_radix::Look;

    use super::{cursor_override::CursorOverride, tile, tiles};
    use crate::screen::PanelShell;

    pub(super) fn panels(look: &Look, _os: OperatingSystem, window: &mut Window, cx: &mut App) -> Vec<PanelShell> {
        let cursor_override = CursorOverride::for_gallery(window, cx);
        [("Standard Win32 cursors", Cursor::STANDARD), ("Additional Win32 resources", Cursor::ADDITIONAL)]
            .into_iter()
            .map(|(title, cursors)| {
                PanelShell::new(format!("Native Windows · {title}")).child(tiles(cursors.iter().map(|&cursor| {
                    let available = cursor.load().is_ok();
                    let cursor_override = cursor_override.clone();
                    let resource = cursor as u16;
                    tile(
                        look,
                        ("native-cursor", resource as usize),
                        cursor.name(),
                        if available {
                            format!("Resource {resource}")
                        } else {
                            format!("Resource {resource} · Unavailable")
                        },
                    )
                    .when(available, |tile| {
                        tile.on_hover(move |hovered, window, cx| {
                            cursor_override.update(cx, |current, _| current.hover(cursor, *hovered, window));
                        })
                    })
                })))
            })
            .collect()
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod native {
    use gpui::{App, OperatingSystem, Window};
    use xgpui_luma_look_radix::Look;

    use crate::screen::{PanelShell, TextRole, text};

    pub(super) fn panels(look: &Look, os: OperatingSystem, _: &mut Window, _: &mut App) -> Vec<PanelShell> {
        vec![PanelShell::new("Native system cursors").child(text(
            look,
            TextRole::Caption,
            format!(
                "Native cursors on {os:?} need their own Wayland/X11 platform setup, so they aren't shown inside the Lab. Run xgpui-ext-lab's shell lab with --linux-cursor-gallery."
            ),
        ))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn the_gallery_lists_every_builtin_xgpui_cursor_style_once() {
        let listed: Vec<CursorStyle> = STYLE_GROUPS.iter().flat_map(|(_, styles)| styles.iter().map(|s| s.0)).collect();
        // Exhaustive on purpose: a new xgpui cursor style fails to compile here until it's listed.
        let all = |style: CursorStyle| match style {
            CursorStyle::Arrow
            | CursorStyle::IBeam
            | CursorStyle::Crosshair
            | CursorStyle::ClosedHand
            | CursorStyle::OpenHand
            | CursorStyle::PointingHand
            | CursorStyle::ResizeLeft
            | CursorStyle::ResizeRight
            | CursorStyle::ResizeLeftRight
            | CursorStyle::ResizeUp
            | CursorStyle::ResizeDown
            | CursorStyle::ResizeUpDown
            | CursorStyle::ResizeUpLeftDownRight
            | CursorStyle::ResizeUpRightDownLeft
            | CursorStyle::ResizeColumn
            | CursorStyle::ResizeRow
            | CursorStyle::IBeamCursorForVerticalLayout
            | CursorStyle::OperationNotAllowed
            | CursorStyle::DragLink
            | CursorStyle::DragCopy
            | CursorStyle::ContextualMenu => 21,
            // An app's own cursor (xgpui#574), not a built-in style the gallery lists.
            CursorStyle::Custom(_) => unreachable!("only called with a built-in style"),
        };
        assert_eq!(listed.len(), all(CursorStyle::Arrow));
        for (i, style) in listed.iter().enumerate() {
            assert!(!listed[..i].contains(style), "{style:?} is listed twice");
        }
    }

    // Windows only: AppKit cursors load on the main thread, so macOS tiles are unavailable in tests.
    #[cfg(target_os = "windows")]
    #[::core::prelude::v1::test]
    fn a_native_cursor_clears_when_its_tile_or_the_gallery_is_left() {
        use super::{cursor_override::APPLIED, native::Cursor};
        let mut app = TestAppContext::single();
        app.update(|cx| xgpui_luma::init(cx).unwrap());
        let (page, cx) = app.add_window_view(|_, cx| super::super::ShellPage::new(crate::theme::default_look(), cx));
        cx.simulate_resize(size(px(1600.), px(3000.)));
        page.update(cx, |page, cx| page.activate("Cursor Gallery".into(), cx));
        cx.run_until_parked();
        let center = |cx: &mut VisualTestContext, selector: &'static str| {
            cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is shown")).center()
        };
        let help = center(cx, "cursor-tile-IDC_HELP");
        let hand = center(cx, "cursor-tile-IDC_HAND");
        let title = center(cx, "cursor-gallery-title");
        for (step, position, expected) in [
            ("enter a tile", help, Some(Cursor::Help)),
            ("leave it for empty space", title, None),
            ("enter it again", help, Some(Cursor::Help)),
            ("move to another tile", hand, Some(Cursor::Hand)),
        ] {
            cx.simulate_mouse_move(position, None, Default::default());
            cx.run_until_parked();
            assert_eq!(APPLIED.get(), expected, "{step}");
        }
        page.update(cx, |page, cx| page.activate("Shell Lab".into(), cx));
        cx.run_until_parked();
        // Test windows draw while flushing, so dropped element state is released by the next update.
        cx.update(|_, _| {});
        assert_eq!(APPLIED.get(), None, "leave the page while a tile is hovered");
    }
}
