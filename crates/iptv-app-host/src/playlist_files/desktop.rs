//! Desktops: a picked playlist file is its path, read again on refresh
//! (#551).

use super::PickedOrigin;
use iptv_runtime::file_host::documents::{DocumentError, Documents};
use std::path::Path;
use std::sync::Arc;

/// The system's open dialog. `Err`: it cannot show here (Linux without a
/// file chooser portal), and the caller falls back to a one-time copy.
pub(super) async fn pick() -> Result<Option<PickedOrigin>, super::NoDialog> {
    use nsh_core::file_dialog::OpenDialog;
    match nsh_core::element::pick_paths(OpenDialog::files()).await {
        Ok(Some(paths)) => Ok(paths.into_iter().next().and_then(|path| {
            Some(PickedOrigin {
                name: path.file_name()?.to_string_lossy().into_owned(),
                origin: path.to_str()?.to_owned(),
            })
        })),
        Ok(None) => Ok(None),
        Err(_) => {
            log::info!("iptv playlist file: no open dialog; keeping a copy instead");
            Err(super::NoDialog)
        }
    }
}

pub(super) fn documents() -> Option<Arc<dyn Documents>> {
    Some(Arc::new(LocalFiles))
}

/// Picked files on a desktop's own file system.
pub(crate) struct LocalFiles;

impl Documents for LocalFiles {
    fn snapshot(&self, origin: &str, destination: &Path) -> Result<u64, DocumentError> {
        copy(Path::new(origin), destination)
    }

    fn release(&self, _origin: &str) {}
}

fn copy(origin: &Path, destination: &Path) -> Result<u64, DocumentError> {
    let unavailable = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            DocumentError::Unavailable
        }
        _ => DocumentError::Other(error),
    };
    if !origin.is_absolute() {
        return Err(DocumentError::Unavailable);
    }
    let mut input = std::fs::File::open(origin).map_err(unavailable)?;
    if !input.metadata().map_err(unavailable)?.is_file() {
        return Err(DocumentError::Unavailable);
    }
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(destination)
        .map_err(DocumentError::Other)?;
    let copied = std::io::copy(&mut input, &mut output).map_err(DocumentError::Other)?;
    output.sync_all().map_err(DocumentError::Other)?;
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_a_file_and_reports_a_missing_or_non_file_origin_as_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("synthetic.m3u");
        std::fs::write(&origin, "#EXTM3U\n").unwrap();
        let destination = dir.path().join("copy");
        assert_eq!(copy(&origin, &destination).unwrap(), 8);
        assert_eq!(std::fs::read(&destination).unwrap(), b"#EXTM3U\n");
        assert!(matches!(
            copy(&dir.path().join("gone.m3u"), &destination),
            Err(DocumentError::Unavailable)
        ));
        assert!(matches!(
            copy(dir.path(), &destination),
            Err(DocumentError::Unavailable)
        ));
        assert!(matches!(
            copy(Path::new("relative.m3u"), &destination),
            Err(DocumentError::Unavailable)
        ));
    }
}
