//! Schedules accepted UI-thread tasks under the current app root.

use std::{cell::Cell, future::Future};

use nsh_core::prelude::*;

use crate::wiring::runtime_owner::in_runtime;

thread_local! {
    /// The app's root owner: accepted tasks outlive the view that started them.
    static APP_OWNER: Cell<Option<Owner>> = const { Cell::new(None) };
}

/// Sets the owner used by detached UI tasks.
pub(crate) fn bind_owner(owner: Owner) {
    APP_OWNER.set(Some(owner));
}

/// Clears the task owner during shutdown so no new UI tasks are spawned.
pub(crate) fn clear_owner() {
    APP_OWNER.set(None);
}

/// Runs `future` on the UI thread under the app's task owner, or drops it
/// without spawning once shutdown has begun.
pub(crate) fn spawn_in_app(future: impl Future<Output = ()> + 'static) {
    let Some(owner) = APP_OWNER.with(Cell::get).filter(Owner::is_live) else {
        return;
    };
    let future = in_runtime(future);
    owner.run(move || {
        // Dropping the handle detaches the task; it lives with the owner.
        drop(spawn(future));
    });
}
