//! Finding a film across playlists: the right one of two with one title, a
//! playlist whose catalog failed, and a genre's own titles.
use crate::{
    headless::Headless,
    personalization::step,
    support::Server,
    vod_library::{engine, open_movies, open_quiet_store, quiet_source_policy, xtream_source},
};
use iptv_providers::{HttpResponse, model::ContentKind, xtream};
use nsh_core::platform::Idiom;
use std::time::Duration;

/// Both playlists number their genres alike, as providers do.
const GENRES: &str = r#"[
  {"category_id": "8", "category_name": "Generated comedies"},
  {"category_id": "9", "category_name": "Generated dramas"}
]"#;
/// Alpha: a comedy, a drama, one that is both, and one without a genre.
const ALPHA: &str = r#"[
  {"stream_id": 10, "name": "Generated Aurora", "year": "2019", "category_id": "8", "container_extension": "mp4"},
  {"stream_id": 11, "name": "Generated Brook", "category_id": "9", "container_extension": "mp4"},
  {"stream_id": 12, "name": "Generated Cove", "category_id": "9", "category_ids": [9, 8], "container_extension": "mp4"},
  {"stream_id": 13, "name": "Generated Dune", "container_extension": "mp4"}
]"#;
/// Beta: another film titled Aurora, and a drama with a comedy's id in alpha.
const BETA: &str = r#"[
  {"stream_id": 20, "name": "Generated Aurora", "year": "2021", "category_id": "8", "container_extension": "mp4"},
  {"stream_id": 10, "name": "Generated Ember", "category_id": "9", "container_extension": "mp4"}
]"#;

const AURORA_ALPHA: &str = "/^Generated Aurora · 2019 · Generated alpha$/";
const AURORA_BETA: &str = "/^Generated Aurora · 2021 · Generated beta$/";
const FAILED: &str = "text:Last refresh failed: the answer was not a playlist";

/// The guide of two playlists with films, and with `failed` a third whose
/// first import fails: a playlist without a successful import is always due
/// at start, and the local server answers no catalog.
fn library(home: &crate::isolated::Home, failed: bool) -> (Server, Headless) {
    let server = Server::start(&[("/player_api.php", "{}".into())]);
    let (_, mut store) = open_quiet_store(home, &[("playlists.include_vod", true)]);
    let live = iptv_providers::m3u::parse_m3u(
        "#EXTM3U\n#EXTINF:-1 group-title=\"Generated group\",Generated live\nhttps://example.test/live.ts\n",
    );
    let genres = xtream::parse_categories(&HttpResponse::ok(GENRES), ContentKind::Movie).unwrap();
    let groups = [live.groups, genres.items].concat();
    for (name, films) in [("alpha", ALPHA), ("beta", BETA), ("gamma", "[]")] {
        if name == "gamma" && !failed {
            continue;
        }
        let source = store
            .add_source(&xtream_source(
                &format!("Generated {name}"),
                &server.base,
                &format!("generated-{name}"),
                "generated-pass",
            ))
            .unwrap();
        store
            .set_source_policy(source, quiet_source_policy())
            .unwrap();
        if name == "gamma" {
            continue;
        }
        let films = xtream::parse_vod_streams(&HttpResponse::ok(films)).unwrap();
        store
            .replace_catalog(source, &groups, &live.channels.items, &films.items, &[])
            .unwrap();
    }
    store.set_all_playlists(true).unwrap();
    drop(store);
    let mut app = Headless::start_controlled(engine(Idiom::Desktop)).unwrap();
    step(app.wait_for_within(
        "id:guide-row >> text:Generated live",
        Duration::from_secs(20),
    ));
    (server, app)
}

/// Waits until the films listed are `labels`, all of them and no others.
#[track_caller]
fn lists(app: &mut Headless, what: &str, labels: &[&str]) {
    step(app.wait_until(what, Duration::from_secs(10), |screen| {
        screen
            .count("id:vod-title")
            .is_ok_and(|n| n == labels.len())
            && labels.iter().all(|label| {
                screen
                    .count(&format!("label:{label}"))
                    .is_ok_and(|n| n == 1)
            })
    }));
}

/// Whether the page says that a playlist's catalog failed. A reload hides
/// the notice, so a page that should have it is waited for.
#[track_caller]
fn says_failed(app: &mut Headless, failed: bool) {
    if failed {
        step(app.wait_for(FAILED));
    } else {
        assert_eq!(app.screen().count(FAILED).unwrap(), 0);
    }
}

/// Types into the Movies page's search, opened with its button: from the
/// films, Up would reach Retry while a playlist is missing.
fn search_films(app: &mut Headless, text: &str) {
    step(app.press("id:vod-focused-metadata >> role:button[Search]"));
    step(app.wait_for("id:vod-search"));
    search_again(app, text);
}

/// Replaces what the open search holds: typing alone would add to it.
fn search_again(app: &mut Headless, text: &str) {
    step(app.clear("id:vod-search"));
    step(app.type_text("id:vod-search", text));
}

/// Two playlists each have a film titled Aurora. Search on the Movies page
/// lists both with year and playlist; the one opened says which it is, and
/// nothing plays. With `failed`, the page says all along that a playlist is
/// missing, whether the search finds something or not.
fn identify(home: crate::isolated::Home, failed: bool) {
    let (_server, mut app) = library(&home, failed);
    open_movies(&mut app);
    let everything = [
        AURORA_ALPHA,
        AURORA_BETA,
        "/^Generated Brook · Generated alpha$/",
        "/^Generated Cove · Generated alpha$/",
        "/^Generated Dune · Generated alpha$/",
        "/^Generated Ember · Generated beta$/",
    ];
    lists(&mut app, "every film of both playlists", &everything);
    says_failed(&mut app, failed);

    search_films(&mut app, "aurora");
    lists(&mut app, "both films", &[AURORA_ALPHA, AURORA_BETA]);
    says_failed(&mut app, failed);

    search_again(&mut app, "generated nothing");
    step(app.wait_for("text:No titles found."));
    says_failed(&mut app, failed);

    search_again(&mut app, "aurora");
    lists(&mut app, "both films again", &[AURORA_ALPHA, AURORA_BETA]);
    step(app.press(&format!("label:{AURORA_BETA}")));
    step(app.wait_for("text:Play from beginning"));
    // The guide stays mounted behind and names alpha too.
    step(app.wait_for("id:vod-screen >> text:2021 · Generated beta"));
    assert_eq!(
        app.screen()
            .count("id:vod-screen >> text:/2019|Generated alpha/")
            .unwrap(),
        0,
        "the other film"
    );
    assert_eq!(iptv_app::player_opens(0), 0, "nothing plays");
}

#[test]
fn movies_search_tells_two_films_with_one_title_apart_by_year_and_playlist() {
    let Some(home) = isolated!() else { return };
    identify(home, false);
}

#[test]
fn movies_search_keeps_saying_that_a_playlist_failed() {
    let Some(home) = isolated!() else { return };
    identify(home, true);
}

/// A genre lists its own films of its own playlist: also one filed under two
/// genres, never one without a genre or another playlist's with the same ids.
#[test]
fn a_genre_lists_all_its_films_and_no_others() {
    let Some(home) = isolated!() else { return };
    let (_server, mut app) = library(&home, false);
    open_movies(&mut app);
    // One name can be in the list twice: alpha's comes first.
    for (genre, at, films) in [
        (
            "comedies",
            0,
            &[AURORA_ALPHA, "/^Generated Cove · Generated alpha$/"][..],
        ),
        (
            "dramas",
            0,
            &[
                "/^Generated Brook · Generated alpha$/",
                "/^Generated Cove · Generated alpha$/",
            ],
        ),
        ("comedies", 1, &[AURORA_BETA]),
        ("dramas", 1, &["/^Generated Ember · Generated beta$/"]),
    ] {
        step(app.press(&format!(
            "id:vod-category >> text:Generated {genre} >> nth={at}"
        )));
        lists(&mut app, &format!("{genre} {at}"), films);
        step(app.wait_for(&format!("id:vod-browse-heading >> text:Generated {genre}")));
    }
}
