//! Bind the catalog models to NSH. Each command is resolved against the
//! session that issued it, including after a wait for protected content.
use crate::shell::services::catalog::{self, CatalogCommand, CatalogFrame};
use nsh_core::prelude::*;

#[module]
pub struct CatalogPilot;
#[module]
impl CatalogPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<CatalogFrame> {
        catalog::frame(surface)
    }
    pub fn send(command: CatalogCommand, _cx: &mut ModuleCx) {
        catalog::dispatch(command);
    }
}

use crate::shell::services::media_catalog::{self, MediaCatalogCommand, MediaCatalogFrame};

#[module]
pub struct MediaCatalogPilot;

#[module]
impl MediaCatalogPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<MediaCatalogFrame> {
        media_catalog::frame(surface)
    }
    pub fn send(command: MediaCatalogCommand, _cx: &mut ModuleCx) {
        media_catalog::dispatch(command);
    }
}
