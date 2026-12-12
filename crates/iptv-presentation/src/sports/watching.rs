//! A game over full-screen video, as the player shows it: the matchup,
//! where it stands, the channel and how sure Patina is that the channel
//! shows it. Scores never come with it.

use iptv_core::sports::EventKey;

/// How sure Patina is that the channel on screen shows the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sure {
    /// The guide's evidence verifies the airing: "on your channels".
    Verified,
    /// The viewer said so on this TV ("Yes, keep watching").
    Confirmed,
    /// A candidate channel nobody has verified yet.
    Unsure,
}

/// Where the game on screen stands. Scores never come with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    /// Not started yet.
    Upcoming,
    /// Being played.
    Live,
    /// Over.
    Final,
    /// Rescheduled without a current playable time.
    Postponed,
    /// Called off.
    Canceled,
}

/// The game on screen over full-screen video, for the info card, the
/// banner and the play bar (the app's games over video).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameOnScreen {
    /// The game.
    pub event: EventKey,
    /// The matchup, "Northport – Lake City".
    pub title: String,
    /// The teams' names, in the matchup's order.
    pub teams: Vec<String>,
    /// The channel's name or its score-free channel label.
    pub channel: String,
    /// How sure Patina is that the channel shows it.
    pub sure: Sure,
    /// Where the game stands.
    pub state: GameState,
    /// The matchup Right (the previous channel) returns to, after a switch
    /// from another game.
    pub back_to: Option<String>,
}

/// A tile of the strip's live games section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveGame {
    /// The game.
    pub event: EventKey,
    /// The matchup.
    pub title: String,
    /// The teams' names, in the matchup's order.
    pub teams: Vec<String>,
    /// The teams' short marks, "NPT · LKC".
    pub codes: String,
    /// The channel it plays on (the first verified one, else a candidate).
    pub channel: String,
    /// How sure Patina is that the channel shows it.
    pub sure: Sure,
    /// It is the game on screen.
    pub playing: bool,
    /// One of the viewer's teams plays.
    pub mine: bool,
}

/// The strip's live games section: none while no game is live.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveGames {
    /// The fan's teams first, then by kickoff.
    pub games: Vec<LiveGame>,
    /// Live games no channel of the viewer's lists.
    pub elsewhere: usize,
}

/// Whether free-form text carries something like a score ("21-17").
pub fn looks_scored(text: &str) -> bool {
    text.char_indices()
        .filter(|&(_, separator)| matches!(separator, '-' | '–' | '—' | ':'))
        .any(|(at, separator)| {
            let before = text[..at].trim_end();
            let after = text[at + separator.len_utf8()..].trim_start();
            let digits_before = before.bytes().rev().take_while(u8::is_ascii_digit).count();
            let digits_after = after.bytes().take_while(u8::is_ascii_digit).count();
            (1..=3).contains(&digits_before) && (1..=3).contains(&digits_after)
        })
}

#[cfg(test)]
mod tests {
    use super::looks_scored;

    #[test]
    fn recognizes_score_separators_with_optional_spaces() {
        for score in ["24-17", "24–17", "24 — 17", "24:17"] {
            assert!(looks_scored(&format!("Local Sports {score}")), "{score}");
        }
        assert!(!looks_scored("Local Sports 24 — After the game"));
    }
}
