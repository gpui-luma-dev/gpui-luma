# Parley text field

`ParleyTextField` is a text field and text area edited through GPUI's paragraph API on the Parley text system. It lives in the SDK as a new control beside `TextField` and `TextArea` (#105), so an application can use either text system's controls or swap between them. This README covers how to test it, its public API, and how it differs from the SDK's conventions.

The control is `crates/sdk/src/controls/text/parley/`, exported as `xgpui_luma::controls::parley_text`. The Radix and Shadcn builders are `ParleyTextField` in `xgpui-luma-look-radix` and `xgpui-luma-look-shadcn`. This lab keeps the screens (`native.rs`, `text_field/page.rs`).

## Testing

### Headless tests
They run on a Parley-backed `TestAppContext`, and no window opens:

```bash
cargo test -p xgpui-luma --features test-support --lib controls::text::parley
cargo test -p xgpui-lab --features test-support --bin xgpui-lab text_field
```

The first runs the control's tests in the SDK on a Parley backend with sample fonts (`crates/sdk/tests/fonts`); the second runs the lab page and the look builders' paint check; the look crates test their own resolution (`cargo test -p xgpui-luma-look-radix -p xgpui-luma-look-shadcn parley_textfield`). The same tests on GPUI's headless native text system (`just lab-parley-test-native`), whose fallback paragraphs align to the base direction but don't reorder mixed text (xgpui#325). Checks of bidirectional reordering skip there:

```bash
PARLEY_FIELD_TEXT_SYSTEM=native cargo test -p xgpui-luma --features test-support --lib controls::text::parley
```

| File | Covers |
|---|---|
| SDK `parley/tests.rs` | editing, IME, selection, drag capture and autoscroll, text areas, per-line direction, options, theme resolution, template chrome, accessibility, undo and redo |
| SDK `parley/sdk_parity_tests.rs` | the SDK's text field and text area tests, ported; each names the SDK test it covers |
| look crates `parley_textfield*.rs` | each look's resolution (explicit, ambient, built-in), its variant, style and size axes, and option forwarding |
| lab `text_field/page.rs` | the lab page's screens, and that both look crates' builders paint on Parley |

Test-writing notes:
- The `Fixture` window is `WIDTH` (240px) wide. The field is also the window's root view, so both frames lay it out at the same width.
- GPUI's test windows build no accessibility tree. The accessibility test reads the control's focused element, as the SDK's accessibility tests do.

### Performance measurements
These are manual and ignored by default. Run them in release:

```bash
cargo test --release -p xgpui-lab --features test-support --bin xgpui-lab measure_ -- --ignored --nocapture
```
- `measure_parley_text_area_hot_paths` uses the SDK text area's text and workloads, so the two can be compared.
- `measure_long_one_line_field` covers 10 K, 100 K and 1 M characters.

### In the app
The control works on any text system with GPUI paragraph layout (`paragraph_support().supports_layout()`). On Parley it is fully bidirectional. On native text systems it uses xgpui#325's fallback paragraphs: wrapping, carets, selection and editing work, and each line aligns to its base direction's start edge (right for Hebrew or `direction(RightToLeft)`), but mixed text keeps the native line order rather than full bidirectional layout.

```bash
# Standalone Parley window, opened on the text field tabs
cargo run -p xgpui-lab -- --native-text-backend=parley --text-field
```
Its tabs are Text Fields, Composition, Text Right-to-left, Text Areas, Text Scrolling and Text States. Each has a hint on what to try.

```bash
# The main XGPUI Lab on Parley: xgpui-parley › Text Field
cargo run -p xgpui-lab -- --text-system=parley
```
The main lab uses Parley by default. Pass `--text-system=native` to compare the native fallback. On Composition, start a dead key or IME in A and click B. The readouts show focus, marked text and committed text for each field. Only a text system without paragraph layout gets the relaunch note.

## Public API

### Building
`ParleyTextField::new(id)` returns the look-neutral `ParleyTextFieldBuilder`, and `.spawn(cx)` returns an `Entity<ParleyTextField>`. The control, its template and this builder know no look: they draw from an SDK `TextFieldTheme` (the SDK's default when none is given). A look contributes only the theme, through a look-owned builder in the look crate that forwards every option below: `xgpui_luma_look_radix::ParleyTextField` (Radix look, variant, size) or `xgpui_luma_look_shadcn::ParleyTextField` (Shadcn look, style, size). Each resolves explicit look, else ambient global, else built-in, when the control is built, then spawns the neutral builder (`into_neutral()` gives it without spawning).

| Group | Methods |
|---|---|
| Theme (neutral) | `theme(Arc<dyn TextFieldTheme>)`, `overrides`, `with_template_modifier` |
| Look (Radix-owned) | `xgpui_luma_look_radix::ParleyTextField`: `look(&Look)`, `variant`, `classic`, `surface`, `soft`, `size(TextFieldSize)` |
| Look (Shadcn-owned) | `xgpui_luma_look_shadcn::ParleyTextField`: `look(&ShadcnLook)`, `style(ShadcnTextFieldStyle)`, `size(ShadcnSize)` |
| Content | `value`, `placeholder`, `font`, `rows(n)` (makes it a text area) |
| Options (SDK names) | `enabled`, `prefix_icon`, `tab_stop`, `compact`, `full_width`, `clean_on_escape`, `select_all_on_tab_focus`, `propagate_home_end_to_parent`, `max_clipboard_paste_bytes`, `validator` |
| Lab additions | `allow_tab_character`, `aria_label`, `direction(TextDirection)` (base direction of every line; `Auto` by default, so an empty or digits-only right-to-left field needs `RightToLeft`) |
| Callbacks (SDK `EventCallbacks`) | `on_event`, `on_value_changed`, `on_commit`, `on_submit`, `on_focus_changed`, `on_hover_changed` |
| Counters (control) | `change_count`, `submit_count`, `focus_count`, `blur_count`, as the SDK text field's. `ParleyTextFieldEvent` is `#[non_exhaustive]`; `Commit` fires once when focus leaves after an edit (a `Submit` or `set_value` resets the baseline), in a text area too |

The look resolves in this order: the explicit `look`, then the ambient `Look` global, then `Look::built_in()`.

### Control (`ParleyTextField`)
| Group | Methods |
|---|---|
| Value | `value()` (line breaks as `\n`), `set_value` (no `Change` event; clears undo) |
| State | `set_enabled`, `is_enabled`, `set_invalid`, `is_invalid`, `set_validator`, `is_focused`, `set_size`, `set_placeholder`, `set_tab_stop`, `set_clean_on_escape`, `set_max_clipboard_paste_bytes` |
| Editing | `select_all`, `copy_selection`, `cut_selection`, `paste`, `undo`, `redo`, `can_undo`, `can_redo` |
| Inspection | `is_multiline`, `selection()` (byte positions with affinity), `scroll`, `layout_error` |

### Events
`ParleyTextFieldEvent` has `ValueChanged { value }`, `Submit { value }` and `FocusChanged { focused }`. These are the SDK `TextFieldEvent` variants and fields.

## Differences from the SDK's conventions

`crates/sdk/src/controls/text/` follows the same pattern as the other SDK controls. This prototype matches its **public names** and reuses its **types**, `TextFieldTheme`, `TextFieldLook`, `TextFieldState`, `TextFieldTemplate` and `TextFieldRenderModel`, but not its **structure**:

| SDK convention | This prototype |
|---|---|
| One directory per control: `mod`, `model`, `state`, `template`, `theme`, `control`, `callback` | `mod.rs` holds the model, state and event types; `control`, `layout`, `editing`, `input`, `render`, `ime` and `text` hold the control, layout and hit testing, edits and undo, keys and pointer, painting, IME and text helpers, as the SDK's `control/{mod,layout,input,chrome}` do |
| A separate `textfield` and `textarea`, each with its own model, template and control | One control; `rows(n)` makes a text area, and `stacked.rs` is roughly the counterpart of `textarea/control/layout.rs` |
| Shared editing in `text/editing.rs` (`handle_key_down`, `EditableTextPolicy`, `KeyHandlingResult`) on character indices | Editing written inline, on byte positions with direction affinity |
| Look-neutral SDK builder (`template(..)`, `size(ControlSize)`), with a look-owned builder on top (`radix::TextField`) | The same split: a look-neutral builder (`theme(..)`, no look or size) with `ParleyTextField` in each look crate on top; the template is the lab's, not `template(..)` |
| The template draws the text from the render model | The lab's `ParleyFieldTemplate` draws the chrome and takes the Parley text as a content slot (`FieldChrome` carries only what the chrome draws). `render_area` does the same for a text area (`AreaChrome`), with the resize handle: a drag sizes it from 1 to 40 rows as the SDK's does. The area shows the SDK's vertical `Scrollbar` while its text overflows, synced both ways, and takes the SDK's three wheel settings (`wheel_scroll_policy`, `scroll_boundary_policy`, `wheel_focus_scope`; default `DOCUMENT`, so the wheel chains at the ends). `pointer_focus_policy` (`Focus` or `Preserve`) takes effect for a text area; a one-line field always focuses on a press, as the SDK field does. `Preserve` keeps focus here by claiming the press in the capture phase: GPUI focuses a pressed focusable element unless the press is marked handled first, and the SDK text area's setting did not keep focus for that reason (a probe test confirmed it; the SDK fix is #596, on `main` once merged) |
| `AttachmentHost` for role, tooltips and description | The same: `help`, `tooltip` and `clear_tooltip` work on the entity (`TooltipEntityExt`) and the help text is the accessible description; the role, value, placeholder and label are set directly on the focused element |
| `observe_theme_revision` invalidates caches | The same: a theme revision change clears the width cache and repaints; the look is otherwise resolved every frame |
| `TextFieldEventExt` on the entity, and the `TextField` alias for `Entity<TextFieldControl>` | `ParleyTextFieldEventExt` on `Entity<ParleyTextField>`; no alias, the control type `ParleyTextField` is the handle's type (`Entity<ParleyTextField>`), and `ParleyTextField::new(id)` starts a builder |
| Control setters `set_template`, `set_font_family`, `set_overrides` | the same |
| Tests inside each module (`#[cfg(test)] mod tests`) | Tests in `tests.rs` and `sdk_parity_tests.rs` beside the module |
| Disabled or invalid fields drop the focus ring's room (a known SDK bug, #105, #110) | A transparent ring keeps the room, so the size never changes |

Now in the SDK, the control follows the SDK's layout except for these, recorded on #105:
- One control: `rows(n)` makes a text area, instead of separate field and area controls.
- Its own editing core. The SDK's shared `handle_key_down` and editing helpers work on character indices and logical movement; this control works on byte positions with direction affinity and moves visually. Sharing would need a position-model-agnostic core extracted from the SDK's existing text field and text area, which is a separate design decision.
