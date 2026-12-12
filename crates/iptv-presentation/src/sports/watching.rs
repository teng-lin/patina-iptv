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
    /// Both team identifiers when the matchup has them, in display order.
    pub codes: Option<[String; 2]>,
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
    /// The score-free, localized spoken matchup.
    pub spoken_title: String,
    /// The teams' short marks, "NPT · LKC".
    pub codes: String,
    /// The one-line matchup shown when this tile has focus.
    pub focused_title: String,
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

/// Whether free-form text carries a score. Ambiguous clock and date forms are kept.
pub fn looks_scored(text: &str) -> bool {
    text.char_indices()
        .filter(|&(_, separator)| matches!(separator, '-' | '–' | '—' | ':'))
        .any(|(at, separator)| {
            let (before, after) = (&text[..at], &text[at + separator.len_utf8()..]);
            let (start, end) = (before.trim_end(), after.trim_start());
            let left_len = start.bytes().rev().take_while(u8::is_ascii_digit).count();
            let right_len = end.bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=3).contains(&left_len) || !(1..=3).contains(&right_len) {
                return false;
            }
            let (prefix, left) = start.split_at(start.len() - left_len);
            let (right, suffix) = end.split_at(right_len);
            if start.len() != before.len() || end.len() != after.len() {
                return true;
            }
            match separator {
                ':' => explicit_score(prefix) || !clock_like(prefix, left, right),
                '-' => !date_like(prefix, left, right, suffix),
                _ => true,
            }
        })
}

fn clock_like(prefix: &str, left: &str, right: &str) -> bool {
    if right.len() != 2 || !right.parse::<u8>().is_ok_and(|seconds| seconds < 60) {
        return false;
    }
    (left.len() <= 2 && left.parse::<u8>().is_ok_and(|hours| hours < 24))
        || (left.len() == 2
            && left.parse::<u8>().is_ok_and(|minutes| minutes < 60)
            && prefix.strip_suffix(':').is_some_and(|before| {
                let hours = trailing_digits(before);
                hours.len() <= 2 && hours.parse::<u8>().is_ok_and(|hours| hours < 24)
            }))
}

fn date_like(prefix: &str, left: &str, right: &str, suffix: &str) -> bool {
    let (Ok(a), Ok(b)) = (left.parse::<u8>(), right.parse::<u8>()) else {
        return false;
    };
    let month_day = |month, day| (1..=12).contains(&month) && (1..=31).contains(&day);
    if !(month_day(a, b) || month_day(b, a)) {
        return false;
    }
    let year_before = prefix
        .strip_suffix('-')
        .is_some_and(|before| trailing_digits(before).len() == 4);
    let year_after = suffix
        .strip_prefix('-')
        .is_some_and(|after| after.bytes().take_while(u8::is_ascii_digit).count() == 4);
    year_before || year_after || (left.len() == 2 && right.len() == 2 && !explicit_score(prefix))
}

fn explicit_score(prefix: &str) -> bool {
    let cue =
        prefix.trim_end_matches(|ch: char| ch.is_ascii_whitespace() || matches!(ch, ':' | '='));
    let word = cue
        .rsplit(|ch: char| !ch.is_ascii_alphabetic())
        .next()
        .unwrap_or_default();
    ["score", "final", "result", "ft"]
        .iter()
        .any(|cue| word.eq_ignore_ascii_case(cue))
}

fn trailing_digits(text: &str) -> &str {
    let len = text.bytes().rev().take_while(u8::is_ascii_digit).count();
    &text[text.len() - len..]
}

#[cfg(test)]
mod tests {
    use super::looks_scored;

    #[test]
    fn distinguishes_colon_scores_from_clocks() {
        for score in ["2:1", "0:0", "24:17", "2 : 1"] {
            assert!(
                looks_scored(&format!("Generated Sports {score}")),
                "{score}"
            );
        }
        for clock in ["19:30", "9:05", "00:00", "19:30:45"] {
            assert!(
                !looks_scored(&format!("Generated Sports {clock}")),
                "{clock}"
            );
        }
    }

    #[test]
    fn masks_compound_and_explicit_results() {
        for label in [
            "Generated Replay 24-17/2026",
            "Generated Replay 2:1/12-12",
            "Generated Replay 2-1/3-0",
            "Generated Arena Final 17-10",
            "Generated Arena Score: 10-17",
            "Generated Arena Score: 7:10",
        ] {
            assert!(looks_scored(label), "{label}");
        }
    }

    #[test]
    fn preserves_numeric_dates() {
        for date in ["12-12", "2026-12-12", "12-12-2026", "2026-3-12"] {
            assert!(!looks_scored(&format!("Generated Sports {date}")), "{date}");
        }
    }

    #[test]
    fn recognizes_score_separators_with_optional_spaces() {
        for score in ["24-17", "24–17", "24 — 17", "24:17"] {
            assert!(looks_scored(&format!("Local Sports {score}")), "{score}");
        }
        assert!(!looks_scored("Local Sports 24 — After the game"));
    }
}
