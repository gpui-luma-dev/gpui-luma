//! Generate checked message constructors for the Lab's choice controls.
use std::{env, fs, path::PathBuf};
use xgpui_luma_l10n::build_support::Catalog;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=locales");
    let load = |path: &str| -> Result<_, Box<dyn std::error::Error>> {
        Ok(Catalog::from_sources([(path, fs::read_to_string(path)?.as_str())])?)
    };
    let catalog = load("locales/en.ftl")?;
    let diagnostics = catalog.compare(&load("locales/ar.ftl")?);
    if !diagnostics.is_empty() {
        return Err(format!("Arabic differs from English {diagnostics:?}").into());
    }
    let screens = load("locales/screens/en.ftl")?;
    let diagnostics = screens.compare(&load("locales/screens/ar.ftl")?);
    if !diagnostics.is_empty() {
        return Err(format!("Arabic screens differ from English {diagnostics:?}").into());
    }
    let output = PathBuf::from(env::var("OUT_DIR")?).join("messages.rs");
    fs::write(output, catalog.generate_rust()?)?;
    Ok(())
}
