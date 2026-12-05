//! In-memory ports shared by store tests and page fixtures.

#[cfg(test)]
pub(crate) mod cast;
#[cfg(test)]
pub(crate) mod chooser;
pub(crate) mod guide_assign;
#[cfg(test)]
pub(crate) mod menu;
#[cfg(test)]
mod menu_rows_tests;
#[cfg(test)]
pub(crate) mod search;
pub(crate) mod settings;
#[cfg(test)]
pub(crate) mod updates;
pub(crate) mod vod;
#[cfg(test)]
mod window_tests;

#[cfg(test)]
use crate::stores::ports::{BoxFuture, TaskPort};

/// Fails a synchronous test if the store schedules work unexpectedly.
#[cfg(test)]
pub(crate) struct NoTasks;

#[cfg(test)]
impl TaskPort for NoTasks {
    fn spawn(&self, _task: BoxFuture<()>) {
        panic!("this store test did not expect a task");
    }
}
