//! Bounded callbacks for one Android foreground-service lease.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use iptv_core::cast::Command;
use tokio::sync::{mpsc, watch};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ServiceState {
    Pending,
    Ready,
    Stopped,
    StartFailed,
}

pub(super) struct HostEvents {
    pub(super) state: watch::Sender<ServiceState>,
    pub(super) commands: mpsc::Sender<Command>,
    pub(super) viewer_stopped: Arc<AtomicBool>,
}

impl HostEvents {
    pub(super) fn notify(&self, event: i32) {
        match event {
            0 => {
                self.state.send_if_modified(|state| {
                    if *state != ServiceState::Pending {
                        return false;
                    }
                    *state = ServiceState::Ready;
                    true
                });
            }
            1 | 5 => {
                if event == 5 {
                    self.viewer_stopped.store(true, Ordering::Release);
                }
                // Terminal events cannot be displaced by queued key repeats.
                self.state.send_replace(ServiceState::Stopped);
            }
            2 | 3 if *self.state.borrow() == ServiceState::Ready => {
                let command = if event == 2 {
                    Command::Play
                } else {
                    Command::Pause
                };
                let _ = self.commands.try_send(command);
            }
            4 => {
                self.state.send_if_modified(|state| {
                    if *state != ServiceState::Pending {
                        return false;
                    }
                    *state = ServiceState::StartFailed;
                    true
                });
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lease_startup_failure_is_distinct_from_stop() {
        let (state, status) = watch::channel(ServiceState::Pending);
        let (commands, _) = mpsc::channel(1);
        let viewer_stopped = Arc::new(AtomicBool::new(false));
        let events = HostEvents {
            state,
            commands,
            viewer_stopped: Arc::clone(&viewer_stopped),
        };
        events.notify(4);
        events.notify(0);
        assert_eq!(*status.borrow(), ServiceState::StartFailed);
        events.notify(1);
        events.notify(4);
        assert_eq!(*status.borrow(), ServiceState::Stopped);
        assert!(!viewer_stopped.load(Ordering::Acquire));
    }

    #[test]
    fn host_stop_survives_a_full_command_queue_and_a_late_ready() {
        let (state, status) = watch::channel(ServiceState::Pending);
        let (commands, mut received) = mpsc::channel(1);
        let viewer_stopped = Arc::new(AtomicBool::new(false));
        let events = HostEvents {
            state,
            commands,
            viewer_stopped: Arc::clone(&viewer_stopped),
        };

        events.notify(2);
        assert!(received.try_recv().is_err());
        events.notify(0);
        assert_eq!(*status.borrow(), ServiceState::Ready);
        events.notify(2);
        events.notify(3);
        events.notify(5);
        events.notify(1);
        events.notify(0);
        assert_eq!(*status.borrow(), ServiceState::Stopped);
        assert!(viewer_stopped.load(Ordering::Acquire));
        assert_eq!(received.try_recv().unwrap(), Command::Play);
        events.notify(3);
        assert!(received.try_recv().is_err());
    }
}
