use super::*;

fn rows() -> [SportsChannel; 2] {
    [
        channel(
            "slot",
            "Premier League 8: Generated Rovers vs Generated City",
        ),
        channel("affiliate", "US | KQZX-DT HD"),
    ]
}

fn ids(options: &[SportsOption]) -> Vec<&str> {
    options
        .iter()
        .map(|hint| hint.option.channel.channel.as_str())
        .collect()
}

#[test]
fn only_unfinished_games_compete_for_a_numbered_slot() {
    let mut first = fixture("first", 1_600);
    first.event.status = EventStatus::Live;
    let next = fixture("next", 10_000);
    let schedule = observed(vec![first.clone(), next.clone()]);
    let rows = rows();
    let at = |now| {
        let hints = collect(games(&schedule, now), guide_window(), &rows, &[]);
        current(hints, &schedule, now)
    };
    assert_eq!(ids(&at(8_799)), ["affiliate", "affiliate"]);
    // The interval holds a typical duration. A game still live keeps its slot.
    assert_eq!(ids(&at(8_800)), ["affiliate"]);
    let collected: Vec<_> = collect(games(&schedule, 8_800), guide_window(), &rows, &[])
        .into_iter()
        .flat_map(|set| set.options)
        .map(|hint| hint.choice)
        .collect();
    assert_eq!(ids(&collected), ["affiliate"]);
    // The overrun can also be published after the read that saw only the next game.
    let alone = observed(vec![next.clone()]);
    let hints = collect(games(&alone, 8_800), guide_window(), &rows, &[]);
    assert_eq!(ids(&current(hints, &schedule, 8_800)), ["affiliate"]);

    // A game never reported live stops competing once its time has passed.
    first.event.status = EventStatus::Scheduled;
    let unreported = observed(vec![first.clone(), next.clone()]);
    let hints = collect(games(&unreported, 8_800), guide_window(), &rows, &[]);
    assert_eq!(
        ids(&current(hints, &unreported, 8_800)),
        ["slot", "affiliate"]
    );

    first.event.status = EventStatus::Final;
    let finished = observed(vec![first, next.clone()]);
    let single = observed(vec![next]);
    for before in [&single, &finished] {
        let hints = collect(games(before, 2_000), guide_window(), &rows, &[]);
        assert_eq!(
            ids(&current(hints, &finished, 2_000)),
            ["slot", "affiliate"]
        );
    }
}

#[test]
fn a_new_game_matching_an_epg_alias_invalidates_only_that_slot() {
    let first = fixture("first", 1_600);
    let mut other = fixture("other", 2_000);
    other.event.participants[0].name = "Generated Stars".into();
    other.event.participants[0].key = TeamKey("Generated Stars".into());
    let before = observed(vec![first.clone()]);
    let after = observed(vec![first, other]);
    let mut rows = rows();
    rows[0].epg_name = Some("Generated Rovers vs Generated Stars".into());
    let read = || collect(games(&before, 1_000), guide_window(), &rows, &[]);
    assert_eq!(ids(&current(read(), &before, 1_000)), ["slot", "affiliate"]);
    assert_eq!(ids(&current(read(), &after, 1_000)), ["affiliate"]);
    let fresh = collect(games(&after, 1_000), guide_window(), &rows, &[]);
    assert_eq!(
        ids(&current(fresh, &after, 1_000)),
        ["affiliate", "affiliate"]
    );
    assert!(current(read(), &after, 8_800).is_empty());
}
