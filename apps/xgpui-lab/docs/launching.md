# Launching a page and taking snapshots

Run `just app-lab` from the repository root. The Lab opens **Introduction**
in dark mode and requests a **1400 × 1000** window in logical pixels.
Select a crate name on Introduction to reveal its folder in **XGPUI Lab
Explorer**, then select an example in the sidebar. **XGPUI Demonstrations**
groups the color tools, gradient workshops, standalone benchmarks and vgpu examples.

Keep the [public overview](../../../pages/xgpui-lab.html) in sync with this guide.

## Start the Lab on a page

```bash
just app-lab --list-pages
just app-lab --open "xgpui-curve/Zeta Mapping"
just app-lab --open "xgpui-gpu-interop/Interop Boids" --theme light
just app-lab --open "Color & Gamut/Chromaticity & Gamut" --hide-nav
just app-lab-nativetext --open "xgpui-parley/Text Field"
```

- `--list-pages` prints each section name and page ID without opening a window.
  Check your build for `xgpui-color/White Balance` (ICC v4 export),
  `xgpui-shader/Continuous Corners` (smoothing and backdrop blur fallback)
  and `xgpui-shell/Native Views` (a separate AppKit window on macOS).
- `--open PAGE` accepts the printed route or its English sidebar label. Matching
  ignores case. A unique page name like `Typography` works alone. Qualify
  `Mesh Lattice` as `xgpui-curve/Mesh Lattice` for geometry or
  `Gradients/mesh-lattice` for the gradient workshop.
- `--theme light|dark` starts in that theme.
- `--hide-nav` closes the sidebar. Its title bar button reopens it.
- `--size WIDTHxHEIGHT` overrides the requested size. The minimum is `720x480`.
- Parley is the default text system. The Lab falls back to native text if Parley
  fails to initialize. `just app-lab-nativetext` passes `--text-system=native`.

## Rendering requirements

- **Shader** includes Gradient Paints, WGSL Paints, Grid, Seascape and Pastel
  Waves. The native Waves renderer uses Metal on macOS, D3D11 on Windows and
  wgpu on Linux. Brushes and Layer Effects request SDR for backdrop capture.
  The optional `grid-wgpu` feature adds a backend comparison to the Grid benchmark.
- **Video Frames** generates synthetic BGRA frames. macOS uses Metal and also
  offers NV12. Windows uses D3D11. Linux playback requires a build with the
  Vulkan DMA-BUF source and a compatible device and driver. The page can be
  listed even when the source is unavailable.
- **Wide Color Fills** reports whether wide-gamut output is active. Check the
  output mode before comparing Display P3 and sRGB.

## Find a benchmark

| Where to look | What to measure |
| --- | --- |
| `xgpui-gamut/Benchmarks` | Wide-gamut rendering and SDR comparisons |
| `xgpui-svg/Benchmarks` | SVG parsing and rasterization |
| Standalone Benchmarks | Quad Composition (`Quad Benchmark`) and Color Field (`Color Field Benchmark`) |
| Color Renderers | Measurements inside Color Fields and Rings & Arcs |
| xgpui-parley | CPU diagnostics in Text Shaping and Scrolling |

For command-line runs, pass a case and an output directory to `--media-benchmark`,
`--parley-benchmark`, `--shader-benchmark`, `--gamut-benchmark`, `--svg-benchmark`
or `--standalone-benchmark`. Some cases open native windows. Use a release build
for timings.

```bash
just app-lab --release --shader-benchmark grid --output target/lab-grid
just app-lab --release --media-benchmark video --output target/lab-video
```

## Capture one page

```bash
cargo run -p xgpui-lab -- --open "Color Spaces" --size 1440x900 --capture /tmp/color-spaces.png
```

`--capture PNG` requires `--open`. It opens the Lab, waits for the page to settle
(`--settle MS`, default 3000), saves the rendered window at display scale and quits.
Use `--hide-nav` to leave the sidebar out.

## Regression snapshots

[`scripts/lab_snapshots.py`](../scripts/lab_snapshots.py) builds once and captures
pages in dark and light, then compares two runs:

```bash
python3 apps/xgpui-lab/scripts/lab_snapshots.py capture target/lab-snapshots/before
# change code
python3 apps/xgpui-lab/scripts/lab_snapshots.py capture target/lab-snapshots/after
python3 apps/xgpui-lab/scripts/lab_snapshots.py compare target/lab-snapshots/before target/lab-snapshots/after
```

- The script has its own page list, 1440 × 900 window and 4000 ms delay.
  Override them with `--page` (repeatable), `--size` and `--settle`.
  Use `--theme` for one theme or `--hide-nav` to close the sidebar.
- `compare` reports `same`, `CHANGED` and `MISSING`, and exits non-zero when
  anything changed. Byte-identical PNGs are identical renders. With ImageMagick
  installed it also counts differing pixels and writes highlighted diffs to
  `after/diff/`.
- Keep the size and theme the same between runs. Animated pages (waves, video,
  sweeps) differ from run to run; leave them out or expect changes.
- Each capture opens a native window, so run it on a machine where that is fine.
