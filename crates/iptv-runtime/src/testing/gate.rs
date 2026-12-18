use super::{Condvar, Mutex};

#[derive(Default)]
pub(super) struct Progress {
    pub(super) entered: bool,
    released: bool,
}

#[derive(Default)]
pub(crate) struct GateState {
    pub(super) progress: Mutex<Progress>,
    pub(super) changed: Condvar,
    /// The job parked here, released with the gate (see `work_ledger`).
    parked: iptv_import::work_ledger::Parking,
}

impl GateState {
    pub(super) fn release(&self) {
        let mut progress = self.progress.lock().unwrap();
        progress.released = true;
        // Before the job wakes: it counts again from the release on.
        self.parked.release();
        drop(progress);
        self.changed.notify_all();
    }

    pub(crate) fn acknowledge(&self) {
        self.progress.lock().unwrap().entered = true;
        self.changed.notify_all();
    }
    /// Called only after a worker has reached the boundary being exercised.
    pub(crate) fn pause(&self) {
        let mut progress = self.progress.lock().unwrap();
        if !progress.released {
            // A parked job holds no token: tests read the screen during a hold.
            self.parked.park();
        }
        progress.entered = true;
        self.changed.notify_all();
        while !progress.released {
            progress = self.changed.wait(progress).unwrap();
        }
    }
}
