# Migrating to GPUI-Luma 4.0

4.0 brings the work done in xgpui-luma back to GPUI-Luma. It runs on
`gpui-unofficial` 2.3.0, the same version 3.0 uses. It has many breaking API
changes: update the crate versions, then follow the compile errors.

## Versions

```toml
gpui = { package = "gpui-unofficial", version = "=2.3.0" }
gpui-luma = "4.0"
gpui-luma-look-shadcn = "4.0"
```

`gpui-luma-color`, `gpui-luma-look-radix` and `gpui-luma-plot` share the version.
`gpui-luma-l10n` is new.

## Coming from 2.0

3.0's framework changes apply too:

- **Linux:** add the `wayland` and `x11` features to `gpui_platform`.
- **Browser:** replace `gpui-web-gpui-unofficial` with
  `gpui-platform-web-gpui-unofficial`.
- **Opening windows:** `open_window` returns a `Task`; await it in `cx.spawn`.
- **Custom elements:** remove `IntoElement` implementations from types that
  implement `Element`.
- **Paths:** write `gpui::Path`, not `Path<Pixels>`.

## Callbacks

| 3.0 | 4.0 |
| --- | --- |
| Button and toolbar `on_click` | `on_activate` |
| Toolbar `on_change` | `on_item_value_changed` |
| Tree view `on_node_activated` | `on_activate` |
| Tree view `on_node_expanded`, `on_node_collapsed` | `on_expanded_changed` |
| Tree view `on_active_node_changed` | `on_active_item_changed` |
| Tree view `on_row_hover_changed` | `on_item_hover_changed` |

## Styling

The `.lss` style language (`gpui_luma::style::lss`) is now the source of every
control's appearance.

| Removed | Replacement |
| --- | --- |
| `*Look` types and look closures (`ContextMenuLook`, `PopupMenuLook`, `TextFieldLook` and others), `Default*Theme` types, `*ColorTable` and `*ColorRule` types | Pass a `gpui_luma::style::StyleBinding`, or use style overrides |
| Semantic size types (`ControlSize`, `ButtonSize`, `Size`) and `set_size` / `with_size` | The SDK has no size axis. Looks own it; for Shadcn use `.size(ShadcnSize::Lg)` |
| `trigger_on_pointer_down(false)` | `.open_on(TriggerOpenOn::Never)` |
| Theme inspectors and the `inspect` feature of `gpui-luma-look-shadcn` | None; remove the feature from `Cargo.toml` |
| `[common.*]` stylesheet sections | `.lss` token and control files |

## Color and text

- `EncodedRgb`, `GamutMapping`, `Hsl`, `Hsv`, `LinearRgb`, `LinearRgba`,
  `Oklch` and `RgbSpace` come from `xgpui-color` and are re-exported from
  `gpui_luma::color`.
- The wide-gamut types `Gamut` and `DisplayP3Color` are removed.
- Controls mirror layout, keyboard navigation and popups in right-to-left
  locales.

The tables cover the common cases, not every removed item.
