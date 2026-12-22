//! Generate checked message constructors from every catalog file in `locales/<tag>/`.
use std::{collections::HashMap, env, fs, path::PathBuf};
use xgpui_luma_l10n::build_support::Catalog;

const LANGUAGES: [&str; 6] = ["en", "ar", "he", "fr", "zh-Hans", "de"];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=locales");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let mut resources = String::new();
    let mut catalogs = Vec::new();
    for tag in LANGUAGES {
        let mut paths = fs::read_dir(manifest.join("locales").join(tag))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()?;
        paths.retain(|path| path.extension().is_some_and(|extension| extension == "ftl"));
        paths.sort();
        let mut sources = Vec::new();
        // A later file would silently replace an earlier message with the same id.
        let mut owners = HashMap::new();
        for path in &paths {
            let source = fs::read_to_string(path)?;
            for line in source.lines().filter(|line| line.starts_with(|c: char| c.is_ascii_lowercase() || c == '-')) {
                if let Some((id, _)) = line.split_once('=')
                    && let Some(other) = owners.insert(id.trim().to_owned(), path.clone())
                {
                    return Err(format!("{} is in both {other:?} and {path:?}", id.trim()).into());
                }
            }
            resources.push_str(&format!("    ({tag:?}, include_str!({:?})),\n", path.display().to_string()));
            sources.push((path.display().to_string(), source));
        }
        catalogs.push(Catalog::from_sources(sources.iter().map(|(path, source)| (path.as_str(), source.as_str())))?);
    }
    for (tag, catalog) in LANGUAGES.iter().zip(&catalogs).skip(1) {
        let diagnostics = catalogs[0].compare(catalog);
        if !diagnostics.is_empty() {
            return Err(format!("the {tag} catalog differs from English {diagnostics:?}").into());
        }
    }
    let output = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(output.join("messages.rs"), catalogs[0].generate_rust()?)?;
    fs::write(output.join("resources.rs"), format!("const RESOURCES: &[(&str, &str)] = &[\n{resources}];\n"))?;
    Ok(())
}
