//! Sharing a library with another device and importing one, as the user sees
//! it: the app on one side, a real peer over loopback QUIC and mDNS on the
//! other. Every press a side needs is in here, so one more would fail.
//!
//! Synthetic data only: generated playlists.

use crate::AppHeadlessExt;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use crate::device_signals::{node, report};
use crate::headless::Headless;
use crate::personalization::{self, step};
use iptv_providers::model::{M3uSourceConfig, Source, SourceConfig};
use iptv_providers::{ContentId, SecretUrl};
use iptv_store_sqlite::{SourceId, SourcePolicy, Store};
use iptv_sync::nearby::{Announcement, NearbyNetwork, browse};
use iptv_sync::transport::{
    ImportSource, ReceiveSession, ShareEvent, ShareSession, SyncCancel, TransportMode, import,
};
use iptv_sync::{SyncScope, SyncState, SyncTicket};
use nsh_core::{EventKind, EventPayload, Size, element::Root, prelude::*};
use nsh_engine::EngineConfig;

/// The bound of a wait. The harness's waits scale it themselves
/// (`wait_for_within`, `wait_until`, `wait_outside`); a peer's connect timeout
/// is scaled where it is passed (`scaled_duration`). A peer's
/// `session.serve(..)` time is its session's lifetime, not a wait: the test
/// waits on the peer's result through `finished`, which scales.
const WAIT: Duration = Duration::from_secs(20);

/// Runs the other device on its own thread; its result arrives when done.
fn peer<T, F>(work: impl FnOnce() -> F + Send + 'static) -> Receiver<T>
where
    T: Send + 'static,
    F: Future<Output = T>,
{
    let (done, result) = channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let _ = done.send(runtime.block_on(work()));
    });
    result
}

#[track_caller]
fn finished<T>(app: &mut Headless, what: &str, result: &Receiver<T>) -> T {
    let mut value = None;
    step(app.wait_outside(what, WAIT, || {
        value = value.take().or_else(|| result.try_recv().ok());
        value.is_some()
    }));
    value.unwrap()
}

/// Adds a playlist opened from the link `url`.
fn add_linked(store: &mut Store, name: &str, url: &str) -> SourceId {
    let source = store.add_source(&Source {
        name: name.into(),
        config: SourceConfig::M3u(M3uSourceConfig {
            location: SecretUrl::new(url),
            user_agent: None,
            referrer: None,
            origin: None,
        }),
    });
    source.unwrap()
}

/// The app with a playlist from a link and one from a file, sharing them:
/// Settings → Playlists, then one press.
fn share(here: &str, network: &str, form: &str) -> Option<personalization::Fixture> {
    let env = [
        ("IPTV_TEST_SYNC_NETWORK", network),
        ("IPTV_TEST_DEVICE_SIGNALS", "1"),
    ];
    let home = crate::isolated::run_with_env(here, &env)?;
    let mut fixture = personalization::launch_prepared(
        home,
        iptv_settings::Settings::new(),
        |path, _| {
            let mut store = crate::isolated::open_database(path).unwrap();
            let url = "https://synthetic.invalid/study.m3u";
            let linked = add_linked(&mut store, "Study playlist", url);
            let by_hand = SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            };
            store.set_source_policy(linked, by_hand).unwrap();
            let channel = ContentId::from_stored("study-1");
            store.set_favorite(linked, &channel, true).unwrap();
        },
        |_| {},
        |_| {},
    );
    let app = &mut fixture.app;
    if form != "desktop" {
        report(app, form, false, false);
    }
    step(app.open_settings_playlists());
    step(app.press("id:settings-content >> text:Share with another device"));
    step(app.wait_for_within("id:sync-qr-code", WAIT));
    Some(fixture)
}

/// The linked playlist went over with its favorite; the file's did not.
#[track_caller]
fn assert_study_library(state: &SyncState) {
    let names: Vec<_> = state.sources.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Study playlist"]);
    assert_eq!(state.favorites.len(), 1);
}

#[test]
fn a_device_that_scans_the_shared_code_gets_the_library_with_no_further_press() {
    fn here() {}
    let Some(mut fixture) = share(std::any::type_name_of_val(&here), "app-scan", "desktop") else {
        return;
    };
    let app = &mut fixture.app;
    // The text of the code on screen.
    step(app.press("id:sync-send-code"));
    step(app.wait_for("id:sync-send-code >> text:Copied"));
    let code = app.screen().clipboard().unwrap().to_owned();
    let imported = peer(async move || {
        let source = ImportSource::Ticket(SyncTicket::decode(&code).unwrap());
        let cancel = SyncCancel::new();
        let mode = TransportMode::LoopbackOnly;
        let connect = crate::isolated::scaled_duration(WAIT);
        let import = import(mode, &source, "Phone", connect, cancel, |_| {
            panic!("a scanned code asks for no number")
        });
        let import = import.await.unwrap();
        let state = import.state.clone();
        import.finish(true).await;
        state
    });
    step(app.wait_for_within("text:Phone has your library", WAIT));
    let state = finished(app, "the phone's import", &imported);
    assert_study_library(&state);
}

#[test]
fn a_nearby_device_gets_the_library_after_one_approval_against_the_same_number() {
    fn here() {}
    let Some(mut fixture) = share(std::any::type_name_of_val(&here), "app-near", "desktop") else {
        return;
    };
    let app = &mut fixture.app;
    let (show, number) = channel();
    let (received_tx, received) = channel();
    let (allow_finish, finish_allowed) = tokio::sync::oneshot::channel::<()>();
    let imported = peer(async move || {
        let mut nearby = browse(&NearbyNetwork::loopback("app-near"), SyncCancel::new()).unwrap();
        let found = nearby.wait_for(|found| !found.is_empty()).await.unwrap()[0].clone();
        let source = ImportSource::Nearby(found);
        let cancel = SyncCancel::new();
        let mode = TransportMode::LoopbackOnly;
        let connect = crate::isolated::scaled_duration(WAIT);
        let import = import(mode, &source, "Living Room", connect, cancel, move |code| {
            show.send(code).unwrap();
        });
        let import = import.await.unwrap();
        let state = import.state.clone();
        received_tx.send(()).unwrap();
        let _ = finish_allowed.await;
        import.finish(true).await;
        state
    });
    step(app.wait_for_within("text:Living Room wants your library", WAIT));
    let number = finished(app, "the number on the other device", &number);
    let (first, rest) = number.split_at(3);
    assert!(
        app.screen()
            .matches(&format!("text:{first} {rest}"))
            .unwrap(),
        "this device shows {number} too"
    );
    assert!(
        !app.screen()
            .matches("text:Sending your library to Living Room…")
            .unwrap(),
        "sending UI must not show before approval"
    );
    assert!(
        !app.screen()
            .matches("text:Living Room has your library")
            .unwrap(),
        "completion UI must not show before approval"
    );
    assert_eq!(
        received.try_recv(),
        Err(TryRecvError::Empty),
        "peer has not received the library payload at the approval prompt"
    );
    assert_eq!(
        imported.try_recv(),
        Err(TryRecvError::Empty),
        "peer has not completed its import at the approval prompt"
    );
    step(app.press("id:sync-approve"));
    step(app.wait_for_within("text:Sending your library to Living Room…", WAIT));
    finished(app, "the living room's library payload", &received);
    assert!(
        !app.screen()
            .matches("text:Living Room has your library")
            .unwrap(),
        "completion waits until the peer confirms saving the library"
    );
    allow_finish.send(()).unwrap();
    step(app.wait_for_within("text:Living Room has your library", WAIT));
    let state = finished(app, "the living room's import", &imported);
    assert_study_library(&state);
}

#[test]
fn a_phone_that_scans_the_new_tvs_code_sends_the_library_with_no_further_press() {
    fn here() {}
    let Some(mut fixture) = share(std::any::type_name_of_val(&here), "app-send", "phone") else {
        return;
    };
    let app = &mut fixture.app;
    let (show, code) = channel();
    let received = peer(async move || {
        let (events, _admitted) = tokio::sync::mpsc::unbounded_channel();
        let mode = TransportMode::LoopbackOnly;
        let session = ReceiveSession::start(mode, "Bedroom TV", events).await;
        let session = session.unwrap();
        show.send(session.ticket().encode()).unwrap();
        let import = session.serve(Duration::from_secs(120), SyncCancel::new());
        let import = import.await.unwrap();
        let state = import.state.clone();
        import.finish(true).await;
        state
    });
    step(app.press("id:sync-scan-code"));
    see_code(app, &code);
    step(app.wait_for_within("text:Bedroom TV has your library", WAIT));
    let state = finished(app, "the TV's import", &received);
    assert_study_library(&state);
}

#[test]
fn a_waiting_tv_gets_the_library_once_its_number_is_typed() {
    fn here() {}
    let Some(mut fixture) = share(std::any::type_name_of_val(&here), "app-num", "desktop") else {
        return;
    };
    let app = &mut fixture.app;
    let (show, number) = channel();
    let received = peer(async move || {
        let (events, _admitted) = tokio::sync::mpsc::unbounded_channel();
        let mode = TransportMode::LoopbackOnly;
        let session = ReceiveSession::start(mode, "Bedroom TV", events).await;
        let session = session.unwrap();
        show.send(session.number().to_owned()).unwrap();
        let (device, port) = session.announcement().unwrap();
        let network = NearbyNetwork::loopback("app-num");
        let _announced = Announcement::start(&network, &device, port).unwrap();
        let import = session.serve(Duration::from_secs(120), SyncCancel::new());
        let import = import.await.unwrap();
        let state = import.state.clone();
        import.finish(true).await;
        state
    });
    step(app.wait_for_within("id:sync-nearby-device >> text:Bedroom TV", WAIT));
    step(app.press("id:sync-nearby-device"));
    step(app.wait_for("text:Enter the number on Bedroom TV"));
    let number = finished(app, "the number on the TV", &number);
    for digit in number.chars() {
        step(app.press_key(&digit.to_string()));
    }
    step(app.wait_for_within("text:Bedroom TV has your library", WAIT));
    let state = finished(app, "the TV's import", &received);
    assert_study_library(&state);
}

const STUDY: &str = "#EXTM3U\n\
    #EXTINF:-1 group-title=\"News\",Shared One\nhttp://stream.example.test/1\n\
    #EXTINF:-1 group-title=\"News\",Shared Two\nhttp://stream.example.test/2\n";

/// Another device with one playlist, sharing it. It approves whoever asks;
/// its code and the number it showed arrive on the channels.
struct Sharer {
    code: Receiver<String>,
    number: Receiver<String>,
    shared: Receiver<String>,
}

/// `playlist` is what its provider answers, none being an error.
fn sharer(
    home: &std::path::Path,
    network: Option<&'static str>,
    playlist: impl Fn() -> Option<&'static str> + Send + Sync + 'static,
) -> Sharer {
    let port = crate::cov_settings_wizard::serve(move |_| playlist());
    let mut store = Store::open(home.join("other-device.sqlite")).unwrap();
    let url = format!("http://127.0.0.1:{port}/study.m3u");
    add_linked(&mut store, "Study playlist", &url);
    let state = store.export_sync_state(SyncScope::ALL).unwrap();
    let (show, code) = channel();
    let (show_number, number) = channel();
    let shared = peer(async move || {
        let (events, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let mode = TransportMode::LoopbackOnly;
        let session = ShareSession::start(mode, state, SyncScope::ALL, "Study PC", events);
        let session = session.await.unwrap();
        show.send(session.ticket().encode()).unwrap();
        let _announced = network.map(|tag| {
            let (device, port) = session.announcement().unwrap();
            Announcement::start(&NearbyNetwork::loopback(tag), &device, port).unwrap()
        });
        tokio::spawn(async move {
            while let Some(event) = asked.recv().await {
                if let ShareEvent::Request(request) = event {
                    show_number.send(request.code).unwrap();
                    request.answer.send(true).unwrap();
                }
            }
        });
        let shared = session.serve(Duration::from_secs(120), SyncCancel::new());
        shared.await.unwrap().device_name
    });
    Sharer {
        code,
        number,
        shared,
    }
}

/// A first run, with Import chosen on the welcome page.
fn first_run(form: &str, size: (f32, f32)) -> Headless {
    let mut config = EngineConfig {
        viewport: Size::new(px(size.0), px(size.1)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    crate::headless::configure_mobile_editor(&mut config);
    let mut app = Headless::start_controlled(crate::headless::settings_config(config)).unwrap();
    step(app.wait_for("id:wizard-welcome"));
    if form != "desktop" {
        report(&mut app, form, false, false);
    }
    step(app.press("text:Import from another device"));
    step(app.wait_for("id:device-sync-screen"));
    app
}

/// The wizard and the Import screen are gone and the guide lists the channels.
#[track_caller]
fn lands_in_the_guide(app: &mut Headless) {
    step(app.wait_for_within("text:Library imported from Study PC", WAIT));
    step(app.wait_for_import("text:Shared One"));
    step(app.wait_for_gone("id:device-sync-screen", WAIT));
    step(app.wait_for_gone("id:wizard-welcome", WAIT));
}

#[test]
fn a_new_phone_that_sees_the_code_lands_in_the_guide_with_no_further_press() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    // A provider that answers when told to.
    let (ask, asked) = channel();
    let (answer, told) = channel::<()>();
    let told = std::sync::Mutex::new(told);
    let other = sharer(home.path(), None, move || {
        let _ = ask.send(());
        let _ = told.lock().unwrap().recv();
        Some(STUDY)
    });
    let mut app = first_run("phone", (792.0, 360.0));
    see_code(&mut app, &other.code);
    finished(&mut app, "the provider to be asked", &asked);
    finished(&mut app, "the other device to be done", &other.shared);
    // The playlist is there, but nothing to watch yet.
    step(app.wait_for_within("id:sync-loading", WAIT));
    assert!(!app.screen().matches("text:Channel 1").unwrap());
    // The guide's empty message stays mounted behind the Import screen.
    // It must not be exposed to the viewer while the provider is loading.
    assert!(
        app.screen()
            .accessibility(Some("text:This group has no channels."))
            .unwrap()
            .is_none()
    );
    drop(answer);
    lands_in_the_guide(&mut app);
    assert!(other.number.try_recv().is_err(), "nobody had to approve");
}

/// The setup wizard closes when the imported library has something to show,
/// not when the app's data changes. The import's own data changes (its
/// playlist stored, the catalog switched to it, its refresh connecting) all
/// happen while the provider is still answering: through them the wizard and
/// the Import screen stay, and only the provider's answer lands in the guide.
/// (#1273 item 4: not reproducible, this pins the rule.)
#[test]
fn data_changes_while_the_imported_playlist_loads_leave_the_wizard_open() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let (ask, asked) = channel();
    let (answer, told) = channel::<()>();
    let told = std::sync::Mutex::new(told);
    let other = sharer(home.path(), None, move || {
        let _ = ask.send(());
        let _ = told.lock().unwrap().recv();
        Some(STUDY)
    });
    let mut app = first_run("phone", (792.0, 360.0));
    see_code(&mut app, &other.code);
    // The provider is being asked: the refresh is running, nothing to watch.
    finished(&mut app, "the provider to be asked", &asked);
    finished(&mut app, "the other device to be done", &other.shared);
    step(app.wait_for_within("id:sync-loading", WAIT));
    assert!(app.screen().matches("id:device-sync-screen").unwrap());
    assert!(app.screen().matches("id:wizard-welcome").unwrap());
    // The playlist's channels are not out yet.
    assert!(!app.screen().matches("text:Shared One").unwrap());
    // Only the import's own completion closes it.
    drop(answer);
    lands_in_the_guide(&mut app);
}

#[test]
fn a_first_library_whose_provider_fails_opens_the_playlists_and_no_placeholder() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let other = sharer(home.path(), None, || None);
    let mut app = first_run("phone", (792.0, 360.0));
    see_code(&mut app, &other.code);
    step(app.wait_for_import("id:playlists-screen >> text:Study playlist"));
    step(app.wait_for_gone("id:device-sync-screen", WAIT));
    assert!(!app.screen().matches("id:wizard-welcome").unwrap());
    assert!(!app.screen().matches("text:Channel 1").unwrap());
}

/// The other device's code comes into the camera's view.
#[track_caller]
fn see_code(app: &mut Headless, shown: &Receiver<String>) {
    step(app.wait_for("id:sync-viewfinder"));
    let code = finished(app, "the other device's code", shown);
    app.engine().control().dispatch_event(
        node(app, "sync-viewfinder"),
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "code".into(),
            data: serde_json::json!({ "code": code }),
        },
    );
}

#[test]
fn a_new_tv_picks_the_nearby_device_with_one_press_of_the_remote() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[
            ("IPTV_TEST_DEVICE_SIGNALS", "1"),
            ("IPTV_TEST_SYNC_NETWORK", "app-tv"),
        ],
    ) else {
        return;
    };
    let mut app = first_run("tv", (960.0, 540.0));
    step(app.wait_for("id:sync-waiting"));
    assert!(!app.screen().matches("id:sync-viewfinder").unwrap());
    // For a phone that has the library.
    step(app.wait_for_within("id:sync-qr-code", WAIT));
    assert!(!app.screen().matches("id:sync-paste-code").unwrap());
    let other = sharer(home.path(), Some("app-tv"), || Some(STUDY));
    step(app.wait_for_within("id:sync-nearby-device >> text:Study PC", WAIT));
    step(app.press_key("enter"));
    lands_in_the_guide(&mut app);
    finished(&mut app, "the number to approve", &other.number);
    finished(&mut app, "the other device to be done", &other.shared);
}

#[test]
fn a_pasted_text_that_is_no_code_says_so_and_closing_returns_to_the_welcome_page() {
    let Some(_home) = isolated!() else { return };
    let form = if std::env::var_os("IPTV_TEST_PLATFORM").is_some() {
        "tablet"
    } else {
        "desktop"
    };
    let mut app = first_run(form, (1280.0, 720.0));
    let lab = cfg!(feature = "mixed-pilot") && std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let pilot = "id:device-sync-pilot";
    // The finder contains native input and clipboard controls in every tier.
    step(app.wait_for("id:device-sync-screen >> id:sync-paste-code"));
    assert!(!app.screen().matches(pilot).unwrap());
    app.set_clipboard(None);
    step(app.press("id:sync-paste-code"));
    step(app.wait_for("id:sync-notice"));
    app.set_clipboard(Some("not a code".to_owned()));
    step(app.press("id:sync-paste-code"));
    step(app.wait_for("id:sync-failure"));
    if lab {
        step(app.wait_for("id:device-sync-pilot >> id:sync-failure"));
        step(app.press("id:device-sync-pilot >> id:sync-again"));
    } else {
        assert!(!app.screen().matches(pilot).unwrap());
        step(app.press("id:sync-again"));
    }
    step(app.wait_for_gone("id:sync-failure", WAIT));
    step(app.wait_for("id:device-sync-screen >> id:sync-paste-code"));
    step(app.wait_for_gone(pilot, WAIT));
    step(app.press("text:Close"));
    step(app.wait_for_gone("id:device-sync-screen", WAIT));
    assert!(app.screen().matches("id:wizard-welcome").unwrap());
}

// ---- Library setup: the guide choices and a VPN profile, sent to a device
// that shows its code (`stores::device_sync::live`'s `send` and `review`).

/// A new device on its welcome page, importing, findable on `network`: the
/// number it shows for a nearby sender.
fn importing(
    here: &str,
    network: &str,
    env: &[(&str, &str)],
) -> Option<(crate::isolated::Home, Headless, String)> {
    importing_with(here, network, env, |_| {})
}

/// [`importing`], with `prepare` changing the data directory before the
/// app starts.
fn importing_with(
    here: &str,
    network: &str,
    env: &[(&str, &str)],
    prepare: impl FnOnce(&std::path::Path),
) -> Option<(crate::isolated::Home, Headless, String)> {
    let mut overrides = vec![
        ("IPTV_TEST_SYNC_NETWORK", network),
        ("IPTV_TEST_DEVICE_SIGNALS", "1"),
    ];
    overrides.extend_from_slice(env);
    let home = crate::isolated::run_with_env(here, &overrides)?;
    let data = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&data).unwrap();
    prepare(&data);
    let mut app = first_run("desktop", (1280.0, 720.0));
    // The setup question is the test's to answer.
    app.answer_dialogs_myself();
    step(app.wait_for_within("id:sync-number", WAIT));
    let id = node(&app, "sync-number");
    let shown = app.screen().layout_nodes().into_iter().find(|n| n.id == id);
    let text = shown.and_then(|n| n.text).unwrap().text.text.clone();
    let number: String = text.chars().filter(char::is_ascii_digit).collect();
    Some((home, app, number))
}

/// Another device ("Study PC") that finds the importing device on `network`
/// and sends it `setup` with `state`, against `number`. Its result: the
/// receiving device's name, or why it failed.
fn send_setup(
    network: &'static str,
    number: String,
    state: SyncState,
    scope: SyncScope,
    setup: iptv_sync::DeviceSetup,
) -> Receiver<Result<String, String>> {
    peer(async move || {
        let mut nearby = browse(&NearbyNetwork::loopback(network), SyncCancel::new()).unwrap();
        let found = nearby.wait_for(|found| !found.is_empty()).await.unwrap()[0].clone();
        let target = iptv_sync::transport::SendTarget::Nearby {
            device: found,
            number,
        };
        let transfer = iptv_sync::transport::Transfer {
            state,
            setup: Some(setup),
        };
        let mode = TransportMode::LoopbackOnly;
        let sent = iptv_sync::transport::send(
            mode,
            &target,
            transfer,
            scope,
            "Study PC",
            crate::isolated::scaled_duration(WAIT),
            SyncCancel::new(),
        );
        sent.await
            .map(|shared| shared.device_name)
            .map_err(|err| err.to_string())
    })
}

const NOTHING: SyncScope = SyncScope {
    playlists: false,
    favorites_and_organization: false,
    watch_history: false,
};

/// The setup question, once asked: its message.
fn setup_question(app: &mut Headless) -> String {
    step(app.wait_until("the setup question", WAIT, |screen| {
        !screen.dialogs().is_empty()
    }));
    let dialog = app.pending_dialog().unwrap();
    assert_eq!(dialog.title.as_deref(), Some("Library setup"));
    dialog.message.clone().unwrap_or_default()
}

/// Answers the setup question with its button `button`.
fn answer(app: &mut Headless, button: &str) {
    step(app.answer_dialog(nsh_testing::DialogAnswer::Press(button.to_owned())));
}

/// Favorites and all channels off, recent channels on.
fn guide_setup() -> iptv_sync::DeviceSetup {
    iptv_sync::DeviceSetup {
        guide: Some(iptv_sync::GuideChoices {
            favorites: false,
            recent: true,
            all_channels: false,
        }),
        profile: None,
    }
}

/// The importing device's stored guide choices: favorites, recent, all channels.
/// No settings file yet means the defaults; any other failed read fails the
/// test, so that "nothing changed" never stands for "nothing was read".
fn stored_guide(home: &crate::isolated::Home) -> [bool; 3] {
    let path = crate::isolated::data_dir(home.path()).join("settings.json");
    let settings = match std::fs::read_to_string(&path) {
        Ok(text) => iptv_settings::Settings::from_json(&text).unwrap().0,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => iptv_settings::Settings::new(),
        Err(err) => panic!("cannot read {path:?}: {err}"),
    };
    [
        "channels.show_favorites",
        "channels.show_recent",
        "channels.show_all_channels",
    ]
    .map(|key| match settings.get(key).unwrap() {
        iptv_settings::Value::Bool(on) => on,
        other => panic!("{key} is {other:?}"),
    })
}

#[test]
fn a_received_guide_setup_lists_each_choice_and_applies_them_once_continued() {
    fn here() {}
    let Some((home, mut app, number)) =
        importing(std::any::type_name_of_val(&here), "st-guide", &[])
    else {
        return;
    };
    assert_eq!(stored_guide(&home), [true, true, true], "the defaults");
    let sent = send_setup(
        "st-guide",
        number,
        SyncState::empty(),
        NOTHING,
        guide_setup(),
    );
    let question = setup_question(&mut app);
    assert_eq!(
        question,
        "Guide settings\nFavorites · Off\nRecent channels · On\nAll channels · Off"
    );
    assert_eq!(
        stored_guide(&home),
        [true, true, true],
        "nothing before Continue"
    );
    answer(&mut app, "Continue");
    let outcome = finished(&mut app, "the sender", &sent);
    assert!(
        outcome.is_ok(),
        "the sender is told it arrived: {outcome:?}"
    );
    assert_eq!(stored_guide(&home), [false, true, false]);
}

#[test]
fn a_declined_setup_changes_nothing_and_tells_the_sender() {
    fn here() {}
    let Some((home, mut app, number)) = importing(std::any::type_name_of_val(&here), "st-no", &[])
    else {
        return;
    };
    let sent = send_setup("st-no", number, SyncState::empty(), NOTHING, guide_setup());
    let question = setup_question(&mut app);
    assert!(question.starts_with("Guide settings"), "{question}");
    answer(&mut app, "Cancel");
    let outcome = finished(&mut app, "the sender", &sent);
    assert!(
        outcome.is_err(),
        "the sender hears it was declined: {outcome:?}"
    );
    assert_eq!(stored_guide(&home), [true, true, true]);
}

#[test]
fn a_received_profile_that_is_no_vpn_profile_is_refused_without_a_question() {
    fn here() {}
    let Some((home, mut app, number)) = importing(std::any::type_name_of_val(&here), "st-bad", &[])
    else {
        return;
    };
    let setup = iptv_sync::DeviceSetup {
        profile: Some("[Interface]\nnot a profile".to_owned()),
        ..guide_setup()
    };
    let sent = send_setup("st-bad", number, SyncState::empty(), NOTHING, setup);
    step(app.wait_for_within("text:Invalid or unsupported VPN profile.", WAIT));
    assert!(app.screen().dialogs().is_empty(), "no question");
    let outcome = finished(&mut app, "the sender", &sent);
    assert!(outcome.is_err(), "the sender is told: {outcome:?}");
    assert_eq!(
        stored_guide(&home),
        [true, true, true],
        "the guide choices with it are not applied"
    );
}

/// A synthetic WireGuard profile, with its private key.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn wireguard() -> (String, String) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let private = STANDARD.encode([3; 32]);
    let raw = format!(
        "[Interface]\nPrivateKey={private}\nDNS=10.0.0.1\nAddress=10.0.0.2/32\n[Peer]\nPublicKey={}\nAllowedIPs=0.0.0.0/0\nEndpoint=192.0.2.1:51820",
        STANDARD.encode([4; 32])
    );
    (raw, private)
}

#[cfg(target_os = "linux")]
#[test]
fn a_received_vpn_profile_is_saved_sealed_after_continue_and_the_vpn_stays_off() {
    fn here() {}
    let Some((home, mut app, number)) = importing(
        std::any::type_name_of_val(&here),
        "st-vpn",
        &[("PATINA_TEST_VPN", "1")],
    ) else {
        return;
    };
    let mut store = Store::open(home.path().join("other-device.sqlite")).unwrap();
    add_linked(
        &mut store,
        "Study playlist",
        "https://synthetic.invalid/study.m3u",
    );
    let state = store.export_sync_state(SyncScope::ALL).unwrap();
    let (raw, private) = wireguard();
    let setup = iptv_sync::DeviceSetup {
        guide: None,
        profile: Some(raw),
    };
    let sent = send_setup("st-vpn", number, state, SyncScope::ALL, setup);
    let question = setup_question(&mut app);
    assert_eq!(
        question,
        "Playlists · 1\nSave this WireGuard profile on this device? The VPN will stay off.\n\
         Playlists may refresh before you turn on the VPN."
    );
    let path = crate::isolated::data_dir(home.path()).join("wireguard.v1");
    assert!(!path.exists(), "nothing stored before Continue");
    answer(&mut app, "Continue");
    step(app.wait_for_within("text:Profile saved. VPN is off.", WAIT));
    let outcome = finished(&mut app, "the sender", &sent);
    assert!(outcome.is_ok(), "{outcome:?}");
    let sealed = std::fs::read(&path).unwrap();
    assert!(
        !sealed
            .windows(private.len())
            .any(|w| w == private.as_bytes())
    );
    // The VPN is on exactly when this device keeps its marker
    // (`iptv_runtime::storage::VPN_ENABLED`).
    let marker = crate::isolated::data_dir(home.path()).join(iptv_runtime::storage::VPN_ENABLED);
    assert!(!marker.exists(), "the VPN stays off");
}

/// Waits until the toast says `words` (the bubble is the text itself; the
/// screen may say the same words elsewhere).
#[track_caller]
fn toast_says(app: &mut Headless, words: &str) {
    step(
        app.wait_until(&format!("the toast {words:?}"), WAIT, |screen| {
            screen.layout_nodes().iter().any(|n| {
                n.test_id.as_deref() == Some("toast-bubble")
                    && n.text.as_ref().is_some_and(|t| t.text.text == words)
            })
        }),
    );
}

/// The app sharing, with "Guide settings" chosen too: a code is asked for.
fn sharing_a_setup(here: &str, network: &str) -> Option<personalization::Fixture> {
    let mut fixture = share(here, network, "desktop")?;
    step(fixture.app.press("text:Guide settings"));
    step(
        fixture
            .app
            .wait_for("text:Scan the TV code or choose a nearby device."),
    );
    Some(fixture)
}

#[test]
fn a_pasted_text_that_is_no_code_while_sending_a_setup_says_so() {
    fn here() {}
    let Some(mut fixture) = sharing_a_setup(std::any::type_name_of_val(&here), "st-paste") else {
        return;
    };
    let app = &mut fixture.app;
    app.set_clipboard(Some("not a code".to_owned()));
    step(app.press("id:sync-paste-code"));
    toast_says(
        app,
        "That is not a Patina code. Copy it again on the other device.",
    );
}

#[test]
fn a_pasted_code_of_a_device_that_shares_says_to_choose_import_there() {
    fn here() {}
    let Some(mut fixture) = share(std::any::type_name_of_val(&here), "st-dir", "desktop") else {
        return;
    };
    let app = &mut fixture.app;
    // This device's own code is one for importing from it.
    step(app.press("id:sync-send-code"));
    step(app.wait_for("id:sync-send-code >> text:Copied"));
    step(app.press("text:Guide settings"));
    step(app.wait_for("text:Scan the TV code or choose a nearby device."));
    step(app.press("id:sync-paste-code"));
    toast_says(
        app,
        "On the other device, open Patina and choose Import from another device.",
    );
}

/// What a receiving device got: the library, the setup's guide choices
/// (favorites, recent, all channels) and its VPN profile.
type Received = (SyncState, Option<[bool; 3]>, Option<String>);

/// Another device ("Bedroom TV") importing; its code or number arrives on
/// `shown`, and what it received on the result.
fn receiver(
    network: Option<&'static str>,
    show_number: bool,
) -> (Receiver<String>, Receiver<Received>) {
    let (show, shown) = channel();
    let received = peer(async move || {
        let (events, _admitted) = tokio::sync::mpsc::unbounded_channel();
        let mode = TransportMode::LoopbackOnly;
        let session = ReceiveSession::start(mode, "Bedroom TV", events)
            .await
            .unwrap();
        let _announced = network.map(|tag| {
            let (device, port) = session.announcement().unwrap();
            Announcement::start(&NearbyNetwork::loopback(tag), &device, port).unwrap()
        });
        let code = if show_number {
            session.number().to_owned()
        } else {
            session.ticket().encode()
        };
        show.send(code).unwrap();
        let import = session.serve(Duration::from_secs(120), SyncCancel::new());
        let mut import = import.await.unwrap();
        let state = import.state.clone();
        let setup = import.setup.take();
        let guide = setup.as_ref().and_then(|setup| {
            setup
                .guide
                .as_ref()
                .map(|g| [g.favorites, g.recent, g.all_channels])
        });
        let profile = setup.as_ref().and_then(|setup| setup.profile.clone());
        import.finish(true).await;
        (state, guide, profile)
    });
    (shown, received)
}

#[test]
fn a_device_whose_code_is_pasted_gets_the_library_with_this_devices_guide_choices() {
    fn here() {}
    let Some(mut fixture) = sharing_a_setup(std::any::type_name_of_val(&here), "st-code") else {
        return;
    };
    let app = &mut fixture.app;
    let (shown, received) = receiver(None, false);
    let code = finished(app, "the TV's code", &shown);
    app.set_clipboard(Some(code));
    step(app.press("id:sync-paste-code"));
    step(app.wait_for_within("text:Bedroom TV has your library", WAIT));
    let (state, guide, profile) = finished(app, "the TV's import", &received);
    assert_study_library(&state);
    assert_eq!(
        guide,
        Some([true, true, true]),
        "this device's guide choices"
    );
    assert_eq!(profile, None, "no VPN profile was chosen");
}

#[test]
fn a_nearby_device_picked_by_its_number_gets_the_guide_choices_too() {
    fn here() {}
    let Some(mut fixture) = sharing_a_setup(std::any::type_name_of_val(&here), "st-near") else {
        return;
    };
    let app = &mut fixture.app;
    let (shown, received) = receiver(Some("st-near"), true);
    step(app.wait_for_within("id:sync-nearby-device >> text:Bedroom TV", WAIT));
    step(app.press("id:sync-nearby-device"));
    step(app.wait_for("text:Enter the number on Bedroom TV"));
    let number = finished(app, "the number on the TV", &shown);
    for digit in number.chars() {
        step(app.press_key(&digit.to_string()));
    }
    step(app.wait_for_within("text:Bedroom TV has your library", WAIT));
    let (state, guide, profile) = finished(app, "the TV's import", &received);
    assert_study_library(&state);
    assert_eq!(
        guide,
        Some([true, true, true]),
        "this device's guide choices"
    );
    assert_eq!(profile, None, "no VPN profile was chosen");
}

/// Sending a VPN profile: the user picks its file, and it goes, with its
/// credentials, only after the question that names the device.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_picked_vpn_profile_goes_with_its_credentials_once_the_question_naming_the_device_is_answered()
{
    use nsh_core::{ImageData, picker::PickedFile};
    fn here() {}
    let Some(mut fixture) = share(std::any::type_name_of_val(&here), "st-pro", "desktop") else {
        return;
    };
    let app = &mut fixture.app;
    let (raw, private) = wireguard();
    app.on_pick(move |_| {
        vec![PickedFile::new(
            "synthetic.conf",
            "text/plain",
            ImageData::new(raw.clone().into_bytes()),
        )]
    });
    app.answer_dialogs_myself();
    step(app.press("text:VPN profile"));
    step(app.wait_for("text:Scan the TV code or choose a nearby device."));
    let (shown, received) = receiver(None, false);
    let code = finished(app, "the TV's code", &shown);
    app.set_clipboard(Some(code));
    step(app.press("id:sync-paste-code"));
    let question = setup_question(app);
    assert_eq!(
        question,
        "Send this WireGuard profile and its credentials to Bedroom TV?"
    );
    answer(app, "Continue");
    step(app.wait_for_within("text:Bedroom TV has your library", WAIT));
    let (state, guide, profile) = finished(app, "the TV's import", &received);
    assert_study_library(&state);
    assert_eq!(guide, None, "the guide choices were not chosen");
    let profile = profile.expect("the profile went along");
    assert!(profile.contains(&private), "with its credentials");
}

/// A device that already holds a VPN profile, even one it cannot read, is not
/// asked to replace it: the setup is refused before any question.
#[cfg(target_os = "linux")]
#[test]
fn a_received_vpn_profile_is_refused_while_this_device_holds_one() {
    fn here() {}
    let Some((home, mut app, number)) = importing_with(
        std::any::type_name_of_val(&here),
        "st-has",
        &[("PATINA_TEST_VPN", "1")],
        |data| std::fs::write(data.join("wireguard.v1"), b"held").unwrap(),
    ) else {
        return;
    };
    let (raw, _) = wireguard();
    let setup = iptv_sync::DeviceSetup {
        profile: Some(raw),
        ..guide_setup()
    };
    let sent = send_setup("st-has", number, SyncState::empty(), NOTHING, setup);
    step(app.wait_for_within("text:Delete the existing VPN profile first.", WAIT));
    assert!(app.screen().dialogs().is_empty(), "no question");
    let outcome = finished(&mut app, "the sender", &sent);
    assert!(outcome.is_err(), "the sender is told: {outcome:?}");
    assert_eq!(stored_guide(&home), [true, true, true]);
    let path = crate::isolated::data_dir(home.path()).join("wireguard.v1");
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"held",
        "the held profile stays"
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_vpn_blocked_banner_link_draft_and_server_picker() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_TEST_VPN", "1")],
    ) else {
        return;
    };
    let mut fixture = personalization::launch_prepared(
        home,
        iptv_settings::Settings::default(),
        |path, _| {
            let root = path.parent().unwrap();
            std::fs::write(root.join("wireguard.v1"), b"unreadable").unwrap();
            std::fs::write(root.join("vpn-enabled.v1"), []).unwrap();
        },
        |_| {},
        |_| {},
    );
    let dir = fixture.path.parent().unwrap().to_path_buf();
    let profile_path = dir.join("wireguard.v1");
    let enabled_marker = dir.join(iptv_runtime::storage::VPN_ENABLED);
    let app = &mut fixture.app;

    // 1. Blocked banner renders in TSX with all 4 actions; Turn off VPN clears the marker.
    step(app.wait_for_within("id:tsx-settings >> id:vpn-blocked-banner", WAIT));
    for id in [
        "vpn-blocked-switch",
        "vpn-blocked-retry",
        "vpn-blocked-off",
        "vpn-blocked-settings",
    ] {
        step(app.wait_for_within(&format!("id:tsx-settings >> id:{id}"), WAIT));
    }
    step(app.press("id:tsx-settings >> id:vpn-blocked-off"));
    step(app.wait_for_gone("id:tsx-settings >> id:vpn-blocked-banner", WAIT));
    step(app.wait_outside("vpn-enabled marker removed", WAIT, || {
        !enabled_marker.exists()
    }));

    // 2. Open Settings -> VPN tab -> remove the unreadable profile.
    step(app.press("id:app-ui >> id:navigation-rail >> label:Settings"));
    step(app.wait_for_within("id:tsx-settings >> id:page-vpn", WAIT));
    step(app.press("id:tsx-settings >> id:page-vpn"));
    step(app.wait_for_within("id:tsx-settings >> id:active-page-vpn", WAIT));
    step(app.press("id:tsx-settings >> text:Remove profile"));
    step(app.wait_for_within("id:tsx-settings >> id:save", WAIT));
    step(app.press("id:tsx-settings >> id:save"));
    step(app.wait_for_within("id:tsx-settings >> id:row-vpn.enter_link", WAIT));
    step(app.wait_outside("unreadable profile removed", WAIT, || {
        !profile_path.exists()
    }));

    // 3. VPN link editor: invalid input preserves the mounted Input node and local draft
    //    across the error revision; leaving via Back unmounts it and reopens blank.
    step(app.press("id:tsx-settings >> id:row-vpn.enter_link"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-link-input", WAIT));
    let input_id_before = app
        .screen()
        .id("id:tsx-settings >> id:vpn-link-input")
        .unwrap();
    step(app.type_text(
        "id:tsx-settings >> id:vpn-link-input",
        "not-a-valid-vpn-link",
    ));
    step(app.press("id:tsx-settings >> id:vpn-link-submit"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-link-error", WAIT));
    let input_id_after = app
        .screen()
        .id("id:tsx-settings >> id:vpn-link-input")
        .unwrap();
    assert_eq!(
        input_id_before, input_id_after,
        "vpn-link Input node must stay mounted across same-draft error revisions"
    );

    // Leave via Back — mounted VpnLinkSheet must unmount and discard the draft.
    step(app.back());
    step(app.wait_for_within("id:tsx-settings >> id:row-vpn.enter_link", WAIT));

    // Reopen and verify backdrop dismiss works and the reopened editor starts blank
    // (typing a valid link later would fail if the prior invalid draft had survived).
    step(app.press("id:tsx-settings >> id:row-vpn.enter_link"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-link-input", WAIT));
    let input_id_after_back = app
        .screen()
        .id("id:tsx-settings >> id:vpn-link-input")
        .unwrap();
    assert_ne!(
        input_id_before, input_id_after_back,
        "reopening after Back must mount a fresh Input node"
    );
    step(app.type_text(
        "id:tsx-settings >> id:vpn-link-input",
        "draft-before-backdrop",
    ));
    step(app.press("id:tsx-settings >> id:vpn-link-backdrop"));
    step(app.wait_for_within("id:tsx-settings >> id:row-vpn.enter_link", WAIT));

    // Reopen blank after backdrop cancel, then import a valid synthetic VLESS link.
    step(app.press("id:tsx-settings >> id:row-vpn.enter_link"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-link-input", WAIT));

    // 4. Valid synthetic VLESS link -> server picker with role=option + backdrop cancel -> Save.
    let synthetic_uuid = "11111111-2222-3333-4444-555555555555";
    let synthetic_link = format!(
        "vless://{synthetic_uuid}@192.0.2.10:443?encryption=none&security=tls&sni=example.invalid#Synthetic-Node"
    );
    step(app.type_text("id:tsx-settings >> id:vpn-link-input", &synthetic_link));
    step(app.press("id:tsx-settings >> id:vpn-link-submit"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-server-picker", WAIT));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-server-0", WAIT));
    assert!(
        app.screen()
            .matches("id:tsx-settings >> id:vpn-server-picker >> role:option")
            .unwrap_or(false),
        "server picker rows must expose Option role like native editors"
    );
    // The single-server import starts on Save and turn on. Keyboard focus
    // must follow both moves independently of the selected server.
    step(app.press_key("left"));
    step(app.wait_for("id:tsx-settings >> id:active-vpn-save"));
    step(app.press_key("left"));
    step(app.wait_for("id:tsx-settings >> id:active-vpn-picker-cancel"));
    step(app.press("id:tsx-settings >> id:vpn-picker-backdrop"));
    step(app.wait_for_gone("id:tsx-settings >> id:vpn-server-picker", WAIT));
    assert!(
        !profile_path.exists(),
        "backdrop cancel must not save profile"
    );

    // Re-import and Save.
    step(app.press("id:tsx-settings >> id:row-vpn.enter_link"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-link-input", WAIT));
    step(app.type_text("id:tsx-settings >> id:vpn-link-input", &synthetic_link));
    step(app.press("id:tsx-settings >> id:vpn-link-submit"));
    step(app.wait_for_within("id:tsx-settings >> id:vpn-server-picker", WAIT));
    step(app.press("id:tsx-settings >> id:vpn-save"));
    step(app.wait_for_gone("id:tsx-settings >> id:vpn-server-picker", WAIT));
    step(app.wait_for_within("id:tsx-settings >> text:Remove profile", WAIT));
    step(app.wait_outside("sealed profile written", WAIT, || profile_path.exists()));
    let sealed = std::fs::read(&profile_path).unwrap();
    assert!(
        !sealed
            .windows(synthetic_uuid.len())
            .any(|w| w == synthetic_uuid.as_bytes()),
        "saved profile must remain sealed without plaintext credentials"
    );
}
