//! A viewer's answer that an unverified channel shows a game ("Yes, keep
//! watching"). It reaches one game on one channel on this installation, and
//! lapses with the game: it is never evidence for another game, another
//! channel, or another device.

use super::EventKey;
use crate::live::Identity;

/// The most answers kept at once. The oldest lapse first when more are given.
pub const LIMIT: usize = 64;

/// One game confirmed on one channel until `until` (Unix seconds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    /// The game the viewer recognised.
    pub event: EventKey,
    /// The exact channel (source incarnation included) that showed it.
    pub channel: Identity,
    /// When the answer lapses: the game's end, with room for overtime.
    pub until: i64,
}

/// This installation's confirmed (game, channel) pairs, newest last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confirmations {
    entries: Vec<Confirmation>,
}

impl Confirmations {
    /// Confirms `event` on `channel` until `until`. Confirming it again
    /// moves the lapse time and makes it the newest, so the oldest answer
    /// goes first at the limit. Returns whether anything changed.
    pub fn confirm(&mut self, event: EventKey, channel: Identity, until: i64) -> bool {
        if let Some(at) = self
            .entries
            .iter()
            .position(|entry| entry.event == event && entry.channel == channel)
        {
            let mut entry = self.entries.remove(at);
            let changed = entry.until != until;
            entry.until = until;
            self.entries.push(entry);
            return changed;
        }
        self.entries.push(Confirmation {
            event,
            channel,
            until,
        });
        if self.entries.len() > LIMIT {
            self.entries.remove(0);
        }
        true
    }

    /// Takes back the answer for `event` on `channel` (the undo). Returns
    /// whether there was one.
    pub fn unconfirm(&mut self, event: &EventKey, channel: &Identity) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !(&entry.event == event && &entry.channel == channel));
        self.entries.len() != before
    }

    /// Whether `event` is confirmed on `channel` at `now`.
    pub fn is_confirmed(&self, event: &EventKey, channel: &Identity, now: i64) -> bool {
        self.entries
            .iter()
            .any(|entry| &entry.event == event && &entry.channel == channel && now < entry.until)
    }

    /// The channels `event` is confirmed on at `now`, oldest answer first.
    pub fn channels(&self, event: &EventKey, now: i64) -> Vec<Identity> {
        self.entries
            .iter()
            .filter(|entry| &entry.event == event && now < entry.until)
            .map(|entry| entry.channel.clone())
            .collect()
    }

    /// Forgets every answer for `event` (the game ended). Returns whether
    /// there was one.
    pub fn clear_event(&mut self, event: &EventKey) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| &entry.event != event);
        self.entries.len() != before
    }

    /// Drops the answers that lapsed by `now`. Returns whether any did.
    pub fn prune(&mut self, now: i64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| now < entry.until);
        self.entries.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(name: &str) -> Identity {
        Identity {
            source: 1,
            incarnation: "generated-source".into(),
            channel: name.into(),
        }
    }

    fn game(name: &str) -> EventKey {
        EventKey(name.into())
    }

    #[test]
    fn an_answer_reaches_one_game_on_one_channel_until_it_lapses() {
        let mut answers = Confirmations::default();
        assert!(answers.confirm(game("a"), channel("local-11"), 100));
        assert!(answers.is_confirmed(&game("a"), &channel("local-11"), 99));
        assert!(!answers.is_confirmed(&game("a"), &channel("local-2"), 99));
        assert!(!answers.is_confirmed(&game("b"), &channel("local-11"), 99));
        assert!(!answers.is_confirmed(&game("a"), &channel("local-11"), 100));
        let mut replaced = channel("local-11");
        replaced.incarnation = "replacement".into();
        assert!(!answers.is_confirmed(&game("a"), &replaced, 50));
        assert_eq!(answers.channels(&game("a"), 50), [channel("local-11")]);
        assert!(answers.channels(&game("a"), 100).is_empty());
    }

    #[test]
    fn undo_and_the_game_ending_take_the_answer_back() {
        let mut answers = Confirmations::default();
        answers.confirm(game("a"), channel("local-11"), 100);
        assert!(!answers.confirm(game("a"), channel("local-11"), 100));
        answers.confirm(game("a"), channel("local-2"), 100);
        assert!(answers.unconfirm(&game("a"), &channel("local-11")));
        assert!(!answers.unconfirm(&game("a"), &channel("local-11")));
        assert_eq!(answers.channels(&game("a"), 0), [channel("local-2")]);
        assert!(answers.clear_event(&game("a")));
        assert!(answers.channels(&game("a"), 0).is_empty());
        answers.confirm(game("b"), channel("local-2"), 10);
        assert!(answers.prune(10));
        assert_eq!(answers, Confirmations::default());
    }

    #[test]
    fn the_oldest_answer_lapses_past_the_limit() {
        let mut answers = Confirmations::default();
        for at in 0..=LIMIT {
            answers.confirm(game(&format!("game-{at}")), channel("local-11"), 1_000);
        }
        assert!(!answers.is_confirmed(&game("game-0"), &channel("local-11"), 0));
        assert!(answers.is_confirmed(&game(&format!("game-{LIMIT}")), &channel("local-11"), 0));
    }

    #[test]
    fn the_limit_keeps_every_answer_and_a_repeated_one_is_newest() {
        let mut answers = Confirmations::default();
        for at in 0..LIMIT {
            answers.confirm(game(&format!("game-{at}")), channel("local-11"), 1_000);
        }
        assert!(answers.is_confirmed(&game("game-0"), &channel("local-11"), 0));
        // Answered again, the oldest becomes the newest: the next one past
        // the limit pushes out game-1 instead.
        answers.confirm(game("game-0"), channel("local-11"), 1_000);
        answers.confirm(game("one-more"), channel("local-11"), 1_000);
        assert!(answers.is_confirmed(&game("game-0"), &channel("local-11"), 0));
        assert!(!answers.is_confirmed(&game("game-1"), &channel("local-11"), 0));
    }
}
