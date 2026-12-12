//! Desktop entry point for the read-only, aggregate Sports coverage command.

use std::io;
use std::path::Path;

/// Read and format the standalone local Sports coverage diagnostic.
///
/// # Errors
///
/// Returns an error if the profile or its catalog key cannot be read.
pub fn run(profile: Option<&Path>, leagues: &[String]) -> io::Result<String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(iptv_runtime::sports::coverage::report(leagues, || {
            let directory = match profile {
                Some(path) => path.canonicalize()?,
                None => super::platform_data::resolve_data_dir()?,
            };
            let key = super::credential_key::existing_database_key(&directory)
                .map_err(|_| io::Error::other("cannot read the profile database key"))?;
            Ok((directory, key))
        }))
}
