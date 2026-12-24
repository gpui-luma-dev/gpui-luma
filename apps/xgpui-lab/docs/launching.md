# Launching a page and taking snapshots

> The docs site's *XGPUI Lab App* page (`docs/xgpui-lab.html`) repeats these
> options. Update it when you add or change one, or it drifts.

## Start the Lab on a page

```bash
cargo run -p xgpui-lab -- --open "xgpui-media/Image Filters"
cargo run -p xgpui-lab -- --open Typography --theme light
cargo run -p xgpui-lab -- --open "Shell Lab" --hide-nav
cargo run -p xgpui-lab -- --list-pages
```

- `--open PAGE` starts on that page and expands its section in the sidebar.
  `PAGE` is `section/page` as `--list-pages` prints it, or a page name alone when
  it is unique (`Typography`). Matching ignores case. An ambiguous name
  (`Gamut Mapping`) lists the full names to choose from.
- `--theme light|dark` starts in that theme.
- `--hide-nav` starts with the navigation panel closed; the titlebar toggle
  reopens it at its normal width.
- `--size WIDTHxHEIGHT` sets the window size (at least 720x480; default 1440x880).

## Capture one page

```bash
cargo run -p xgpui-lab -- --open "Color Spaces" --size 1440x900 --capture /tmp/color-spaces.png
```

`--capture PNG` opens the normal Lab window on the page, waits for it to settle
(`--settle MS`, default 3000), saves the window's rendered frame and quits. It
captures exactly what you see, including the titlebar and sidebar.

## Regression snapshots

[`scripts/lab_snapshots.py`](../scripts/lab_snapshots.py) builds once and captures
pages in dark and light, then compares two runs:

```bash
python3 apps/xgpui-lab/scripts/lab_snapshots.py capture target/lab-snapshots/before
# change code
python3 apps/xgpui-lab/scripts/lab_snapshots.py capture target/lab-snapshots/after
python3 apps/xgpui-lab/scripts/lab_snapshots.py compare target/lab-snapshots/before target/lab-snapshots/after
```

- By default it captures the `LabScreen` pages. Use `--page` (repeatable),
  `--theme` and `--size` for others. `--hide-nav` captures the page without
  the navigation panel.
- `compare` reports `same`, `CHANGED` and `MISSING`, and exits non-zero when
  anything changed. Byte-identical PNGs are identical renders. With ImageMagick
  installed it also counts differing pixels and writes highlighted diffs to
  `after/diff/`.
- Keep the size and theme the same between runs. Animated pages (waves, video,
  sweeps) differ from run to run; leave them out or expect changes.
- Each capture opens a native window, so run it on a machine where that is fine.

### Zeta Mapping

Zeta Mapping starts playing immediately. To compare fixed poses, run the
[headless graph test](../src/curve_lab/tests.rs) with a native GPU backend.

```bash
cargo test --locked -p xgpui-lab --features test-support --bin xgpui-lab paused_zeta_review_frames
```

The test draws the App Lab page at 1280 × 900 and 1× scale. It pauses at
0%, 25%, 50%, 72% and 100% with σ = 0.5, then repeats 72% with σ = 0.7.
It checks trace visibility and compares the graph across poses, themes and
redraws in memory. The comparison excludes the inset and controls so changes
there cannot hide a frozen plot. Text uses a headless stub. The upstream
[Zeta capture task](https://github.com/gpui-luma-dev/xgpui/blob/74db8f3d4b9bcd83e2b840af2ff5cb341ad2e2b0/apps/xgpui-ext-lab/curve-lab/src/review.rs)
saves full screenshots of the upstream lab and times CPU drawing separately
from GPU rendering and readback.

Keep the [CPU baseline](https://github.com/gpui-luma-dev/xgpui/blob/74db8f3d4b9bcd83e2b840af2ff5cb341ad2e2b0/apps/xgpui-ext-lab/extensions-web/src/curve/zeta_review.rs)
upstream. It times evaluation, Bézier fitting, arc-length measurement and
path construction in a fixed 900 × 600 viewport. Both labs use the same
12,289 samples, fit tolerance of 0.002 and curve stroker. The baseline skips
App Lab's layout, camera and interactive trace trimming. App Lab's
[model tests](../src/curve_lab/zeta.rs) check fitting accuracy and arc-length
mapping at the same three σ values (0.1, 0.5 and 0.9).

## Parley CPU frame comparisons

Open **xgpui-parley → Scrolling** and select **Compare CPU frames**. This pauses
live playback. The comparison runs on a headless Parley backend even when the
shell uses native text. Cancel the run with **Cancel** or leave the page.
Completed results stay in memory until the next run. **Export JSON…** saves both
workloads to a file you choose.

- **Layout cost** draws 100 labels, 40 wrapped paragraphs and 40 truncated
  cells. Compare flat GPUI lines and Parley provider layout over 60 frames per
  case. Cold uses new strings, warm repeats a page and reflow alternates the
  paragraph width between 220 and 260 px.
- **Scrolling table** compares flat lines, provider layout and explicit
  `typeset()` elements. All three use the same 5,000 multilingual rows.
  Each of 120 frames advances by eight rows and checks that exactly the
  intended 24 rows are visible.

Each case starts with fresh caches and discards five warm-up frames. The table
shows nearest-rank p50, p90 and p95 CPU draw times in milliseconds. These
exclude GPU work and display pacing. Use a release build for comparisons.

These commands run each case without a display and save its report.

```bash
cargo run --release -p xgpui-lab -- --parley-benchmark layout-cost --output target/parley-layout
cargo run --release -p xgpui-lab -- --parley-benchmark scrolling-table --output target/parley-table
```
