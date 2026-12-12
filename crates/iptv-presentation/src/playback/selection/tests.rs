use super::*;
use crate::playback_health::Phase;
use LiveHistoryTiming::{OnFirstReady, OnStart};
use Outcome::{Ended, Reused, Started};
use iptv_core::playback::{ErrorKind, Failure};

type Choices = Selection<u32, &'static str>;

fn no_effect(decision: Decision<u32, &'static str>) {
    assert_eq!(decision.outcome, None);
    assert_eq!(decision.history, None);
}

fn loading() -> Choices {
    let mut choices = Choices::default();
    assert_eq!(choices.request(1), None);
    no_effect(choices.bind(1, 10, OnFirstReady, Some("A")));
    choices
}

#[test]
fn history_is_written_once_at_the_selected_time_and_never_for_replay() {
    for (timing, payload, at_start, at_ready) in [
        (OnStart, Some("A"), Some("A"), None),
        (OnFirstReady, Some("A"), None, Some("A")),
        (OnStart, None, None, None),
        (OnFirstReady, None, None, None),
    ] {
        let mut choices = Choices::default();
        assert_eq!(choices.request(1), None);
        assert_eq!(choices.waiting(), Some(1));
        let start = choices.bind(1, 10, timing, payload);
        assert_eq!(start.outcome, None);
        assert_eq!(start.history, at_start);
        assert_eq!(choices.provisional().copied(), at_ready);
        assert_eq!(choices.starting(), Some(1));

        let ready = choices.observe(10, &Phase::Playing);
        assert_eq!(ready.outcome, Some(Started(1)));
        assert_eq!(ready.history, at_ready);
        assert_eq!(choices.provisional(), None);
        assert_eq!(choices.starting(), None);
        for phase in [Phase::Playing, Phase::Buffering, Phase::Playing] {
            no_effect(choices.observe(10, &phase));
        }
    }
}

#[test]
fn background_retry_preserves_the_choice() {
    let mut choices = loading();
    for phase in [
        Phase::Retrying {
            attempt: 6,
            at_ms: 30_000,
            last: ErrorKind::Network,
        },
        Phase::Resolving,
        Phase::Loading,
    ] {
        no_effect(choices.observe(10, &phase));
        assert_eq!(choices.starting(), Some(1));
    }
    let ready = choices.observe(10, &Phase::Playing);
    assert_eq!(ready.outcome, Some(Started(1)));
    assert_eq!(ready.history, Some("A"));
}

#[test]
fn terminal_failure_leaves_previous_available_and_retry_only_earns_history() {
    let mut choices = loading();
    let failure = Phase::Failed(Failure {
        kind: ErrorKind::Unavailable,
        detail: String::new(),
        attempts: 0,
        retrying: false,
    });
    let failed = choices.observe(10, &failure);
    assert_eq!(failed.outcome, Some(Ended(1)));
    assert_eq!(failed.history, None);
    assert_eq!(choices.provisional(), Some(&"A"));
    no_effect(choices.observe(10, &failure));
    no_effect(choices.observe(10, &Phase::Playing));

    choices.rebind(10, 11, Reopen::Retry);
    let ready = choices.observe(11, &Phase::Playing);
    assert_eq!(ready.outcome, Some(Outcome::Recovered));
    assert_eq!(ready.history, Some("A"));
    no_effect(choices.observe(11, &Phase::Playing));
}

#[test]
fn reauthorization_continues_only_the_bound_session() {
    let mut choices = loading();
    choices.rebind(10, 11, Reopen::Reauthorize);
    choices.rebind(10, 12, Reopen::Reauthorize);
    for stale in [10, 12] {
        no_effect(choices.observe(stale, &Phase::Idle));
        no_effect(choices.observe(stale, &Phase::Playing));
    }
    let ready = choices.observe(11, &Phase::Playing);
    assert_eq!(ready.outcome, Some(Started(1)));
    assert_eq!(ready.history, Some("A"));
    choices.rebind(11, 13, Reopen::Reauthorize);
    no_effect(choices.observe(13, &Phase::Playing));
}

#[test]
fn rejecting_a_replacement_cannot_revive_the_superseded_game() {
    let mut choices = loading();
    assert_eq!(choices.request(2), Some(Ended(1)));
    no_effect(choices.observe(10, &Phase::Playing));
    assert_eq!(choices.cancel(1), None);
    assert_eq!(choices.waiting(), Some(2));
    assert_eq!(choices.cancel(2), Some(Ended(2)));
    no_effect(choices.observe(10, &Phase::Playing));
    no_effect(choices.bind(2, 20, OnStart, Some("B")));
    assert_eq!(choices.waiting(), None);
    assert_eq!(choices.starting(), None);
    assert_eq!(choices.provisional(), Some(&"A"));
}

#[test]
fn only_a_manual_retry_after_refusal_can_recover_a_superseded_channel() {
    let mut choices = loading();
    assert_eq!(choices.request(2), Some(Ended(1)));
    choices.rebind(10, 11, Reopen::Retry);
    no_effect(choices.observe(11, &Phase::Playing));
    assert_eq!(choices.cancel(2), Some(Ended(2)));
    choices.rebind(11, 12, Reopen::Reauthorize);
    no_effect(choices.observe(12, &Phase::Playing));

    choices.rebind(12, 13, Reopen::Retry);
    no_effect(choices.observe(12, &Phase::Playing));
    let ready = choices.observe(13, &Phase::Playing);
    assert_eq!(ready.outcome, Some(Outcome::Recovered));
    assert_eq!(ready.history, Some("A"));
    no_effect(choices.observe(13, &Phase::Playing));
}

#[test]
fn superseding_during_a_switch_delay_blocks_the_late_start() {
    let mut choices = Choices::default();
    assert_eq!(choices.request(1), None);
    assert_eq!(choices.supersede(), Some(Ended(1)));
    assert_eq!(choices.request(2), None);
    no_effect(choices.bind(1, 10, OnStart, Some("A")));
    assert_eq!(choices.waiting(), Some(2));
    no_effect(choices.bind(2, 20, OnFirstReady, None));
    let ended = choices.observe(20, &Phase::Idle);
    assert_eq!(ended.outcome, Some(Ended(2)));
    assert_eq!(ended.history, None);
}

#[test]
fn authorized_reuse_completes_once_without_another_ready() {
    let mut choices = loading();
    assert_eq!(choices.observe(10, &Phase::Playing).history, Some("A"));
    assert_eq!(choices.request(2), None);
    no_effect(choices.reuse(1, 10));
    let reused = choices.reuse(2, 10);
    assert_eq!(reused.outcome, Some(Reused(2)));
    assert_eq!(reused.history, None);
    no_effect(choices.reuse(2, 10));
    assert_eq!(choices.waiting(), None);
    assert_eq!(choices.provisional(), None);
    no_effect(choices.observe(10, &Phase::Playing));
}

#[test]
fn reselecting_the_loading_feed_commits_only_on_validated_reuse() {
    let mut choices = loading();
    assert_eq!(choices.request(2), Some(Ended(1)));
    no_effect(choices.observe(10, &Phase::Playing));
    let reused = choices.reuse(2, 10);
    assert_eq!(reused.outcome, Some(Reused(2)));
    assert_eq!(reused.history, Some("A"));
    assert_eq!(choices.provisional(), None);
    no_effect(choices.observe(10, &Phase::Playing));
    no_effect(choices.reuse(2, 10));
}

#[test]
fn stopping_drops_the_provisional_channel_and_retires_the_request() {
    let mut choices = loading();
    assert_eq!(choices.stop(), Some(Ended(1)));
    assert_eq!(choices.stop(), None);
    assert_eq!(choices.provisional(), None);
    no_effect(choices.observe(10, &Phase::Playing));
}

#[test]
fn a_third_choice_keeps_played_and_abandoned_sessions_distinct() {
    let mut choices = loading();
    choices.observe(10, &Phase::Playing);
    choices.request(2);
    assert!(!choices.abandoned(10));
    no_effect(choices.bind(2, 20, OnFirstReady, Some("B")));
    assert_eq!(choices.request(3), Some(Ended(2)));
    assert!(choices.abandoned(20));
    assert_eq!(choices.cancel(3), Some(Ended(3)));
    no_effect(choices.observe(20, &Phase::Playing));
    assert!(choices.abandoned(20));
    assert!(!choices.abandoned(10));
}
