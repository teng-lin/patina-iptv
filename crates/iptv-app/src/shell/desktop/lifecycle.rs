//! Close decisions for the retained primary host and its peer windows.
//! The desktop shell supplies current facts and runs the native effects.

use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CloseIntent {
    LastMainWindow,
    LastHiddenWindow,
    Quit,
}

#[derive(Default)]
pub(super) struct PrimaryCloseFacts {
    pub(super) system: bool,
    pub(super) quitting: bool,
    pub(super) compact: bool,
    pub(super) peers_open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PrimaryClose {
    Ignore,
    ExitCompact,
    Hide,
    CheckRecorder,
    SystemShutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RecordingClose {
    Hide,
    Confirm,
    ConfirmQuit,
}

impl CloseIntent {
    pub(super) fn with_recording(self, keeps_recording: bool) -> RecordingClose {
        match self {
            Self::Quit => RecordingClose::ConfirmQuit,
            _ if keeps_recording => RecordingClose::Hide,
            _ => RecordingClose::Confirm,
        }
    }
}

/// Identity of one check, including its original intent. Matching an intent
/// alone would let a retired reply complete another close of the same kind.
#[derive(Clone)]
pub(super) struct CloseTicket(Rc<CloseIntent>);

#[derive(Default)]
pub(super) struct Lifecycle {
    /// Set only by our Close action. Minimize and the system's Hide do not
    /// remove the primary window from the close policy.
    hidden_by_close: bool,
    peers_open: bool,
    pending: Option<CloseTicket>,
}

impl Lifecycle {
    pub(super) fn primary_close(&self, facts: PrimaryCloseFacts) -> PrimaryClose {
        if facts.system {
            PrimaryClose::SystemShutdown
        } else if facts.quitting || self.pending.is_some() || self.hidden_by_close {
            PrimaryClose::Ignore
        } else if facts.compact {
            PrimaryClose::ExitCompact
        } else if facts.peers_open {
            PrimaryClose::Hide
        } else {
            PrimaryClose::CheckRecorder
        }
    }

    pub(super) fn hidden(&self) -> bool {
        self.hidden_by_close
    }

    pub(super) fn mark_hidden(&mut self) {
        self.hidden_by_close = true;
    }

    pub(super) fn reopen(&mut self) {
        self.hidden_by_close = false;
        self.cancel_window_close();
    }

    pub(super) fn peers_changed(&mut self, open: bool) -> Option<CloseIntent> {
        let was_open = std::mem::replace(&mut self.peers_open, open);
        if open {
            self.cancel_window_close();
        }
        (was_open && !open && self.hidden_by_close).then_some(CloseIntent::LastHiddenWindow)
    }

    pub(super) fn begin(&mut self, intent: CloseIntent, quitting: bool) -> Option<CloseTicket> {
        if quitting
            || self
                .pending
                .as_ref()
                .is_some_and(|ticket| intent != CloseIntent::Quit || *ticket.0 == CloseIntent::Quit)
        {
            return None;
        }
        let ticket = CloseTicket(Rc::new(intent));
        self.pending = Some(ticket.clone());
        Some(ticket)
    }

    /// Consume only the matching reply, then check that the original close
    /// still applies. Explicit Quit is independent of window membership.
    pub(super) fn complete(
        &mut self,
        ticket: &CloseTicket,
        quitting: bool,
        peers_open: bool,
    ) -> Option<CloseIntent> {
        let pending = self
            .pending
            .take_if(|pending| Rc::ptr_eq(&pending.0, &ticket.0))?;
        let intent = *pending.0;
        (!quitting
            && (intent == CloseIntent::Quit || !peers_open)
            && (intent != CloseIntent::LastHiddenWindow || self.hidden_by_close))
            .then_some(intent)
    }

    pub(super) fn clear_pending(&mut self) {
        self.pending = None;
    }

    fn cancel_window_close(&mut self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|ticket| *ticket.0 != CloseIntent::Quit)
        {
            self.clear_pending();
        }
    }
}

#[cfg(test)]
mod tests;
