use super::{directory, group_league, team_hint};

#[test]
fn pass_groups_and_decorated_stations_use_exact_roster_names() {
    let team = directory::team_from_name("nba", "Briar Harbor Glimmers")
        .unwrap()
        .key;
    for (group, station) in [
        (
            "USA | NBA League Pass",
            "NBA League Pass | BHG (Home Feed) HD",
        ),
        ("NBA LP Teams", "US: BHG Away English FHD"),
        ("NBA Team Feeds", "Briar Harbor Glimmers HEVC 1080p"),
    ] {
        assert_eq!(
            team_hint(Some(group), Some(station), None),
            Some(team.clone()),
            "{group} / {station}"
        );
    }
}

#[test]
fn pass_groups_require_an_explicit_uncontested_league() {
    for group in [
        "League Pass",
        "NBA League Pass 2",
        "NBA / NFL",
        "EPL League Pass",
        "NBA League Pass Replays",
    ] {
        assert_eq!(group_league(group), None, "{group}");
    }
    for station in [
        "Briar Harbor HD",
        "BHG vs BHS",
        "EPL BHG",
        "BHG Extra",
        "Event 7",
    ] {
        assert_eq!(
            team_hint(Some("NBA League Pass"), Some(station), None),
            None,
            "{station}"
        );
    }
}

#[test]
fn guide_ids_cannot_override_conflicting_decorated_teams_or_event_numbers() {
    for station in [
        "BHS Home Feed HD",
        "BHG @ BHS",
        "NBA League Pass NFL Northport",
        "NBA League Pass 03",
        "Event 7",
        "BHG vs BHS",
    ] {
        assert_eq!(
            team_hint(Some("NBA"), Some(station), Some("BriarHarborGlimmers.NBA")),
            None,
            "{station}"
        );
    }
}

#[test]
fn decorations_stay_scoped_to_team_feeds() {
    let team = directory::team_from_name("nfl", "Northport").unwrap().key;
    assert_eq!(
        team_hint(Some("NFL Team Channels"), Some("NP Home HD"), None),
        Some(team)
    );
    assert_eq!(
        team_hint(Some("EPL"), Some("Mossgate Home Feed"), None),
        None
    );
    assert_eq!(team_hint(None, Some("BHG Away HD"), None), None);
}
