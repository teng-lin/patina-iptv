//! Mounts real page views with synthetic in-memory data and no application root.

use std::{cell::RefCell, io, rc::Rc, sync::Arc};

use iptv_core::vod::Kind;
use iptv_epg::{FeedId, MatchKind};
use iptv_library::{Choice, Current, GuideChannel, SourceId};
use iptv_presentation::{settings::screen::RowId, vod::SourceVod};
use iptv_runtime::data::assign::Applied;
use iptv_settings::Settings;
use nsh_core::{element::Root, prelude::*};

use crate::{
    Input,
    host::qr_scan::QrScanResult,
    kit::{
        facts::{InputFacts, Kit, ThemeFacts, TouchHook},
        toast::{self, Placement},
    },
    library_ui::{device_sync as device_sync_view, guide_assign_view},
    screens::{settings_view, vod_view},
    shell::ports::{LiveKeyboardPort, LiveNoticePort},
    stores::{
        device_sync::{
            DeviceSyncPort, DeviceSyncStore, PairedPeer, SyncCapabilities, SyncPhase, SyncScope,
            SyncStatus,
        },
        fakes::{guide_assign::FakePort, settings, vod},
        guide_assign::{GuideAssignStore, LoadedGuideData},
        ports::{BoxFuture, TaskPort},
        settings_screen::SettingsStore,
        vod::{VodHooks, VodStore},
    },
    theme::Theme,
    wiring::settings::FixtureSettings,
};

#[derive(Clone, Copy)]
enum State {
    VodEmpty,
    VodLoaded,
    VodError,
    GuideMatched,
    GuideNoData,
    GuideFiltered,
    SettingsGeneral,
    SettingsFontSize,
    SettingsClearHistory,
    SyncStart,
    SyncCode,
}

/// Every page state by name, in the order [`page_state_names`] lists them.
const STATES: [(&str, State); 11] = [
    ("vod-empty", State::VodEmpty),
    ("vod-loaded", State::VodLoaded),
    ("vod-error", State::VodError),
    ("guide-assign-matched", State::GuideMatched),
    ("guide-assign-no-data", State::GuideNoData),
    ("guide-assign-filtered", State::GuideFiltered),
    ("settings-general", State::SettingsGeneral),
    ("settings-font-size", State::SettingsFontSize),
    ("settings-clear-history", State::SettingsClearHistory),
    ("sync-start", State::SyncStart),
    ("sync-code", State::SyncCode),
];

impl State {
    fn named(name: &str) -> Option<Self> {
        STATES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|&(_, state)| state)
    }
}

/// The names [`mount_page_state`] accepts.
pub fn page_state_names() -> impl Iterator<Item = &'static str> {
    STATES.iter().map(|&(name, _)| name)
}

/// Mount a real page with synthetic data and isolated in-memory ports.
///
/// [`page_state_names`] lists the supported states. An unknown state
/// returns an invalid-input error.
pub fn mount_page_state(name: &str) -> io::Result<Root> {
    if State::named(name).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unknown page state {name:?}"),
        ));
    }
    let name = name.to_owned();
    Ok(Root::new::<PageFixture>(move || PageFixtureProps {
        name: name.clone(),
    }))
}

#[derive(Clone, Copy)]
struct FixtureTasks(Owner);

impl TaskPort for FixtureTasks {
    fn spawn(&self, task: BoxFuture<()>) {
        self.0.run(|| drop(spawn(task)));
    }
}

#[derive(Clone, PartialEq, Props)]
struct PageFixtureProps {
    name: String,
}

#[component]
fn PageFixture(props: PageFixtureProps) -> impl IntoElement {
    let state = State::named(&props.name).expect("mount_page_state validates the fixture name");
    crate::kit::fonts::register();
    let settings = signal(Arc::new(Settings::new()));
    provide_context(FixtureSettings(settings));
    let theme = Theme::default();
    // This mount drives actions directly through the views. Only the TV
    // layout fixtures need the focus treatment of the shell’s key mode.
    let input = if idiom() == nsh_core::platform::Idiom::Tv {
        Input::Keys
    } else {
        Input::Pointer
    };
    let kit = Kit::new(
        ThemeFacts::new(signal(theme)),
        InputFacts::new(signal(input)),
    );
    let touch = TouchHook::new(|| {});
    let tasks = FixtureTasks(Owner::current());
    // A Rust root has no window of its own: without this one the page
    // renders into NSH's hidden host and the desktops show nothing.
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            let page = match state {
                State::VodEmpty | State::VodLoaded | State::VodError => {
                    mount_vod(state, tasks, kit, touch).into_element()
                }
                State::GuideMatched | State::GuideNoData | State::GuideFiltered => {
                    mount_guide(state, kit, touch).into_element()
                }
                State::SettingsGeneral | State::SettingsFontSize | State::SettingsClearHistory => {
                    mount_settings(state, settings, tasks, kit, touch).into_element()
                }
                State::SyncStart | State::SyncCode => {
                    mount_sync(state, tasks, kit, touch).into_element()
                }
            };
            view()
                .flex_1()
                .bg(rgb(theme.background.window))
                .child(page)
                .child(toast::layer(|| Placement::Bottom))
        })
}

fn mount_vod(state: State, tasks: FixtureTasks, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let has_titles = !matches!(state, State::VodEmpty);
    let cards = if has_titles {
        let mut card = vod::card("Aurora");
        card.poster = None;
        card.plot = Some("A synthetic film for trying the title details view.".into());
        vec![card]
    } else {
        Vec::new()
    };
    let port = vod::FakeVodPort(Rc::new(RefCell::new(vod::FakeVodState {
        cards,
        fail_next_catalog: matches!(state, State::VodError),
        ..Default::default()
    })));
    let store = VodStore::new(
        port,
        tasks,
        VodHooks {
            source_vods: Rc::new(move |_| {
                vec![SourceVod {
                    source: 1,
                    eligible: true,
                    imports_enabled: true,
                    has_titles,
                    ..Default::default()
                }]
            }),
            ..Default::default()
        },
    );
    store.open(Kind::Movie);
    vod_view::layer(store, kit, touch, || false)
}

fn mount_guide(state: State, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let port = Rc::new(FakePort::default());
    port.push_channel(SourceId(1), "pilot", "Pilot Channel");
    let feed = FeedId(1);
    let matched = matches!(state, State::GuideMatched);
    let current = if matched {
        Current {
            choice: None,
            bound: Some((feed, "pilot".into(), MatchKind::TvgId)),
        }
    } else {
        Current {
            choice: Some(Choice::NoGuide),
            bound: None,
        }
    };
    let guide_channel = |id: &str, name: &str, assigned| GuideChannel {
        feed,
        epg_channel: id.into(),
        name: Some(name.into()),
        assigned,
    };
    assert!(
        port.push_load()
            .send(LoadedGuideData {
                channels: vec![
                    guide_channel("pilot", "Pilot Channel HD", matched),
                    guide_channel("spare", "Spare Channel", false),
                ],
                feeds: vec![(feed, "Pilot Guide".into())],
                current,
            })
            .is_ok()
    );
    port.answer_choices(Applied::Now);
    let store = GuideAssignStore::new(
        Rc::clone(&port),
        Rc::clone(&port),
        LiveNoticePort,
        LiveKeyboardPort,
    );
    store.open(0);
    port.poll_tasks();
    if matches!(state, State::GuideFiltered) {
        store.set_query("Spare");
    }
    guide_assign_view::layer(store, kit, touch, || false)
}

fn mount_settings(
    state: State,
    values: Signal<Arc<Settings>>,
    tasks: FixtureTasks,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    let store = SettingsStore::new(
        settings::FakeSettingsPort::new(values),
        tasks,
        LiveNoticePort,
        LiveKeyboardPort,
        settings::hooks(),
    );
    store.open();
    match state {
        State::SettingsFontSize => {
            let appearance = store
                .shown_pages()
                .iter()
                .position(|page| *page == "appearance")
                .expect("the fixture offers Appearance");
            store.tap_page(appearance);
            store.tap_row(RowId::Key("appearance.font_size"));
        }
        State::SettingsClearHistory => store.tap_row(RowId::Key("history.clear")),
        _ => {}
    }
    settings_view::layer(store, kit, touch, || false)
}

/// A device with two paired peers; `sync-code` is already sharing its code.
struct FixtureSyncPort {
    status: SyncStatus,
    tasks: FixtureTasks,
}

impl DeviceSyncPort for FixtureSyncPort {
    fn current_status(&self) -> SyncStatus {
        self.status.clone()
    }
    fn load_peers(&self) {}
    fn set_scope(&self, _scope: SyncScope) {}
    fn start_host(&self, _device_name: String) {}
    fn connect_ticket(&self, _ticket: String, _device_name: String) {}
    fn sync_peer(&self, _endpoint_id: String, _device_name: String) {}
    fn remove_peer(&self, _endpoint_id: String) {}
    fn cancel(&self) {}
    fn copy_clipboard(&self, _text: String) -> BoxFuture<bool> {
        Box::pin(async { true })
    }
    fn read_clipboard(&self) -> BoxFuture<String> {
        Box::pin(async { String::new() })
    }
    fn is_tv(&self) -> bool {
        idiom() == nsh_core::platform::Idiom::Tv
    }
    fn capabilities(&self) -> BoxFuture<SyncCapabilities> {
        Box::pin(async {
            SyncCapabilities {
                can_scan_qr: false,
                can_share: false,
            }
        })
    }
    fn share_code(&self, _text: String) -> BoxFuture<bool> {
        Box::pin(async { false })
    }
    fn scan_qr_code(&self) -> BoxFuture<QrScanResult> {
        Box::pin(async { QrScanResult::Canceled })
    }
    fn spawn(&self, task: BoxFuture<()>) {
        self.tasks.spawn(task);
    }
}

fn mount_sync(state: State, tasks: FixtureTasks, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let peer = |id: &str, name: &str, synced| PairedPeer {
        endpoint_id: id.into(),
        device_name: name.into(),
        relay_url: None,
        last_synced_at: synced,
    };
    let phase = if matches!(state, State::SyncCode) {
        SyncPhase::Hosting {
            ticket: "patina-sync-synthetic-0123456789abcdefghijklmnopqrstuvwxyz".into(),
            device_name: "Synthetic desk".into(),
        }
    } else {
        SyncPhase::Idle
    };
    let store = DeviceSyncStore::new(Rc::new(FixtureSyncPort {
        status: SyncStatus {
            phase,
            peers: vec![
                peer("synthetic-peer-one", "Living room TV", Some(1_700_000_000)),
                peer("synthetic-peer-two", "Synthetic tablet", None),
            ],
            scope: SyncScope::default(),
        },
        tasks,
    }));
    store.open();
    device_sync_view::layer(store, kit, touch, || false)
}
