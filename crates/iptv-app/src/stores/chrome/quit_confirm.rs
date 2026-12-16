//! The desktop quit question's state (`shell::desktop::quit_confirm`).

/// The question's answers, the focused one in the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    StopAndQuit,
    Keep,
}
