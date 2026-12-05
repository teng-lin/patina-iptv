//! Cross-feature root operations for backup availability and export/restore.

use nsh_core::prelude::Owner;

use crate::stores::backup::Pickers;
use crate::stores::window::WindowStores;

fn initial_host_pickers() -> Pickers {
    #[cfg(feature = "test-support")]
    if let Some(pickers) = crate::stores::backup::test_pickers_override() {
        return pickers;
    }
    Pickers::of(crate::host::PLATFORM)
}

fn current_store() -> Option<crate::stores::backup::BackupStore> {
    WindowStores::of(Owner::current()).backup
}

pub(crate) fn pickers() -> Pickers {
    current_store().map_or_else(initial_host_pickers, |store| store.pickers())
}

pub(crate) fn offered(key: &str) -> bool {
    current_store().map_or_else(
        || {
            if !crate::host::HAS_WORKERS {
                return false;
            }
            let pickers = initial_host_pickers();
            match key {
                "general.backup" => pickers.create,
                _ => pickers.open || crate::wiring::runtime_owner::runtime().restore_is_pending(),
            }
        },
        |store| store.offered(key),
    )
}

pub(crate) fn probe_pickers(ui: nsh_core::prelude::Owner) {
    if let Some(store) = WindowStores::of(ui).backup {
        store.probe_pickers();
    }
}

pub(crate) fn export(ui: nsh_core::prelude::Owner) {
    if let Some(store) = WindowStores::of(ui).backup {
        store.export();
    }
}

pub(crate) fn request_restore(ui: nsh_core::prelude::Owner) {
    if let Some(store) = WindowStores::of(ui).backup {
        store.request_restore();
    }
}
