# Shell demo apps

Full-window reference apps for shell layouts using the shared shadcn theme CLI.

## Run

```bash
just shell-chat
just shell-2026
cargo run -p luma-shell-detached -- default
cargo run -p luma-shell-split-titlebar -- default
cargo run -p luma-shell-vscode -- default
```

Pass `default` or any built-in shadcn theme stem (e.g. `jarvis`, `retro-arcade`) as the first CLI argument.

## Variants

| Package | Shell recipe |
|---|---|
| `luma-shell-chat` | Collapsible navigation and inspector panels around an empty workspace |
| `luma-shell-2026` | Persistent icon rail and a collapsible sidebar inside an inset canvas |
| `luma-shell-detached` | Independent nav/content surfaces; menu toggle in content |
| `luma-shell-split-titlebar` | Full-window `ResizablePanels` (title bar included in each pane) |
| `luma-shell-vscode` | VS Code workbench shell: Customize Layout regions (Primary Side Bar, Editor, Status Bar) |

Shared code lives in `luma-shell-common`.

## Chat shell

Run `just shell-chat` from the repository root. The left sidebar starts open
and the right inspector starts closed. Each has its own title bar toggle.
Use the sun or moon beside the inspector toggle to switch the current theme
between light and dark mode.

- Hover over either closed panel’s toggle to preview it. Move off the panel or
  select a row to dismiss the preview.
- Click the toggle to pin the panel open. Click again to close it.
- Drag a divider to resize its panel or double-click it to close the panel.

The center workspace is empty. Navigation and inspector rows use sample data.
The history buttons are placeholders.
