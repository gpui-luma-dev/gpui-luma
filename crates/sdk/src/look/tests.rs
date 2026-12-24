use std::sync::{Arc, Mutex};

use super::{SdkLook, SdkLookSource};
use crate::style::lss::{Source, Theme};
use crate::style::{PartRead, StyleBinding, disabled_fade_problems};
use crate::theme::{InteractionState, ThemeMode};

/// An app layer whose button, accordion and tree view backgrounds name the mode and the app's revision.
#[derive(Default)]
struct Marked {
    revision: Mutex<u8>,
    broken: Mutex<bool>,
}

impl SdkLookSource for Marked {
    fn layer(&self, mode: ThemeMode) -> Vec<Source> {
        let color = marker(mode, *self.revision.lock().unwrap());
        let mut text = format!(
            "button {{ background := {color} }}\naccordion {{ background := {color} }}\n\
             tree_view {{ background := {color} }}\n\
             avatar {{ background := {color} }}\nbadge {{ background := {color} }}\n\
             callout {{ background := {color} }}\ncard {{ background := {color} }}"
        );
        if *self.broken.lock().unwrap() {
            text.push_str("\nbutton { background := palette.no_such_color }");
        }
        vec![Source::new("app.lss", text)]
    }
}

fn marker(mode: ThemeMode, revision: u8) -> String {
    format!("#{:02x}{:02x}03", if mode == ThemeMode::Light { 1 } else { 2 }, revision + 1)
}

fn button_background(theme: &Theme) -> gpui::Hsla {
    let key = theme.key_named("button", &[], &[]).unwrap();
    theme.resolve(&key).root().color("background")
}

/// The color [`Marked`] paints for `mode` and `revision`, read through the same parser the look uses.
fn expected(mode: ThemeMode, revision: u8) -> gpui::Hsla {
    let source = Arc::new(Marked::default());
    *source.revision.lock().unwrap() = revision;
    button_background(&SdkLook::with_source(mode, source).unwrap().style_theme())
}

#[test]
fn follows_the_mode_and_shares_it_with_clones_and_variants() {
    let look = SdkLook::new(ThemeMode::Light);
    let clone = look.clone();
    let variant = look.variant(Arc::new(Marked::default())).unwrap();
    let light = button_background(&look.style_theme());

    clone.set_mode(ThemeMode::Dark);
    assert_eq!(look.mode(), ThemeMode::Dark);
    assert_eq!(variant.mode(), ThemeMode::Dark);
    assert_ne!(button_background(&look.style_theme()), light);
    assert_eq!(button_background(&variant.style_theme()), expected(ThemeMode::Dark, 0));
}

#[test]
fn refresh_rereads_the_source_and_a_broken_layer_keeps_the_themes() {
    let source = Arc::new(Marked::default());
    let look = SdkLook::with_source(ThemeMode::Light, source.clone()).unwrap();
    let binding = look.binding("button");

    *source.revision.lock().unwrap() = 1;
    assert_eq!(button_background(&binding.theme()), expected(ThemeMode::Light, 0), "cached until refreshed");
    look.refresh().unwrap();
    assert_eq!(button_background(&binding.theme()), expected(ThemeMode::Light, 1));

    *source.broken.lock().unwrap() = true;
    assert!(look.refresh().is_err());
    assert_eq!(button_background(&binding.theme()), expected(ThemeMode::Light, 1), "kept after a failed refresh");
    assert!(SdkLook::with_source(ThemeMode::Light, source).is_err());
}

/// Every style a themed control of the look reads comes from the look: its mode and its app layer.
#[test]
fn every_theme_and_style_follows_the_mode_and_the_app_layer() {
    let source = Arc::new(Marked::default());
    let look = SdkLook::with_source(ThemeMode::Light, source.clone()).unwrap();

    let accordion = look.accordion_theme();
    let tree_view = look.tree_view_theme();
    let autocomplete = look.autocomplete_theme();
    let context_menu = look.context_menu_theme();
    let popup_menu = look.popup_menu_theme();
    let selector = look.selector_theme();
    let table = look.table_theme();
    let tabs = look.tabs_theme();
    let scrollbar = look.scrollbar_theme();
    let menu_source = look.menu_source();
    let selection_panel_menu = look.selection_panel_menu_source();

    let bindings: Vec<(&str, StyleBinding)> = vec![
        ("control_group", look.control_group_theme(Default::default).style()),
        ("toolbar", look.toolbar_theme().style()),
        ("tabs", tabs.style()),
        ("tabs item", tabs.item_style(true, InteractionState::default())),
        ("pager", look.pager_theme().style()),
        ("stepper", look.stepper_theme().style()),
        ("sidebar", look.sidebar_theme().style()),
        ("table", table.style()),
        ("table row", table.row_style()),
        ("selector", selector.style()),
        ("selector menu", selector.menu()),
        ("autocomplete", autocomplete.style()),
        ("autocomplete menu", autocomplete.menu()),
        ("menu source", menu_source()),
        ("selection panel menu", selection_panel_menu()),
        ("floating_menu", look.floating_menu_theme().style()),
        ("popup_menu", popup_menu.style()),
        ("popup_menu menu", popup_menu.menu()),
        ("context_menu", context_menu.style()),
        ("context_menu menu", context_menu.menu()),
        ("tooltip", look.tooltip_theme().style()),
        ("overlay_window", look.overlay_window_theme().style()),
        ("textfield", look.textfield_theme().style()),
        ("textarea", look.textarea_theme().style()),
        ("slider", look.slider_theme().style()),
        ("progress", look.progress_theme().style()),
        ("scrollbar", scrollbar.style()),
        ("scrollbar state", scrollbar.state_style(InteractionState::default())),
        ("dock_splitter", look.dock_splitter_theme().style()),
        ("resizable_panels", look.resizable_panels_theme().style()),
        ("split_view", look.split_view_theme().style()),
    ];

    for (mode, revision) in [(ThemeMode::Light, 0), (ThemeMode::Dark, 0), (ThemeMode::Dark, 1)] {
        look.set_mode(mode);
        *source.revision.lock().unwrap() = revision;
        look.refresh().unwrap();
        let color = expected(mode, revision);
        for (name, binding) in &bindings {
            assert_eq!(button_background(&binding.theme()), color, "{name} {mode:?} {revision}");
        }
        for (name, resolved) in [
            ("avatar", look.avatar().resolve()),
            ("badge", look.badge().resolve()),
            ("callout", look.callout().resolve()),
            ("card", look.card().resolve()),
        ] {
            assert_eq!(resolved.root().color("background"), color, "{name} {mode:?} {revision}");
        }
        assert_eq!(
            accordion.resolve_trigger(InteractionState::default()).background,
            Some(color),
            "accordion {mode:?}"
        );
        assert_eq!(
            tree_view.resolve_row(InteractionState::default(), false).background,
            Some(color),
            "tree_view {mode:?}"
        );
    }
}

#[test]
fn the_sdk_look_has_no_disabled_fade_problems() {
    let look = SdkLook::new(ThemeMode::Light);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        look.set_mode(mode);
        assert_eq!(disabled_fade_problems(&look.style_theme()), Vec::<String>::new(), "{mode:?}");
    }
}

/// Every control with SDK `.lss`, by how an app gets it from the look. A new control fails this until it is
/// listed, which is the moment to give it a method if it needs one.
#[test]
fn every_styled_sdk_control_is_accounted_for() {
    const COVERAGE: &[&str] = &[
        // A template, theme or styled value of the same name on `SdkLook`.
        "checkbox",
        "radio",
        "switch",
        "button",
        "trigger_button",
        "toggle",
        "control_group",
        "radio_group",
        "toolbar",
        "textfield",
        "textarea",
        "selector",
        "autocomplete",
        // Composed by their builders: `menu_source`, `textfield_template` and `scrollbar_template`.
        "combobox",
        "search_selector",
        // `binding("popover")`, for `panel_style(..)`.
        "popover",
        // Geometry only: nothing to theme.
        "title_bar",
        "floating_menu",
        "popup_menu",
        "context_menu",
        "tooltip",
        "overlay_window",
        // Drawn with `resizable_panels` and a geometry read: `binding(..)`.
        "slide_panel",
        "slider",
        "progress",
        "stepper",
        "accordion",
        "pager",
        "tabs",
        "sidebar",
        // `binding("drag_preview")`.
        "drag_preview",
        "tree_view",
        "table",
        "listbox",
        "scrollbar",
        "dock_splitter",
        "resizable_panels",
        "split_view",
        // `binding("frame")`, for `style_source(..)`.
        "frame",
        "avatar",
        "badge",
        "card",
        "callout",
        "segmented",
        "color_chrome",
        // In `xgpui-luma-color`: give it `style_source()` through `set_active_color_style_source`.
        "color_ring",
        "color_arc",
        "color_slider",
        "color_field",
        // `selection_panel_menu_source`.
        "selection_panel",
    ];
    let names: Vec<String> = SdkLook::new(ThemeMode::Light)
        .style_theme()
        .stylesheet()
        .controls()
        .map(|control| control.name().to_string())
        .collect();
    assert_eq!(names, COVERAGE);
}
