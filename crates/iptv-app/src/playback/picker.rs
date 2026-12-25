//! Playback's choices projected into a window's chooser.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use iptv_core::tracks::{Kind as Track, Tracks};
use iptv_presentation::chooser::Kind as ChooserKind;
use iptv_presentation::play_bar::Control;
use iptv_presentation::playback_picker::{TrackRow, track_labels, track_rows};
use iptv_presentation::player_options::{PictureSize, SLEEP_MINUTES};
use iptv_presentation::sound::{audio_delays, delay_label};
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::Owner;

use crate::kit::i18n::{language, picture_label, tr, trf};
use crate::stores::chooser::{
    ChooserStore, PresentedEntries, PresentedFeed, PresentedHooks, PresentedInput, PresentedRow,
};
use crate::stores::media::MediaStore;
use crate::stores::player::{PicturePickerPort, PlaybackFacts};
use crate::stores::shared::{SharedCommand, SharedStore};

use super::player::Stream;

#[derive(Clone, Copy)]
enum Kind {
    Track(Track),
    Sleep,
    Volume,
    AudioDelay,
    Picture,
    More,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Track(_) => "playback-tracks",
            Self::Sleep => "playback-sleep",
            Self::Volume => "playback-volume",
            Self::AudioDelay => "playback-delay",
            Self::Picture => "playback-picture",
            Self::More => "playback-more",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Track(Track::Video) => tr("Video"),
            Self::Track(Track::Audio) => tr("Audio"),
            Self::Track(Track::Text) => tr("Subtitles"),
            Self::Sleep => tr("Sleep timer"),
            Self::Volume => tr("Volume"),
            Self::AudioDelay => tr("Audio delay"),
            Self::Picture => tr("Picture size"),
            Self::More => tr("More options"),
        }
    }

    fn from_control(control: Control) -> Option<Self> {
        Some(match control {
            Control::Tracks => Self::Track(Track::Text),
            Control::Volume => Self::Volume,
            Control::Picture => Self::Picture,
            Control::More => Self::More,
            _ => return None,
        })
    }
}

/// Whether reopening this control would open the currently shown chooser.
pub(crate) fn is_for(control: Control, shown: Option<ChooserKind>) -> bool {
    Kind::from_control(control)
        .is_some_and(|kind| shown == Some(ChooserKind::Presented(kind.key())))
}

/// Handles from this window's playback and the shared picture preferences.
#[derive(Clone)]
pub(crate) struct Picker {
    // The shared picture preferences can outlive this window's picker.
    owner: Owner,
    stream: Stream,
    facts: PlaybackFacts,
    media: MediaStore,
    chooser: ChooserStore,
    shared: SharedStore,
    port: Rc<dyn PicturePickerPort>,
}

impl Picker {
    pub(crate) fn new(
        stream: Stream,
        facts: PlaybackFacts,
        media: MediaStore,
        chooser: ChooserStore,
        shared: SharedStore,
        port: Rc<dyn PicturePickerPort>,
    ) -> Self {
        Self {
            owner: Owner::current(),
            stream,
            facts,
            media,
            chooser,
            shared,
            port,
        }
    }

    fn picture_identity(&self) -> Option<String> {
        let key = self.facts.stream_key()?;
        self.port.channel_identity_json(&key)
    }

    fn entries(
        &self,
        kind: Kind,
        input: PresentedInput,
        previous: &RefCell<Option<Tracks>>,
    ) -> PresentedFeed {
        if let Kind::Track(track_kind) = kind {
            let stream = self.stream;
            let tracks = match input {
                PresentedInput::Open => stream.tracks.get_untracked(),
                PresentedInput::Refresh(_) => stream.tracks.get(),
            };
            if previous.borrow().as_ref() == Some(&tracks) {
                return PresentedFeed::Keep;
            }
            previous.replace(Some(tracks.clone()));
            let picker = self.clone();
            return PresentedFeed::Rows(track_entries(track_kind, tracks, move |row| match row {
                TrackRow::Opens(other) => picker.open_kind(Kind::Track(other)),
                TrackRow::Sets(value) if !value.is_empty() => {
                    super::media::choose(stream, track_kind, value)
                }
                TrackRow::Sets(_) => {}
            }));
        }
        if !matches!(input, PresentedInput::Open) {
            return PresentedFeed::Keep;
        }
        let media = self.media;
        let entries = match kind {
            Kind::Picture => {
                let shared: SharedStore = self.shared;
                let channel = self.picture_identity();
                let size = shared.picture_for_channel_untracked(channel.as_deref());
                let picker = self.clone();
                picture_entries(size, move |size| {
                    if !picker.owner.is_live() {
                        return;
                    }
                    let channel = picker.picture_identity();
                    match size {
                        Some(size) => {
                            shared.apply(SharedCommand::SetChannelPicture { channel, size })
                        }
                        None => shared.apply(SharedCommand::ApplyPictureToAll { channel }),
                    }
                })
            }
            Kind::Sleep => sleep_entries(media.sleep_minutes_untracked(), move |minutes| {
                media.set_sleep(minutes)
            }),
            Kind::Volume => volume_entries(
                move || media.audible_volume(),
                move |level| media.set_volume(level),
            ),
            Kind::AudioDelay => {
                delay_entries(media.delay_ms_untracked(), move |ms| media.set_delay_ms(ms))
            }
            Kind::Track(_) | Kind::More => return PresentedFeed::Keep,
        };
        PresentedFeed::Rows(entries)
    }

    fn open_kind(&self, kind: Kind) {
        let previous = RefCell::new(None);
        let picker = self.clone();
        self.chooser.open_presented(
            kind.key(),
            hooks(kind, move |input| picker.entries(kind, input, &previous)),
        );
    }

    pub(crate) fn open(&self, control: Control) {
        if let Some(kind) = Kind::from_control(control)
            && !matches!(kind, Kind::More)
        {
            self.open_kind(kind);
        }
    }

    pub(crate) fn open_panel(&self, control: iptv_presentation::panels::Control) {
        use iptv_presentation::panels::Control;
        let kind = match control {
            Control::Scaling => Kind::Picture,
            Control::SleepTimer => Kind::Sleep,
            Control::VideoTracks => Kind::Track(Track::Video),
            Control::AudioTracks => Kind::Track(Track::Audio),
            Control::Captions => Kind::Track(Track::Text),
            Control::AudioOffset => Kind::AudioDelay,
            _ => return,
        };
        self.open_kind(kind);
    }
}

type ActivateControl = dyn Fn(Control, Option<WindowRef>);

pub(crate) struct MoreHooks {
    pub(crate) overflow: Rc<dyn Fn(f32) -> Vec<Control>>,
    pub(crate) label: Rc<dyn Fn(Control) -> &'static str>,
    pub(crate) activate: Rc<ActivateControl>,
}

pub(crate) fn open_more(
    chooser: ChooserStore,
    controls: Vec<Control>,
    window: Option<WindowRef>,
    more: MoreHooks,
) {
    let initial = controls.clone();
    let previous = RefCell::new(controls);
    let feed = hooks(Kind::More, move |input| {
        let controls = match input {
            PresentedInput::Open => initial.clone(),
            PresentedInput::Refresh(width) => {
                let Some(width) = width.get() else {
                    return PresentedFeed::Keep;
                };
                let controls = (more.overflow)(width);
                if *previous.borrow() == controls {
                    return PresentedFeed::Keep;
                }
                previous.replace(controls.clone());
                controls
            }
        };
        if controls.is_empty() {
            return PresentedFeed::Close;
        }
        let window = window.clone();
        let label = Rc::clone(&more.label);
        let activate = Rc::clone(&more.activate);
        PresentedFeed::Rows(more_entries(
            controls,
            move |control| label(control),
            move |control| activate(control, window.clone()),
        ))
    });
    chooser.open_presented(Kind::More.key(), feed);
}

fn hooks(
    kind: Kind,
    entries: impl Fn(PresentedInput) -> PresentedFeed + 'static,
) -> PresentedHooks {
    PresentedHooks {
        entries: Rc::new(entries),
        initial_focus: Rc::new(|entries| entries.checked.unwrap_or(0)),
        title: Rc::new(move || kind.title()),
        pick: Rc::new(|token| token()),
    }
}

fn choice(
    key: String,
    label: impl Fn() -> String + 'static,
    token: impl Fn() + 'static,
) -> PresentedRow {
    PresentedRow {
        key,
        label: Rc::new(label),
        checked: None,
        is_action: false,
        touch_zap: false,
        token: Rc::new(token),
    }
}

fn track_entries(
    kind: Track,
    tracks: Tracks,
    pick: impl Fn(TrackRow) + Clone + 'static,
) -> PresentedEntries {
    let checked = tracks.selected_entry(kind);
    let rows = track_rows(&tracks, kind);
    let tracks = Rc::new(tracks);
    let mut occurrences = HashMap::new();
    let rows = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let key = match row {
                TrackRow::Sets(id) => {
                    let ordinal = occurrences.entry(id).or_insert(0);
                    let key = format!("track:{id}:{ordinal}");
                    *ordinal += 1;
                    key
                }
                TrackRow::Opens(kind) => format!("link:{kind:?}"),
            };
            let is_action = matches!(row, TrackRow::Opens(_));
            let pick = pick.clone();
            let tracks = Rc::clone(&tracks);
            let row = row.clone();
            let mut choice = choice(
                key,
                move || {
                    track_labels(&tracks, kind, language())
                        .into_iter()
                        .nth(index)
                        .unwrap_or_default()
                },
                move || pick(row.clone()),
            );
            choice.is_action = is_action;
            Rc::new(choice)
        })
        .collect();
    PresentedEntries {
        rows,
        checked: Some(checked),
    }
}

fn picture_entries(
    current: PictureSize,
    pick: impl Fn(Option<PictureSize>) + Clone + 'static,
) -> PresentedEntries {
    let checked = PictureSize::ALL
        .iter()
        .position(|size| *size == current)
        .unwrap_or(0);
    let rows = PictureSize::ALL
        .into_iter()
        .map(Some)
        .chain([None])
        .map(|size| {
            let pick = pick.clone();
            Rc::new(choice(
                size.map_or("all", PictureSize::key).to_owned(),
                move || {
                    size.map_or_else(|| tr("Use for all channels"), picture_label)
                        .to_owned()
                },
                move || pick(size),
            ))
        })
        .collect();
    PresentedEntries {
        rows,
        checked: Some(checked),
    }
}

fn sleep_entries(
    current: Option<u32>,
    pick: impl Fn(Option<u32>) + Clone + 'static,
) -> PresentedEntries {
    let checked = current
        .and_then(|minutes| SLEEP_MINUTES.iter().position(|option| *option == minutes))
        .map_or(0, |index| index + 1);
    let rows = [None]
        .into_iter()
        .chain(SLEEP_MINUTES.into_iter().map(Some))
        .map(|minutes| {
            let pick = pick.clone();
            Rc::new(choice(
                minutes.unwrap_or_default().to_string(),
                move || {
                    minutes.map_or_else(
                        || tr("Off").to_owned(),
                        |minutes| {
                            trf(
                                "{count, plural, one {# minute} other {# minutes}}",
                                &[("count", minutes.into())],
                            )
                        },
                    )
                },
                move || pick(minutes),
            ))
        })
        .collect();
    PresentedEntries {
        rows,
        checked: Some(checked),
    }
}

fn volume_entries(
    volume: impl Fn() -> u8 + Clone + 'static,
    pick: impl Fn(i32) + Clone + 'static,
) -> PresentedEntries {
    fn row(level: u8) -> usize {
        (usize::from(level) + 5) / 10
    }
    let checked = row(volume());
    let rows = (0..=10)
        .map(|index| {
            let volume = volume.clone();
            let pick = pick.clone();
            let level = index as i32 * 10;
            let mut choice = choice(
                index.to_string(),
                move || format!("{level}%"),
                move || pick(level),
            );
            choice.checked = Some(Rc::new(move || row(volume()) == index));
            Rc::new(choice)
        })
        .collect();
    PresentedEntries {
        rows,
        checked: Some(checked),
    }
}

fn delay_entries(current: i32, pick: impl Fn(i32) + Clone + 'static) -> PresentedEntries {
    let delays = audio_delays();
    let checked = delays
        .iter()
        .position(|ms| *ms >= current)
        .unwrap_or(delays.len() / 2);
    let rows = delays
        .into_iter()
        .map(|ms| {
            let pick = pick.clone();
            Rc::new(choice(
                ms.to_string(),
                move || delay_label(language(), ms),
                move || pick(ms),
            ))
        })
        .collect();
    PresentedEntries {
        rows,
        checked: Some(checked),
    }
}

fn more_entries(
    controls: Vec<Control>,
    label: impl Fn(Control) -> &'static str + Clone + 'static,
    pick: impl Fn(Control) + Clone + 'static,
) -> PresentedEntries {
    let rows = controls
        .into_iter()
        .map(|control| {
            let label = label.clone();
            let pick = pick.clone();
            let mut choice = choice(
                format!("{control:?}"),
                move || label(control).to_owned(),
                move || pick(control),
            );
            choice.is_action = true;
            choice.touch_zap = matches!(control, Control::PreviousChannel | Control::NextChannel);
            Rc::new(choice)
        })
        .collect();
    PresentedEntries {
        rows,
        checked: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use iptv_core::tracks::{AudioTrack, TextTrack};
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use crate::stores::{
        chooser::{ChooserStore, RowKey},
        fakes::{NoTasks, chooser as fake, picker::fixture},
        shared::SharedStore,
    };

    use super::*;

    fn store() -> ChooserStore {
        ChooserStore::new(fake::FakeChooserPort::default(), NoTasks, fake::hooks())
    }

    fn provide_chooser() -> (ChooserStore, SharedStore) {
        let chooser = store();
        let shared = SharedStore::new();
        crate::stores::window::FixtureStores::default()
            .with(chooser)
            .with(shared)
            .provide();
        (chooser, shared)
    }

    #[test]
    fn a_picker_kept_after_its_window_closes_ignores_open_requests() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, picker) = create_root(|| {
            let (chooser, shared) = provide_chooser();
            let (picker, _, _) = fixture(None, chooser, shared);
            picker
        });
        owner.dispose();

        picker.open(Control::Tracks);
    }

    #[test]
    fn retired_secondary_picture_tokens_leave_the_main_preferences_untouched() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (main, ()) = create_root(|| {
            let main = Owner::current();
            crate::root::player::build_player_store();
            let shared = SharedStore::new();
            let channel = Some("picture:retired-channel");
            let other = Some("picture:another-channel");
            shared.apply(SharedCommand::SetChannelPicture {
                channel: other.map(str::to_owned),
                size: PictureSize::Reduced,
            });
            let (secondary, (zoom, apply_to_all)) = create_root(|| {
                let (picker, _, stream) = fixture(Some((main, 1)), store(), shared);
                stream.key.set(Some("retired-channel".into()));
                let PresentedFeed::Rows(entries) =
                    picker.entries(Kind::Picture, PresentedInput::Open, &RefCell::new(None))
                else {
                    panic!("the live secondary picker must present picture choices");
                };
                let token = |key: &str| {
                    let row = entries.rows.iter().find(|row| row.key == key).unwrap();
                    Rc::clone(&row.token)
                };
                (token("zoom"), token("all"))
            });
            secondary.dispose();
            assert!(main.is_live());

            // Exercise the retained tokens directly, beyond the chooser's guard.
            zoom();
            assert_eq!(
                shared.picture_for_channel_untracked(channel),
                PictureSize::Normal,
                "retained picture token must not change the channel size"
            );
            apply_to_all();
            assert_eq!(
                shared.picture_for_channel_untracked(None),
                PictureSize::Normal
            );
            assert_eq!(
                shared.picture_for_channel_untracked(other),
                PictureSize::Reduced
            );
        });
        main.dispose();
    }

    #[test]
    fn picture_sleep_delay_and_volume_pass_the_chosen_value() {
        use iptv_presentation::panels::Control as Panel;

        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| {
            let (store, shared) = provide_chooser();
            let (picker, media, stream) = fixture(None, store, shared);
            stream.key.set(Some("generated-channel".into()));
            let channel = Some("picture:generated-channel");
            let other = Some("picture:another-channel");
            let zoom = PictureSize::ALL
                .iter()
                .position(|size| *size == PictureSize::Zoom)
                .unwrap();
            picker.open_panel(Panel::Scaling);
            assert_eq!(store.count(false), PictureSize::ALL.len() + 1);
            assert_eq!(
                store.row(zoom).unwrap().label,
                picture_label(PictureSize::Zoom)
            );
            store.pick(zoom);
            assert_eq!(
                shared.picture_for_channel_untracked(channel),
                PictureSize::Zoom
            );
            assert_eq!(
                shared.picture_for_channel_untracked(other),
                PictureSize::Normal
            );
            picker.open(Control::Picture);
            assert!(is_for(Control::Picture, store.open_kind()));
            assert_eq!(store.focus(false), Some(zoom));
            assert_eq!(
                store.row(PictureSize::ALL.len()).unwrap().label,
                "Use for all channels"
            );
            store.pick(PictureSize::ALL.len());
            assert_eq!(
                shared.picture_for_channel_untracked(other),
                PictureSize::Zoom
            );

            picker.open_panel(Panel::SleepTimer);
            assert_eq!(store.count(false), SLEEP_MINUTES.len() + 1);
            assert_eq!(store.row(0).unwrap().label, "Off");
            assert_eq!(store.row(2).unwrap().label, "30 minutes");
            store.pick(2);
            assert_eq!(media.sleep_minutes_untracked(), Some(30));
            picker.open_panel(Panel::SleepTimer);
            assert_eq!(store.focus(false), Some(2));
            store.pick(0);
            assert_eq!(media.sleep_minutes_untracked(), None);

            picker.open_panel(Panel::AudioOffset);
            let delays = audio_delays();
            let delay = delays.iter().position(|delay| *delay == 50).unwrap();
            assert_eq!(store.count(false), delays.len());
            assert_eq!(store.row(delay).unwrap().label, delay_label(language(), 50));
            store.pick(delay);
            assert_eq!(media.delay_ms_untracked(), 50);

            media.set_volume(50);
            picker.open(Control::More);
            assert!(!store.is_any_open());
            picker.open(Control::Volume);
            assert!(is_for(Control::Volume, store.open_kind()));
            assert_eq!(store.count(false), 11);
            assert_eq!(store.row(7).unwrap().label, "70%");
            assert_eq!(store.focus(false), Some(5));
            media.set_volume(80);
            assert!(store.row(8).unwrap().checked);
            assert_eq!(store.focus(false), Some(5));
            store.pick(7);
            assert_eq!(media.volume_level(), 70);
        });
        owner.dispose();
    }

    #[component]
    fn MoreWidthHarness() -> impl IntoElement {
        use crate::wiring::runtime_owner::{new_runtime, with_runtime};

        let owner = Owner::current();
        let directory = tempfile::tempdir().unwrap();
        let app = Rc::new(new_runtime(directory.path().to_owned()));
        cleanup(move || drop(directory));
        let store = store();
        let (player, _) = crate::root::player::build_player_store();
        crate::stores::window::FixtureStores::default()
            .with(store)
            .with(player)
            .with(SharedStore::new())
            .provide();
        crate::kit::viewport::provide(Size::new(px(1200.), px(800.)));
        let width = signal(None);
        store.bind_presented(width);
        let verified = signal(false);
        view()
            .child(
                view()
                    .label("Check More widths")
                    .w(px(220.))
                    .h(px(40.))
                    .on_press(move || {
                        with_runtime(app.clone(), || {
                            crate::root::play_bar::open_more_for_test(owner, vec![Control::Search]);
                            assert!(is_for(Control::More, store.open_kind()));
                            assert_eq!(store.row_keys(false), [RowKey::Presented("Search".into())]);
                            width.set(Some(0.));
                            assert!(store.count(false) > 1);
                            let before = store.presented_pick(0);
                            assert!(before.is_some());
                            width.set(Some(1.));
                            assert!(
                                before == store.presented_pick(0),
                                "unchanged overflow preserves tokens"
                            );
                            width.set(None);
                            assert!(
                                before == store.presented_pick(0),
                                "no width retains the rendered rows"
                            );
                            width.set(Some(5000.));
                            assert!(!store.is_any_open());
                            verified.set(true);
                        })
                    }),
            )
            .child(text(move || {
                if verified.get() {
                    "More widths verified"
                } else {
                    "Ready"
                }
            }))
    }

    #[test]
    fn more_keeps_rows_without_a_width_dedupes_overflow_and_closes_when_it_fits() {
        let mut app = crate::test_support::headless::Headless::start(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<MoreWidthHarness>()),
        )
        .unwrap();
        app.wait_for("text:Ready").unwrap();
        app.press("label:Check More widths").unwrap();
        app.wait_for("text:More widths verified").unwrap();
    }

    #[test]
    fn more_tracks_its_label_and_keeps_the_focused_control_when_rows_move() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, (store, recording, controls, chosen)) = create_root(|| {
            let recording = signal(false);
            let controls = signal(vec![Control::Record, Control::Multiview]);
            let chosen = signal(None);
            let store = store();
            store.bind_presented(signal(Some(100.0)));
            (store, recording, controls, chosen)
        });
        store.open_presented(
            Kind::More.key(),
            hooks(Kind::More, move |_| {
                PresentedFeed::Rows(more_entries(
                    controls.get(),
                    move |control| match control {
                        Control::Record if recording.get() => "Stop recording",
                        Control::Record => "Start recording",
                        Control::Multiview => "Multiview",
                        _ => unreachable!("unexpected control {control:?}"),
                    },
                    move |control| chosen.set(Some(control)),
                ))
            }),
        );
        let label = owner.run(|| computed(move || store.row(0).map(|row| row.label)));
        assert_eq!(label.get().as_deref(), Some("Start recording"));
        recording.set(true);
        assert_eq!(label.get().as_deref(), Some("Stop recording"));
        assert_eq!(store.focus(false), Some(0));
        controls.set(vec![Control::Multiview, Control::Record]);
        assert_eq!(store.row_keys(false)[1], RowKey::Presented("Record".into()));
        assert_eq!(store.focus(false), Some(1));
        store.pick_focused();
        assert_eq!(chosen.get_untracked(), Some(Control::Record));
        owner.dispose();
    }

    #[test]
    fn more_channel_rows_use_zap_touch_before_dispatch() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, (store, observed)) = create_root(|| {
            let events = signal(Vec::new());
            let mut chooser_hooks = fake::hooks();
            chooser_hooks.touch_zap = Rc::new(move || events.update(|xs| xs.push("zap touch")));
            let store = ChooserStore::new(fake::FakeChooserPort::default(), NoTasks, chooser_hooks);
            store.open_presented(
                Kind::More.key(),
                hooks(Kind::More, move |_| {
                    PresentedFeed::Rows(more_entries(
                        vec![Control::NextChannel],
                        |_| "Next",
                        move |control| {
                            assert_eq!(control, Control::NextChannel);
                            events.update(|xs| xs.push("next channel"));
                        },
                    ))
                }),
            );
            let observed = Rc::new(RefCell::new(Vec::new()));
            effect({
                let observed = Rc::clone(&observed);
                move || {
                    observed
                        .borrow_mut()
                        .push((store.is_any_open(), events.get()))
                }
            });
            (store, observed)
        });
        observed.borrow_mut().clear();
        store.press_row(0, store.presented_pick(0), || {
            panic!("channel rows use zap touch")
        });
        assert_eq!(
            *observed.borrow(),
            [
                (true, vec!["zap touch"]),
                (false, vec!["zap touch", "next channel"]),
            ]
        );
        owner.dispose();
    }

    #[test]
    fn tracks_dispatch_the_presented_token_and_rematch_focus_on_player_update() {
        use iptv_presentation::panels::Control as Panel;

        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, (store, picker, stream, initial, reordered)) = create_root(|| {
            let initial = Tracks {
                audio: vec![audio("a", "First"), audio("b", "Second")],
                selected_audio: Some("a".to_owned()),
                ..Tracks::default()
            };
            let mut reordered = initial.clone();
            reordered.audio.swap(0, 1);
            let (store, shared) = provide_chooser();
            let (picker, _, stream) = fixture(None, store, shared);
            stream.tracks.set(initial.clone());
            store.bind_presented(signal(None));
            (store, picker, stream, initial, reordered)
        });
        let open = || picker.open_panel(Panel::AudioTracks);

        open();
        store.move_focus(1);
        assert!(store.row(1).unwrap().label.contains("Second"));
        let rendered = store.presented_pick(1);
        stream.tracks.set(reordered.clone());
        assert_eq!(store.focus(false), Some(0));
        assert!(store.row(0).unwrap().label.contains("Second"));
        assert!(store.row(1).unwrap().checked);
        store.press_row(1, rendered, || {});
        assert_eq!(stream.choice.get_untracked().audio, "b");

        stream.tracks.set(initial.clone());
        open();
        stream.choice.update(|choice| choice.audio.clear());
        store.press_row(1, store.presented_pick(1), || {
            stream.tracks.set(reordered.clone())
        });
        assert_eq!(stream.choice.get_untracked().audio, "b");

        stream.tracks.set(initial);
        open();
        store.move_focus(1);
        stream.tracks.set(reordered);
        stream.choice.update(|choice| choice.audio.clear());
        store.pick_focused();
        assert_eq!(stream.choice.get_untracked().audio, "b");

        open();
        let retired = store.presented_pick(0);
        store.close();
        open();
        stream.choice.update(|choice| choice.audio.clear());
        let touched = std::cell::Cell::new(false);
        store.press_row(0, retired, || touched.set(true));
        assert!(touched.get());
        assert_eq!(stream.choice.get_untracked().audio, "");
        assert!(store.is_any_open());
        owner.dispose();
    }

    fn audio(id: &str, label: &str) -> AudioTrack {
        AudioTrack {
            id: id.into(),
            label: label.into(),
            ..AudioTrack::default()
        }
    }

    #[test]
    fn duplicate_and_empty_track_ids_keep_one_key_per_row() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| {
            let (store, shared) = provide_chooser();
            let (picker, _, stream) = fixture(None, store, shared);
            stream.tracks.set(Tracks {
                audio: vec![
                    audio("repeat", "First"),
                    audio("", "Anonymous one"),
                    audio("repeat", "Second"),
                    audio("", "Anonymous two"),
                ],
                ..Tracks::default()
            });
            picker.open(Control::Tracks);
            assert_eq!(store.count(false), 2);
            assert!(store.row(1).unwrap().is_action);
            store.pick(1);
            assert_eq!(store.heading(), "Audio");
            let keys = store.row_keys(false);
            assert_eq!(keys.len(), 4);
            assert_eq!(keys.iter().collect::<HashSet<_>>().len(), 4);
            assert!(store.row(2).unwrap().label.contains("Second"));
            assert!(store.row(3).unwrap().label.contains("Anonymous two"));
        });
        owner.dispose();
    }

    #[test]
    fn ordinary_touch_precedes_the_close_and_pick_batch_even_without_a_cached_token() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, (store, media, touches, observed)) = create_root(|| {
            let (store, shared) = provide_chooser();
            let (picker, media, _) = fixture(None, store, shared);
            media.set_volume(50);
            picker.open(Control::Volume);
            let touches = signal(0);
            let observed = Rc::new(RefCell::new(Vec::new()));
            effect({
                let observed = Rc::clone(&observed);
                move || {
                    observed.borrow_mut().push((
                        touches.get(),
                        store.is_any_open(),
                        media.volume_level(),
                    ))
                }
            });
            (store, media, touches, observed)
        });
        observed.borrow_mut().clear();
        store.press_row(7, None, || touches.set(1));
        assert_eq!(*observed.borrow(), [(1, true, 50), (1, false, 70)]);
        assert_eq!(media.volume_level(), 70);
        owner.dispose();
    }

    #[test]
    fn every_chooser_and_picture_size_has_its_own_name() {
        let kinds = [
            Kind::Picture,
            Kind::More,
            Kind::Volume,
            Kind::Sleep,
            Kind::Track(Track::Video),
            Kind::Track(Track::Audio),
            Kind::Track(Track::Text),
            Kind::AudioDelay,
        ];
        let titles = kinds
            .iter()
            .map(|kind| kind.title())
            .chain(
                [
                    ChooserKind::History,
                    ChooserKind::Leave,
                    ChooserKind::RemoveMissing,
                    ChooserKind::ClearRecent,
                ]
                .map(crate::stores::chooser::title),
            )
            .collect::<BTreeSet<_>>();
        assert_eq!(titles.len(), kinds.len() + 4);
        assert_eq!(Kind::Track(Track::Text).title(), "Subtitles");
        let sizes: BTreeSet<_> = PictureSize::ALL.iter().map(|p| picture_label(*p)).collect();
        assert_eq!(sizes.len(), PictureSize::ALL.len());
    }

    #[test]
    fn live_track_changes_and_locale_switches_keep_open_labels_and_values_aligned() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, (store, stream)) = create_root(|| {
            let (store, shared) = provide_chooser();
            let (picker, _, stream) = fixture(None, store, shared);
            stream.tracks.set(Tracks {
                text: vec![TextTrack {
                    id: "original-text-track".into(),
                    language: "eng".into(),
                    ..TextTrack::default()
                }],
                selected_text: Some("original-text-track".into()),
                ..Tracks::default()
            });
            picker.open(Control::Tracks);
            assert!(is_for(Control::Tracks, store.open_kind()));
            (store, stream)
        });
        // With the layer absent, the open chooser still owns its snapshot.
        stream.tracks.set(Tracks {
            text: vec![TextTrack {
                id: "late-text-track".into(),
                label: "Late synthetic subtitles".into(),
                ..TextTrack::default()
            }],
            selected_text: Some("late-text-track".into()),
            ..Tracks::default()
        });
        for tag in ["es", "ja"] {
            crate::kit::i18n::in_language(tag, || {
                let language = iptv_presentation::i18n::resolve(tag, None);
                assert_eq!(store.count(false), 2);
                let row = store.row(1).unwrap();
                assert_eq!(
                    row.label,
                    iptv_presentation::tracks::language_name_in("eng", language).unwrap()
                );
                assert!(row.checked);
            });
        }
        store.pick_focused();
        assert_eq!(stream.choice.get_untracked().text, "original-text-track");
        owner.dispose();
    }
}
