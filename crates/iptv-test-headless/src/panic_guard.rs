//! Per-engine-thread panic capture for headless tests.
//!
//! NSH catches panics inside component event handlers, effects, timers, and
//! disposal so the engine thread stays alive. Rust's panic hook still runs
//! before `catch_unwind` catches the unwind, so installing one process-wide
//! hook keyed by [`ThreadId`] lets each headless test fail when its own engine
//! thread panics—even across parallel tests or two live roots in one process.

use std::{
    collections::HashMap,
    panic::PanicHookInfo,
    sync::{Arc, Mutex, Once, OnceLock},
    thread::ThreadId,
};

/// Recorded panic descriptions for each watched engine thread.
fn watched() -> &'static Mutex<HashMap<ThreadId, Vec<String>>> {
    static WATCHED: OnceLock<Mutex<HashMap<ThreadId, Vec<String>>>> = OnceLock::new();
    WATCHED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Formats a panic as `<file>:<line>:<column>: <message>`.
fn describe(info: &PanicHookInfo<'_>) -> String {
    let message = info.payload_as_str().unwrap_or("Box<dyn Any>");
    match info.location() {
        Some(at) => format!("{}:{}:{}: {message}", at.file(), at.line(), at.column()),
        None => message.to_owned(),
    }
}

/// Installs the process-wide panic hook once, chaining to the previous hook.
pub fn install_hook() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !iptv_runtime::execution::recovering_worker_spawn(info.payload()) {
                let id = std::thread::current().id();
                let mut map = watched().lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entries) = map.get_mut(&id) {
                    entries.push(describe(info));
                }
            }
            previous(info);
        }));
    });
}

/// Registers the engine thread from inside its startup closure.
#[derive(Clone, Debug)]
pub struct ThreadRecorder {
    slot: Arc<OnceLock<ThreadId>>,
}

impl ThreadRecorder {
    /// Marks the calling thread as this headless engine's thread so panics
    /// raised on it are captured by the matching [`PanicGuard`].
    pub fn register_current_thread(&self) {
        let id = std::thread::current().id();
        let _ = self.slot.set(id);
        watched()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(id)
            .or_default();
    }
}

/// Drop guard that fails a test if its engine thread caught any panics.
///
/// Declare this field **after** the `nsh_testing::Headless` field so Rust
/// drops the engine (joining its thread and running shutdown/disposal) before
/// this guard inspects recorded panics.
#[derive(Debug)]
pub struct PanicGuard {
    slot: Arc<OnceLock<ThreadId>>,
    checked: bool,
}

impl PanicGuard {
    /// Installs the shared panic hook and creates a guard paired with its
    /// [`ThreadRecorder`].
    pub fn new() -> (Self, ThreadRecorder) {
        install_hook();
        let slot = Arc::new(OnceLock::new());
        (
            Self {
                slot: Arc::clone(&slot),
                checked: false,
            },
            ThreadRecorder { slot },
        )
    }

    /// Drains panics recorded for this engine thread so far while continuing
    /// to watch it for later panics (including during shutdown).
    pub fn take_panics(&self) -> Vec<String> {
        let Some(&id) = self.slot.get() else {
            return Vec::new();
        };
        let mut map = watched().lock().unwrap_or_else(|e| e.into_inner());
        map.get_mut(&id).map(std::mem::take).unwrap_or_default()
    }

    /// Consumes the guard and returns all recorded panics without asserting.
    ///
    /// Call this after dropping the engine when a test expects panics or
    /// cleans up a failed startup.
    pub fn into_panics(mut self) -> Vec<String> {
        self.checked = true;
        self.remove_panics()
    }

    fn remove_panics(&self) -> Vec<String> {
        let Some(&id) = self.slot.get() else {
            return Vec::new();
        };
        watched()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id)
            .unwrap_or_default()
    }
}

impl Drop for PanicGuard {
    fn drop(&mut self) {
        if self.checked {
            return;
        }
        let caught = self.remove_panics();
        if caught.is_empty() {
            return;
        }
        if std::thread::panicking() {
            for panic in &caught {
                eprintln!("the app also panicked: {panic}");
            }
        } else {
            assert!(caught.is_empty(), "the app panicked: {caught:?}");
        }
    }
}
