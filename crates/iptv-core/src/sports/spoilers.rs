//! Recognize score-bearing text from an unstructured programme guide.

use super::profile::COMPATIBILITY_GRAMMAR;

/// Whether free-form text carries a score. Ambiguous clock and date forms are kept.
pub fn looks_scored(text: &str) -> bool {
    named_result(text)
        || text
            .char_indices()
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
                let clock_marker = prefix
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|word| word.eq_ignore_ascii_case("at"));
                if matches!(separator, '-' | ':') && clock_marker && clock_like(prefix, left, right)
                {
                    return false;
                }
                if prefix
                    .split_once(':')
                    .is_some_and(|(label, _)| result_heading(label))
                {
                    return true;
                }
                if archive_programme_number(prefix, suffix) {
                    return false;
                }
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

fn named_result(text: &str) -> bool {
    let Some((cue, body)) = text.split_once(':') else {
        return false;
    };
    if !result_heading(cue) {
        return false;
    }
    let mut name_seen = false;
    let mut scores = 0;
    for word in body.split_whitespace() {
        let word = word.trim_matches(|ch: char| !ch.is_alphanumeric());
        if name_seen && (1..=3).contains(&word.len()) && word.bytes().all(|ch| ch.is_ascii_digit())
        {
            scores += 1;
            name_seen = false;
        } else {
            name_seen |= word.chars().any(char::is_alphabetic);
        }
    }
    scores >= 2
}

fn result_heading(label: &str) -> bool {
    ["ft", "full time", "score", "final", "result"]
        .iter()
        .any(|word| label.trim().eq_ignore_ascii_case(word))
}

fn archive_programme_number(prefix: &str, suffix: &str) -> bool {
    let heading = prefix.trim_matches(|ch: char| !ch.is_alphanumeric());
    let numbering = heading.split_whitespace().next_back().unwrap_or_default();
    let archive = suffix.trim_matches(|ch: char| !ch.is_alphanumeric());
    let grammar = &COMPATIBILITY_GRAMMAR;
    grammar
        .archive_words
        .iter()
        .any(|word| archive.eq_ignore_ascii_case(word))
        && (grammar
            .numbered_archive_programmes
            .iter()
            .any(|programme| heading.eq_ignore_ascii_case(programme))
            || numbering.eq_ignore_ascii_case("episode")
            || heading.eq_ignore_ascii_case("season")
            || heading.eq_ignore_ascii_case("series"))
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
    fn archive_labels_do_not_unmask_scores() {
        let exposed: Vec<_> = [
            "FT: Alderwick 2-1 Classics",
            "Alderwick 2-1 Classics",
            "Alderwick wins series 2-1 Classics",
            "Final: Alderwick won the series 2–1 Classics",
            "Darts: 2-1 Classics: Alderwick v Brackenford",
            "Generated Football 24-17 Archive",
            "Generated Football 24-17 Replay",
            "2-1 (Replay)",
            "3-2 Delayed",
            "6:4 Rerun",
            "Generated Curling 6 — 4 RERUN",
            "Generated Curling 6:4 · (Replay)",
            "Generated Football 24–17 Repeat",
            "Generated Football 24 — 17 Encore",
            "Generated Football 24-17 Tape",
        ]
        .into_iter()
        .filter(|title| !looks_scored(title))
        .collect();
        assert!(exposed.is_empty(), "scores exposed in {exposed:?}");
    }

    #[test]
    fn keeps_archive_programme_numbers_and_clocks() {
        for title in [
            "Darts: 6-4 Classic",
            "Snooker 6–4 Classics",
            "Generated Curling Episode 6 — 4 Archive",
            "Season 2026-27 Archive",
            "News at 10-30",
            "Final: kickoff at 18:30",
            "Final: kickoff at 18-30",
        ] {
            assert!(!looks_scored(title), "{title}");
        }
    }
}
