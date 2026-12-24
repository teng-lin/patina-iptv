//! Portable chooser state and the values associated with each rendered row.
use crate::player_options::Chooser;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A choice list presented by another feature, identified by its caller.
    Presented(&'static str),
    Cast,
    AirPlay,
    /// The recently watched channels.
    History,
    /// No or Yes before leaving the app.
    Leave,
    /// Keep or Remove before removing the favorites missing from their
    /// playlists' latest updates (the removal's value names them).
    RemoveMissing,
    /// No or Yes before emptying the recently watched channels.
    ClearRecent,
}

/// What the host is asking of a presented choice list.
pub enum PresentedInput<W> {
    Open,
    Refresh(W),
}

/// The open chooser.
#[derive(Clone, Debug, PartialEq)]
pub struct Open<S> {
    pub kind: Kind,
    pub labels: Vec<String>,
    /// Receiver or history channel identities.
    pub values: Vec<String>,
    pub receivers: Vec<iptv_core::cast::Receiver>,
    pub presented: Option<S>,
    pub list: Chooser,
}
