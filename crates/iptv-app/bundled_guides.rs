//! Stages the reviewed Cinema and UHF guides for the desktop executable.
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

const NAMES: [&str; 2] = ["cinema", "uhf"];

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Writes `Plugin.js`, which offers the guides to the shell, and each guide as
/// `Guide-<name>.js`. Any file that differs from its pin in `guides.json`
/// stops the build.
pub fn stage(input: &Path, output: &Path) -> io::Result<()> {
    let pins: serde_json::Value = serde_json::from_slice(&fs::read(input.join("guides.json"))?)?;
    let guides = pins["guides"]
        .as_array()
        .ok_or_else(|| invalid("guides.json has no guides".to_owned()))?;
    if guides.len() != NAMES.len() {
        return Err(invalid("guides.json must pin Cinema and UHF".to_owned()));
    }
    let mut offered = Vec::new();
    for (guide, name) in guides.iter().zip(NAMES) {
        let code = fs::read(input.join(format!("{name}.js")))?;
        let actual: String = Sha256::digest(&code)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if guide["id"] != name || guide["api"] != 5 || guide["sha256"] != actual.as_str() {
            return Err(invalid(format!(
                "bundled guide {name} ({actual}) does not match its pin in guides.json"
            )));
        }
        fs::write(output.join(format!("Guide-{name}.js")), code)?;
        offered.push(serde_json::json!({
            "id": name, "title": guide["title"], "version": &actual[..12],
        }));
    }
    fs::write(
        output.join("Guides.js"),
        format!(
            "export const api = 0; export const guides = {};",
            serde_json::Value::from(offered)
        ),
    )
}
