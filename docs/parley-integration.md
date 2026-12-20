# Parley in Luma: technical report

Status as of 2026-12-16, `main` after `a4c96bcd`. Versions: `xgpui` 9.0.0, `xgpui-macos` 10.0.1, `xgpui-parley` 0.15.0, `parley` 0.14.0.

Tracking: [#105](https://github.com/gpui-luma-dev/xgpui-luma/issues/105) (text field), [#220](https://github.com/gpui-luma-dev/xgpui-luma/issues/220) (Luma text on Parley), [#586](https://github.com/gpui-luma-dev/xgpui-luma/issues/586) (follow-ups), [xgpui#621](https://github.com/gpui-luma-dev/xgpui/issues/621) (IME focus bug).

## Summary

- Every native app except `sdk-perf` starts on the Parley text system and lays plain text out as Parley paragraphs.
- The SDK has a Parley-capable text field and text area, `ParleyTextField`, beside the existing `TextField` and `TextArea`.
- The IME focus defect ([xgpui#621](https://github.com/gpui-luma-dev/xgpui/issues/621)) is fixed for mouse clicks in `xgpui-macos` 10.0.1; see [IME composition and focus](#ime-composition-and-focus-xgpui621).

## Why Parley

### The problem

GPUI's text path was built around flat lines on each platform's own text system. That left gaps for a control library:

- Plain text on Parley alone rejected right-to-left strings, and wrapped bidirectional text needs paragraph layout.
- Paragraph editing existed only on Parley, so a text control needed a second engine built on `shape_line` for native apps. Every caret, selection and wrapping fix landed twice.
- A control could not ask what the text system supported, set a base direction or language, or read a paragraph's content widths.
- GPUI's line breaker has no dictionary for Thai, so it breaks inside words.

### In XGPUI

The goal ([xgpui#13](https://github.com/gpui-luma-dev/xgpui/issues/13), [xgpui#325](https://github.com/gpui-luma-dev/xgpui/issues/325)) was better and right-to-left text behind an API that stays GPUI's:

- **Parley is an extension, not a replacement.** `xgpui-parley` is opt-in, and the native backend remains GPUI's default. Core took small, additive changes, which keeps upstream merges cheap.
- **One startup call opts an app in.** Existing `div().child("…")` and `StyledText` code gets paragraph layout without being rewritten.
- **A paragraph API in core.** Controls reach bidi, complex scripts, carets and selection through GPUI's text APIs, not Parley-specific element code. Native backends provide a left-to-right fallback, so one control implementation runs on both.
- **Typography the flat path lacks.** `typeset()` offers explicit direction and language, inline boxes and justification, and the backend supports variable font axes and color glyphs.

### In Luma

- **Correct text in every control that draws plain text.** Mixed and right-to-left labels wrap, truncate and align correctly with no template changes (#220).
- **A text field and area that edit bidirectional text**, with visual caret movement and per-line direction (#105).
- **A base for localization.** ICU line breaking at allowed points (the headless audit finds no bad breaks outside the one forced German break), and overflow wrapping for long words.
- **No lock-in.** An app chooses its text system at startup and can go back to native text. The older `TextField` and `TextArea` are unchanged.
- **One shaping engine on every platform**, so layout should differ less between them. This is an expectation; it has not been compared on Windows or Linux.

### Costs

- Text sits and wraps slightly differently from native text, so layouts need a visual pass.
- An application has to set up fonts and a default family.
- Luma carries two sets of text controls until a decision is made.
- Speed is not a claimed benefit. Scrolling performance in Luma has not been measured against native text.

## Layers

| Layer | Owns | Parley dependency |
|---|---|---|
| `parley` | Shaping, bidi, line breaking, layout | |
| `xgpui-parley` | `ParleyTextSystem`, `typeset()`, `install_text_layout`; re-exports `parley` | direct |
| `xgpui` (GPUI) | Text system trait, paragraph API, text layout provider, IME input handler | none |
| SDK (`crates/sdk`) | `controls::parley_text`, written against GPUI's paragraph API | tests only |
| Look crates | `ParleyTextField` builders that supply the theme | through the SDK |
| Apps | Choosing the text system at startup | `apps/parley`, XGPUI Lab |

The SDK's published code does not depend on `xgpui-parley`. An application chooses the text system, and the control uses whatever paragraph backend it finds.

## Three levels of text on Parley

Installing Parley does not move all text to Parley layout.

| Level | How to get it | What changes |
|---|---|---|
| Shaping | `Application::with_platform_and_text_system(.., ParleyTextSystem)` | Glyphs are shaped by Parley. Text is still laid out on GPUI's flat lines. |
| `typeset()` | `xgpui_parley::typeset::install` | `typeset("…")` elements are Parley paragraphs, with explicit direction and language. |
| Plain text | `xgpui_parley::install_text_layout` | `div().child("…")`, `StyledText` and `truncate()` are Parley paragraphs. Includes the `typeset()` engine. |

Behaviour that appears only at the plain-text level:

- Right-to-left and mixed text wraps and truncates correctly; `Left`/`Right` alignment acts as start/end.
- A flex item's minimum width is its longest word, so rows can shrink and wrap differently.
- `overflow_wrap_anywhere()` takes effect. It is ignored on flat lines.
- `TextLayout::line_layouts()` and `line_layout_for_index()` return nothing. Use `index_for_position` and `position_for_index`.

SDK code that calls `shape_line` stays on flat lines at every level: `TextField`, `TextArea`, the combobox and search selector placeholders, and the width measurement in tabs and autocomplete. The last two round their measurement up to a whole pixel to match plain-text layout (#612).

## Application setup

`apps/parley` (`luma-app-parley`) is used by Luma Studio, Radix Studio, Photolab, Plot Viz, the neumorphic demo and the four shells:

```rust
luma_app_parley::application().with_assets(Assets).run(|cx| {
    luma_app_parley::install(cx);
    // ...
});
```

- Fonts come from the system. `.SystemUIFont` maps to "System Font" on macOS, "Segoe UI" on Windows and "Noto Sans" on Linux, with fallbacks. The Windows and Linux choices are untested.
- `LUMA_TEXT_SYSTEM=native` starts an app on the platform's text system.
- If no Parley backend can be made, the app prints the reason and runs on native text.

XGPUI Lab does its own setup (`apps/xgpui-lab/src/main.rs`), with embedded sample fonts. It defaults to Parley and takes `--text-system=native`; it does not read `LUMA_TEXT_SYSTEM`.

Not switched: `sdk-perf` (keeps benchmarks comparable) and `docs-embed` (browser, no system fonts).

## The text control

Code: `crates/sdk/src/controls/text/parley/`, exported as `xgpui_luma::controls::parley_text`. Look builders: `xgpui_luma_look_radix::ParleyTextField` and `xgpui_luma_look_shadcn::ParleyTextField`. API details and test notes are in the [control's README](../apps/xgpui-lab/src/parley_lab/README.md).

- One control; `rows(n)` makes it a text area.
- Positions are byte offsets with an affinity. Left/Right move visually, and deletion removes grapheme clusters.
- Text layout, hit testing, carets and selection come from GPUI's paragraph API. On a native text system it uses GPUI's fallback paragraphs, which do not reorder mixed-direction text.
- It keeps the SDK's public names, theme types and interaction policies, with its own editing core.

### IME

The control implements `EntityInputHandler`; the marked (composing) range is underlined. Since #614, the SDK text field, text area and `ParleyTextField` clear their marked range on blur and keep the text.

## IME composition and focus (xgpui#621)

With `xgpui-macos` 10.0.0, a composition in progress was not discarded when focus moved to another text input.

| Input | Result |
|---|---|
| Japanese, pending phrase | The candidate window stays open, and the next keystroke inserts the whole phrase into the new field. The old field keeps its copy. Return in between submitted the new field. |
| U.S. dead key (Option-E, then `e`) | The new field can get `é`. Seen consistently between two Parley fields, less so between an SDK and a Parley field. |

**Fix:** `xgpui-macos` 10.0.1. On a mouse press that the input method does not use, while text is marked, it calls `discardMarkedText` and unmarks the old field. The text typed so far stays there. Luma needs only the lockfile update.

Retest on 2026-12-16 (macOS, two Parley fields and two text areas):

| Case | Result |
|---|---|
| Japanese, click another field while composing | Pass: window closes, nothing carried over, the next field composes normally |
| Japanese, click elsewhere in the same field | Pass |
| Japanese, click the other text area | Pass |
| Japanese, Tab while composing | The input method takes Tab for candidates; focus does not move |
| Dead key, then click another field | Pass: plain `e` |
| Dead key, then Tab | Pass: plain `e` |

Not covered: focus moved by code or a shortcut during a Japanese composition (the fix acts on mouse presses), and the SDK field.

**Workshop run, inconclusive:** on the Control Workshop text field page, with Japanese selected in the menu bar, both fields received Latin letters. The cause is unknown. Check it by hand: `just app-luma`, then Control Workshop → Text Field.

## Verification so far

| Area | Result |
|---|---|
| Headless control tests | Run on the Parley and native text systems |
| Japanese in Parley field and area (macOS 27.2.1) | Composition, live conversion, candidate placement, commit with Return, cancel with Escape (second press, area), composing across a wrap, undo: pass |
| U.S. dead keys | Composition, commit, mid-text, new line, wrap point, undo: pass |
| Manual use in XGPUI Lab | Done by the maintainer |
| Long German word | Headless audit: no overflow, one mid-word break |
| Parley in the nine other apps | Build and tests only; no recorded visual pass |

CI runs only Compile Check. Tests are run locally on macOS.

## Left over

### Testing scenarios

| Scenario | How |
|---|---|
| IME focus change from code or a shortcut | Move focus during a Japanese composition without a click |
| Japanese on the Workshop text field page, and in SDK `TextField` / `TextArea` | `just app-luma`, then Control Workshop → Text Field. One run received Latin letters. |
| Candidate selection | Pick from the list and press Return. One run needed a second Return to finish. |
| Chinese and Korean input | Composition, commit, cancel, focus change, in field and area |
| VoiceOver / Accessibility Inspector | Role, value, placeholder, label, selection. GPUI's limits on editable text apply (see #105). |
| Long words | `just app-lab --open "Localization QA"`, German panel |
| Visual pass on every app | Run each, then again with `LUMA_TEXT_SYSTEM=native`. Check position, wrapping, truncation, tabs, menus, tables, emoji and both themes. |
| Tab and autocomplete widths | The rounding premise behind #612 was measured on `xgpui` 7; measure it again |
| Scrolling performance | A large data table on Parley against native text (#220) |

Earlier lab comparisons on an older `xgpui` saw text about 2 px lower on Parley, some different wrap points and slightly tighter emoji spacing (#586).

Windows and Linux testing is deferred.

### Known gaps

- The SDK `TextField` draws no underline while composing.
- The control's README still describes some lab-era details (the template's location, the Parley launch flags).
- #105 lists upstream GPUI limits (bidi layout, platform IME, Thai and combining marks, accessibility) that have no test or manual check yet.

### Design decisions

- Share the SDK's editing core or keep the control's own. The SDK helpers use character indices and logical movement; this control uses byte positions with affinity and visual movement.
- One control with `rows(n)`, or separate field and area controls.

## Possible future tasks

| Task | Notes |
|---|---|
| Direction setting and mirroring (#220) | Per app or window: sidebar and dock sides, tab order, slider direction, chevrons, popover anchoring. Needs a design; `Locale::direction()` in `xgpui-luma-l10n` is not mapped to anything yet. |
| Base direction for neutral-first labels | An RTL interface needs `Fixed(Rtl)` for labels that start with digits or Latin names (#586) |
| Directional isolates for values in translated text | Keeps "536.6 us" from reordering (#220) |
| Move `shape_line` controls to paragraphs | Combobox and search selector placeholders, then the older text controls if they are kept |
| Decide the future of `TextField` / `TextArea` | Keep both sets, or make the Parley control the default once validation is done |
| Parley in the browser docs | `docs-embed` needs bundled fonts |
| Shared app setup for XGPUI Lab | Use `apps/parley` with the lab's fonts, so there is one setup path |
| Large documents (#112) and rich text (#114) | Deferred |
| Labels out of controls (#599) | Affects which text controls lay out themselves |
