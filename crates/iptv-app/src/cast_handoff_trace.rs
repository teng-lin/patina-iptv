//! Cast state observations for isolated integration scenarios.

use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};

use iptv_core::cast::Controls;
use iptv_presentation::cast::State;
use nsh_core::prelude::{Signal, computed, effect};

/// A receiver state observed by a reactive subscriber.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastPublication {
    pub controls: Controls,
    pub remote: bool,
}

/// Writes observable by an isolated cast handoff test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastHandoffWrite {
    PauseForLoad,
    StopLocal,
    RemoteKey,
    LookupChannel,
    DiscardedControlReply,
    RemoteChannel(Option<usize>),
    RemoteControls,
    RemoteActive,
    PlaybackPaused(bool),
    RestorePauseAfterFailure(bool),
    ClearPlaying,
    ReturnAfterFailure(usize),
    ReturnAfterControl(usize),
    QueuedReturn(usize),
}

struct CastObservations {
    busy: AtomicBool,
    handoff_writes: OnceLock<Mutex<Vec<CastHandoffWrite>>>,
    publications: OnceLock<Mutex<Vec<CastPublication>>>,
}

static CAST_OBSERVATIONS: CastObservations = CastObservations {
    busy: AtomicBool::new(false),
    handoff_writes: OnceLock::new(),
    publications: OnceLock::new(),
};

/// Whether a cast handoff is in flight even while the play bar is hidden.
pub fn cast_busy() -> bool {
    CAST_OBSERVATIONS.busy.load(Ordering::Relaxed)
}

pub(crate) fn set_cast_busy(busy: bool) {
    CAST_OBSERVATIONS.busy.store(busy, Ordering::Relaxed);
}

/// Takes the recorded writes and opts this isolated test process in.
pub fn take_handoff_writes() -> Vec<CastHandoffWrite> {
    let mut writes = CAST_OBSERVATIONS
        .handoff_writes
        .get_or_init(Default::default)
        .lock()
        .unwrap();
    std::mem::take(&mut *writes)
}

pub(crate) fn record_handoff_write(write: CastHandoffWrite) {
    if let Some(writes) = CAST_OBSERVATIONS.handoff_writes.get() {
        writes.lock().unwrap().push(write);
    }
}

/// Takes the publications recorded by the cast subscriber. Call before mounting to opt in.
pub fn take_cast_publications() -> Vec<CastPublication> {
    let mut publications = CAST_OBSERVATIONS
        .publications
        .get_or_init(Default::default)
        .lock()
        .unwrap();
    std::mem::take(&mut *publications)
}

pub(crate) fn observe_cast_publications(state: Signal<State>) {
    let Some(publications) = CAST_OBSERVATIONS.publications.get() else {
        return;
    };
    let published = computed(move || {
        state.with(|state| CastPublication {
            controls: state.controls,
            remote: state.remote,
        })
    });
    effect(move || {
        let state = published.get();
        publications.lock().unwrap().push(state);
    });
}
