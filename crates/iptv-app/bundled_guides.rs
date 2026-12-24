//! Checks the reviewed Cinema and UHF guides that every Screens UI bundles.
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

const NAMES: [&str; 2] = ["cinema", "uhf"];

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Fails unless each guide under `mixed/guides` matches its pin in
/// `guides.json`, and `BundledGuides.ts` names that exact build.
pub fn verify(mixed: &Path) -> io::Result<()> {
    let folder = mixed.join("guides");
    let pins: serde_json::Value = serde_json::from_slice(&fs::read(folder.join("guides.json"))?)?;
    let offered = fs::read_to_string(mixed.join("BundledGuides.ts"))?;
    let guides = pins["guides"]
        .as_array()
        .filter(|guides| guides.len() == NAMES.len())
        .ok_or_else(|| invalid("guides.json must pin Cinema and UHF".to_owned()))?;
    for (guide, name) in guides.iter().zip(NAMES) {
        let code = fs::read(folder.join(format!("{name}.js")))?;
        let actual: String = Sha256::digest(&code)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if guide["id"] != name || guide["api"] != 5 || guide["sha256"] != actual.as_str() {
            return Err(invalid(format!(
                "bundled guide {name} ({actual}) does not match its pin in guides.json"
            )));
        }
        let version = &actual[..12];
        if !offered.contains(&format!("version: \"{version}\"")) {
            return Err(invalid(format!(
                "BundledGuides.ts must offer {name} as version {version}"
            )));
        }
    }
    Ok(())
}
