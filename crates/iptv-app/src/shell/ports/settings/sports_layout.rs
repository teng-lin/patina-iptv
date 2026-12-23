//! Local debug launcher handoff. Only the launcher supplies a destination.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::kit::layout::sports_choices::{CATALOG_BYTES, Catalog, Layout, PREFERENCE_BYTES};

fn supplied(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn path() -> Option<PathBuf> {
    supplied("PATINA_VIEW_CHOICE_FILE")
}

/// A regular file's text, unless it is longer than `limit`.
fn text(path: &Path, limit: u64) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut text = String::new();
    let file = std::fs::File::open(path).ok()?;
    let read = file.take(limit + 1).read_to_string(&mut text).ok()?;
    (read as u64 <= limit).then_some(text)
}

/// Read once: a layout applies on the next launch, as does a new list of them.
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| match supplied("PATINA_VIEW_CATALOG_FILE") {
        None => Catalog::built_in(),
        Some(path) => text(&path, CATALOG_BYTES)
            .and_then(|text| Catalog::parse(&text))
            .unwrap_or_else(Catalog::classic_only),
    })
}

pub(super) fn read() -> Option<Layout> {
    let path = path()?;
    let catalog = catalog();
    let saved = catalog.saved(&text(&path, PREFERENCE_BYTES).unwrap_or_default());
    Some(Layout { catalog, saved })
}

pub(super) fn write(id: &str) -> io::Result<()> {
    let id = catalog().intern(id).ok_or(io::ErrorKind::InvalidInput)?;
    let path = path().ok_or(io::ErrorKind::NotFound)?;
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() => return Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    // Use an exclusive sibling so concurrent windows cannot truncate each
    // other's draft. A stale draft after a crash is never reused or followed.
    let mut name = path
        .file_name()
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_owned();
    name.push(format!(".{}.", std::process::id()));
    for attempt in 0..16 {
        let mut sibling = name.clone();
        sibling.push(format!("{attempt}.tmp"));
        let temp = path.with_file_name(sibling);
        let written = {
            let mut file = match std::fs::File::create_new(&temp) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                result => result?,
            };
            writeln!(file, "{id}")
        };
        let result = written.and_then(|()| std::fs::rename(&temp, &path));
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        return result;
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
