"""Compile HTML examples without launching an application."""

from html.parser import HTMLParser
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = {
    "accessibility.html": [0, 1],
    "motion.html": [0, 1, 2, 3, 4],
    "drag-drop.html": 0,
    "plot-interaction.html": 0,
    "plot-view-state.html": 0,
    "plot-performance.html": 0,
    "plot-pie.html": 0,
    "plot-radar.html": 0,
    "plot-radial.html": 0,
    "plots.html": 1,
    "plot-cartesian.html": 0,
    "plot-styling.html": 0,
    "layout.html": 0,
    "composition.html": 0,
    "button.html": [0, 1],
    "icon-button.html": 0,
    "tooltip.html": 0,
    "listbox.html": [0, 1],
    "checkbox.html": 0,
    "switch.html": 0,
    "toggle.html": 0,
    "getting-started.html": 1,  # Cargo.toml precedes the complete Rust application.
    "look-radix.html": [0, 1],
    "localization.html": [7, 8],
    "look-shadcn.html": 0,
    "look-sdk.html": [0, 1, 2],
    "architecture.html": 3,
    "looks.html": 0,
    "create-look.html": [0, 1, 2],
    "accordion.html": [0, 1],
    "autocomplete.html": 0,
    "context-menu.html": 0,
    "control-group.html": 0,
    "dock-splitter.html": 0,
    "icon-group.html": 0,
    "overlay-window.html": 0,
    "pager.html": 0,
    "progress.html": 0,
    "popover-button.html": 0,
    "popup-menu.html": 0,
    "radio-button.html": 0,
    "radio-group.html": 0,
    "resizable-panels.html": 0,
    "scrollbar.html": 0,
    "search-selector.html": 0,
    "selection-panel.html": 0,
    "selector.html": 0,
    "sidebar.html": [0, 1],
    "stepper.html": 0,
    "slider.html": 0,
    "colors.html": 1,
    "color-slider.html": [0, 1, 2],
    "color-field.html": 0,
    "color-ring.html": 0,
    "color-arc.html": 0,
    "color-swatch.html": 0,
    "split-button.html": 0,
    "control-specialization.html": 0,
    "floating-menu.html": 0,
    "selector-list.html": 0,
    "slide-panel.html": 0,
    "split-view.html": 0,
    "table.html": [0, 1],
    "tabs.html": [0, 1, 2],
    "textarea.html": 0,
    "textfield.html": 0,
    "toolbar.html": 0,
    "tree-view.html": [0, 1],
    "combobox.html": 0,
}


# Pages whose examples are separate programs rather than parts of one.
STANDALONE = {"create-look.html", "look-sdk.html"}

# Blocks made of statements, each compiled as a function body with these extra parameters.
CONTEXT = "cx: &mut gpui::Context<Example>"
FRAGMENTS = {
    "architecture.html": ([0, 1, 2, 4], CONTEXT),
    "frame.html": ([0], CONTEXT),
    "scroll-container.html": ([0], CONTEXT),
    "popup-scroll-surface.html": ([0], CONTEXT),
    "style-language.html": ([4], "look: gpui_luma_look_shadcn::ShadcnLook"),
    "avatar.html": ([0, 1], CONTEXT),
    "badge.html": ([0, 1], CONTEXT),
    "callout.html": ([0, 1], CONTEXT),
    "card.html": ([0, 1], CONTEXT),
    "segmented.html": ([0, 1], CONTEXT),
    "title-bar.html": ([0], CONTEXT),
    "hover-card.html": ([0], CONTEXT),
    "checkbox-group.html": ([0], CONTEXT),
    "look-radix.html": ([2, 3], ""),
}


class CodeBlocks(HTMLParser):
    def __init__(self):
        super().__init__()
        self.blocks = []
        self.current = None

    def handle_starttag(self, tag, attrs):
        if tag == "pre":
            self.current = []

    def handle_data(self, data):
        if self.current is not None:
            self.current.append(data)

    def handle_endtag(self, tag):
        if tag == "pre" and self.current is not None:
            self.blocks.append("".join(self.current))
            self.current = None


def code_blocks(page):
    parser = CodeBlocks()
    parser.feed((ROOT / "pages" / page).read_text())
    return parser.blocks


def example_source():
    modules = ["#![allow(unused)]"]
    for page in EXAMPLES | FRAGMENTS:
        selection = EXAMPLES.get(page, [])
        indices = selection if isinstance(selection, list) else [selection]
        fragments, parameters = FRAGMENTS.get(page, ([], ""))
        source = code_blocks(page)
        if any(index >= len(source) for index in indices + fragments):
            raise ValueError(f"Missing code examples {indices + fragments} in {page}")
        blocks = [source[index] for index in indices]
        if page in STANDALONE:
            # Each example is a program of its own, with its own imports.
            blocks = [f"mod example_{index} {{\n{block}\n}}" for index, block in zip(indices, blocks)]
        code = "\n".join(blocks)
        if page == "looks.html":
            code = f"fn build({CONTEXT}) {{\n{code}\n}}"
        for index in fragments:
            code += f"\nfn fragment_{index}({parameters}) {{\n{source[index]}\n}}"
        if page == "looks.html" or parameters == CONTEXT:
            code = "struct Example { save_requests: usize }\n" + code
        modules.append(f"mod {page.removesuffix('.html').replace('-', '_')} {{\n{code}\n}}")
    return "\n".join(modules)


def localization_example(package):
    # Exercise the guide's actual Fluent files and build script, including the
    # generated constructors. The last block is the checkbox stylesheet.
    _, english, arabic, build, setup, controls, *_ = code_blocks("localization.html")
    locales = package / "locales"
    locales.mkdir()
    (locales / "en.ftl").write_text(english + "\n", encoding="utf-8")
    (locales / "ar.ftl").write_text(arabic + "\n", encoding="utf-8")
    (package / "build.rs").write_text(build)
    return f"mod language {{\n{setup}\n{controls}\n}}"


def main():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"], cwd=ROOT,
    ))
    dependencies = {
        dependency.get("rename") or dependency["name"]: dependency
        for package in metadata["packages"] for dependency in package["dependencies"]
    }
    with tempfile.TemporaryDirectory(prefix="luma-control-docs-") as directory:
        package = Path(directory)
        manifest = ['[package]', 'name = "luma-control-doc-check"', 'version = "0.0.0"',
                    'edition = "2024"', '[dependencies]']
        for name in ["gpui", "gpui_platform", "lucide-svg-static", "xgpui-color"]:
            spec = dependencies[name]
            fields = [f'package = {json.dumps(spec["name"])}',
                      f'version = {json.dumps(spec["req"])}',
                      f'features = {json.dumps(spec["features"])}']
            manifest.append(f'{name} = {{ {", ".join(fields)} }}')
        for name, path in [("gpui-luma", "sdk"), ("gpui-luma-look-radix", "look-radix"),
                           ("gpui-luma-look-shadcn", "look-shadcn"), ("gpui-luma-plot", "plot"),
                           ("gpui-luma-color", "luma-color")]:
            manifest.append(f'{name} = {{ path = {json.dumps(str(ROOT / "crates" / path))} }}')
        manifest.append(f'luma-app-common = {{ path = {json.dumps(str(ROOT / "apps/common"))} }}')
        l10n = json.dumps(str(ROOT / "crates/l10n"))
        manifest.append(f'gpui-luma-l10n = {{ path = {l10n}, features = ["sdk", "formatting"] }}')
        manifest.append('[build-dependencies]')
        manifest.append(f'gpui-luma-l10n = {{ path = {l10n}, default-features = false, features = ["build-support"] }}')
        (package / "Cargo.toml").write_text("\n".join(manifest) + "\n")
        (package / "src").mkdir()
        (package / "src/lib.rs").write_text(example_source() + "\n" + localization_example(package))
        # Retain the workspace's dependency resolutions. Cargo adds only this
        # temporary package; no repository manifests or lockfiles are modified.
        shutil.copyfile(ROOT / "Cargo.lock", package / "Cargo.lock")
        subprocess.run(["cargo", "check", "--manifest-path", str(package / "Cargo.toml"),
                        "--target-dir", str(ROOT / "target")], check=True, cwd=ROOT)
    count = sum(len(value) if isinstance(value, list) else 1 for value in EXAMPLES.values())
    count += sum(len(indices) for indices, _ in FRAGMENTS.values())
    print(f"Compiled {count} documentation examples and the Fluent localization guide.")


if __name__ == "__main__":
    main()
