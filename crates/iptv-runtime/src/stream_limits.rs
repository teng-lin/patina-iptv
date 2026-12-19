//! How many streams a playlist may have open at once: the one rule.
//!
//! The runtime owns the answer ([`crate::Runtime::streams_at_once`] for a
//! playlist, as admission counts it) because it owns the inputs: Settings'
//! number, the provider's reported allowance and the leases that count
//! against it. Recording and viewing admission ask it. The one exception is
//! the shell's multiview offer and its grid warning
//! (`iptv-app/src/playback/multiview.rs`, `account_streams`), which still
//! work out Settings' number themselves and know nothing of the no-account
//! rule; moving them onto this answer is #1280.

/// Automatic's streams at once for a provider that reports none: multiview's
/// second tile, or a second window (#482).
pub(crate) const DEFAULT_STREAMS: u32 = 2;

/// The streams at once a playlist allows (#482): the number chosen in
/// Settings, or with Automatic the allowance its provider reports, else
/// [`DEFAULT_STREAMS`]. A playlist without an account (`has_account` false:
/// an M3U one) has no limit at all, [`u32::MAX`], whatever Settings says
/// (#1278).
pub(crate) fn connection_limit(
    settings: &iptv_settings::Settings,
    observed: Option<u32>,
    has_account: bool,
) -> u32 {
    if !has_account {
        return u32::MAX;
    }
    let chosen = settings.int(
        iptv_settings::keys::PLAYLISTS_MAX_CONNECTIONS,
        &iptv_settings::Target::Global,
    );
    if chosen > 0 {
        return chosen.clamp(1, 20) as u32;
    }
    observed
        .filter(|limit| *limit > 0)
        .unwrap_or(DEFAULT_STREAMS)
}

/// [`connection_limit`] for a playlist whose provider reported `reported`
/// (`None` or zero: nothing); a number in Settings caps every playlist, and
/// a provider's lower allowance still holds under it.
pub(crate) fn streams_at_once(
    settings: &iptv_settings::Settings,
    reported: Option<u32>,
    has_account: bool,
) -> u32 {
    if !has_account {
        return u32::MAX;
    }
    let observed = reported.filter(|n| *n > 0);
    let limit = connection_limit(settings, observed, has_account);
    observed.map_or(limit, |observed| limit.min(observed))
}
