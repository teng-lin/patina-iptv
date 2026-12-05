//! Shared playback waiting and failure wording (no addresses, no feature
//! dependencies).

use iptv_core::playback::{Cause, ErrorKind};
use iptv_presentation::playback_health::Waiting;

use crate::kit::i18n::{tr, trf};

/// Our own wording for a failure.
pub(crate) fn failure_message(
    kind: &ErrorKind,
    catch_up: bool,
    account_limit: Option<u32>,
) -> String {
    let fixed = match kind {
        ErrorKind::Unavailable if catch_up => tr("This program can't be replayed."),
        ErrorKind::Unavailable => tr("This channel has no stream address."),
        ErrorKind::Account => tr("The provider refused this account."),
        ErrorKind::StreamLimit => tr("No provider connection available; check Streams at once"),
        ErrorKind::Http(404 | 410) => tr("The provider doesn't have this stream."),
        _ if kind.cause() == Cause::Refused => return refused_message(account_limit),
        ErrorKind::Http(_) => tr("The provider answered with an error."),
        ErrorKind::Network => tr("Can't reach the provider. Check the connection."),
        ErrorKind::Format => tr("This stream's format isn't supported."),
        ErrorKind::Ended => tr("The stream ended."),
        ErrorKind::Stalled => tr("The stream stopped sending video."),
        ErrorKind::Resolve => tr("The portal didn't give a stream address."),
        ErrorKind::Other => tr("Playback stopped with an error."),
    };
    fixed.to_owned()
}

/// The provider refuses the stream for now: most often every stream the
/// account allows plays elsewhere.
fn refused_message(account_limit: Option<u32>) -> String {
    match account_limit {
        Some(n) => trf(
            "{count, plural, \
             one {Your provider allows # stream at once — another device may be using it.} \
             other {Your provider allows # streams at once — another device may be using one.}}",
            &[("count", n.into())],
        ),
        None => tr("The provider is refusing this stream for now.").into(),
    }
}

/// The waiting pill's words.
pub(crate) fn waiting_text(waiting: &Waiting) -> String {
    match waiting {
        Waiting::Loading => tr("Loading…").into(),
        Waiting::Buffering => tr("Buffering…").into(),
        Waiting::Reconnecting { .. } => tr("Reconnecting…").into(),
    }
}
