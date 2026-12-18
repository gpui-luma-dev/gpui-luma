# Menu and selection text

The SDK keeps application identity, display text, and template output separate.
All text in these controls still uses literal `SharedString` values.

## Identity and events

Use a unique, stable item ID for application state and commands. Labels can
repeat, change, or be empty. A filtered row's visible position can change on
each keystroke. Autocomplete now exposes the source ID to its items template,
so a template can use the same key that selection events report.

| Control | Event | Meaning |
| --- | --- | --- |
| PopupMenu, ContextMenu, SplitButton | `Select` | An enabled leaf was activated. Submenu parents and separators do not select. |
| Selector | `SelectionChanged` | The user chose a different item. Replacing items or changing the placeholder does not emit a selection. |
| ComboBox, Autocomplete, SearchSelector | `Select`, `Complete` | The chosen item's ID and plain label are captured together. `QueryChanged` reports user input separately. |
| SelectionPanel | `Activate` | The item ID identifies the action. Source and visible indices locate the row at activation. |

Where the event carries `label`, it is a snapshot of the item's plain text.
Use `item_id` to look up current text later. A custom template can draw richer
content without changing what callbacks receive.

## Migrating callers

- Supply `.label(...)` on menu triggers, context targets and built-in rows that
  need text. Custom `SelectorItemLike` and `SelectionPanelItemLike` implementations
  should implement `label()` when they need a plain label. Omitted labels are
  empty. An icon-only or custom face may still need an explicit accessible name.
- Use `SelectorBuilder::placeholder` and `Selector::set_placeholder` for the
  unselected trigger. The existing `label` and `set_label` methods remain aliases.
  Selecting an item whose label is empty still counts as a selection.
- Set `placeholder` explicitly on ComboBox, Autocomplete and SearchSelector to
  retain a prompt. SearchSelector's `search_placeholder` belongs to the popup
  input. These hints default to empty. The separate `no_matches_text` setting
  retains the default “No matches” and never creates an item.
- `ThemedSelectorTemplate::with_selected_item_template` customizes the selected
  trigger independently. Without an override, the trigger continues to reuse
  the popup row template. Neither template runs for the placeholder.

The SDK owns these semantics across looks. The shared filterable
`SelectionItem` keeps its public fields, constructor and import paths.
`label_text()` provides the same plain text to filtering, templates and events.
The changes preserve callback signatures and introduce no serialized data changes.

## Deferred work

Message storage, translation lookup, live locale updates and writing direction
remain separate work. Before supporting live changes, decide how to refresh
a committed value without overwriting an in-progress query. Review search
matching, measured text widths, empty results and split-button accessibility
instructions together. Keep language-specific rules out of look styles.
