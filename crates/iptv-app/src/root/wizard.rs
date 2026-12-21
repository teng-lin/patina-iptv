//! Cross-feature root operations for the first-run / add-playlist wizard.

use nsh_core::prelude::Owner;

use crate::stores::window::WindowSet;

pub(crate) fn open_first_run(ui: nsh_core::prelude::Owner) {
    if let Some(store) = ui.run(WindowSet::lookup).regular(|main| main.wizard) {
        store.open_first_run();
    }
}

pub(crate) fn open_add(ui: nsh_core::prelude::Owner) {
    if let Some(store) = ui.run(WindowSet::lookup).regular(|main| main.wizard) {
        store.open_add();
    }
}

pub(crate) fn is_open_untracked(owner: Owner) -> bool {
    owner
        .run(WindowSet::lookup)
        .regular(|main| main.wizard)
        .is_some_and(|store| store.is_open_untracked())
}
