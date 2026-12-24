# gpui-luma-plot

Source repository: [gpui-luma-dev/gpui-luma](https://github.com/gpui-luma-dev/gpui-luma).

Native charts for **GPUI**, built with GPUI-Luma. Separates data, plot specifications,
presentation, and views. Supports Cartesian line, area, and bar charts,
pie and donut charts, radar charts, and radial charts.

Built on [gpui-unofficial](https://docs.rs/gpui-unofficial/2.3.0/gpui/) and the [GPUI-Luma SDK](https://github.com/gpui-luma-dev/gpui-luma/tree/main/crates/sdk).

## Installation

```sh
cargo add gpui-luma@3.0 gpui-luma-plot@3.0
cargo add gpui-unofficial@=2.3.0 --rename gpui
```

Rust imports use `gpui_luma_plot`.

## Usage

```rust,no_run
use gpui_luma_plot::{CartesianChartBuilder, Dataset, DatasetError, LineLayer, Sample, Series};

fn chart() -> Result<(), DatasetError> {
    let data = Dataset::new().with_series(Series::new(
        "temperature",
        "Temperature",
        [Sample::new(0.0, 18.0), Sample::new(1.0, 21.0)],
    ))?;
    let _view = CartesianChartBuilder::new(data)
        .line(LineLayer::new("temperature"))
        .build();
    Ok(())
}
```

See the [Plot Viz examples](https://github.com/gpui-luma-dev/gpui-luma/tree/main/apps/luma-plot-viz) for styling,
interaction, and chart families.

## Build

From the repository root, run `cargo check -p gpui-luma-plot`.

## License

Apache-2.0. See [LICENSE](LICENSE). Third-party material retains its own license terms.
