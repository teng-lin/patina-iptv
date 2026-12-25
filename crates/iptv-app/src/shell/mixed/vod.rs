//! NSH transport for the VOD detail header/info and ordinary detail buttons
//! in the opt-in `mixed-screens` surface.
//!
//! One renderer per supported surface, one mount lease per opening. Commands are
//! resolved against their semantic action token within the mounted session
//! and re-checked against the current store target before dispatch.

use crate::kit::facts::TouchHook;
use crate::screens::vod_view::model::{Model, Projection, VodFrame};
pub(crate) use crate::screens::vod_view::{BrowseModel, BrowseProjection, VodBrowseFrame};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct VodCommand {
    pub surface: u32,
    pub mount: u32,
    pub action: u32,
}

#[derive(JsObject)]
pub struct VodBrowseCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

use super::session::{InputSource, Panel, Sessions, Stamp};

impl Panel for Model {
    type Projection = Projection;
    type Frame = VodFrame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        VodFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<VodFrame> {
    Sessions::bind(surface, model.with_touch(touch), None);
    Sessions::<Model>::frame(surface as u32)
}

fn dispatch(command: VodCommand) -> bool {
    let (mount, version) = Sessions::<Model>::frame(command.surface)
        .with_untracked(|frame| (frame.mount, frame.version));
    if mount == 0 || mount != command.mount || command.action == 0 {
        return false;
    }
    Sessions::<Model>::send(
        Stamp {
            surface: command.surface,
            mount,
            version,
        },
        |p| p.resolve(command.action),
    )
}

#[module]
pub struct VodPilot;

#[module]
impl VodPilot {
    pub fn send(command: VodCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

impl Panel for BrowseModel {
    type Projection = BrowseProjection;
    type Frame = VodBrowseFrame;

    fn visible(self) -> bool {
        BrowseModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        BrowseModel::project(self)
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        BrowseModel::frame(p, stamp.surface, stamp.mount, stamp.version)
    }

    fn paint(self, frame: &mut Self::Frame) {
        BrowseModel::paint(self, frame);
    }
}

pub(crate) fn bind_browse(
    surface: usize,
    model: BrowseModel,
    touch: TouchHook,
) -> Memo<VodBrowseFrame> {
    Sessions::bind(surface, model.with_touch(touch), None);
    let browse = Sessions::<BrowseModel>::frame(surface as u32);
    Sessions::bind(surface, Titles(model, browse), None);
    let titles = Sessions::<Titles>::frame(surface as u32);
    computed(move || {
        let mut f = browse.get();
        if let Some((stamp, _)) = titles.get().filter(|(_, mount)| *mount == f.mount) {
            f.grid.version = stamp.version;
        }
        f
    })
}

// As the guide's rows: a page asks for the titles it shows, `TITLES_FROM` and
// the place of the first. That selects and plays nothing, so its stamp holds
// while the page stays. Commands on the titles keep the page's own stamps.
const TITLES_FROM: u32 = 2_147_483_648;

#[derive(Clone, Copy)]
struct Titles(BrowseModel, Memo<VodBrowseFrame>);

impl Panel for Titles {
    type Projection = u32;
    type Frame = Option<(Stamp, u32)>;

    fn visible(self) -> bool {
        self.1.with(|f| f.mount != 0 && f.grid.columns != 0)
    }

    fn project(self) -> Self::Projection {
        self.1.with(|f| f.mount)
    }

    fn frame(&mount: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some((stamp, mount))
    }
}

fn show_titles(command: VodBrowseCommand, first: u32) -> bool {
    let Some((stamp, mount)) = Sessions::<Titles>::frame(command.surface).get_untracked() else {
        return false;
    };
    if command.mount != mount || command.version != stamp.version {
        return false;
    }
    // Not a press: scrolling must not hide the keys' highlight.
    Sessions::<Titles>::dispatch(stamp, InputSource::Submit, |_| {
        Some(move |titles: Titles| {
            titles.0.show_titles(first as usize);
            true
        })
    })
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct NativeVodPosterProps {
    pub surface: Prop<u32>,
    pub mount: Prop<u32>,
    /// The title's place in the list, and the name its frame gave its poster.
    pub place: Prop<u32>,
    pub poster: Prop<u32>,
}

/// A title's poster. The page never learns its address.
#[component]
pub fn NativeVodPoster(props: NativeVodPosterProps) -> impl IntoElement {
    let source = crate::kit::content_image::vod_source(move || {
        let surface = props.surface.get();
        let (place, name) = (props.place.get() as usize, props.poster.get());
        if Sessions::<BrowseModel>::frame(surface).with(|f| f.mount) != props.mount.get() {
            return None;
        }
        Sessions::<BrowseModel>::inspect(surface as usize, |p| p.poster(place, name)).flatten()
    });
    image(source)
        .w_full()
        .h_full()
        .object_fit(ResizeMode::Cover)
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
}

fn dispatch_browse(command: VodBrowseCommand) -> bool {
    if command.mount == 0 || command.version == 0 || command.action == 0 {
        return false;
    }
    if let Some(first) = command.action.checked_sub(TITLES_FROM) {
        return show_titles(command, first);
    }
    Sessions::<BrowseModel>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |p| p.resolve(command.action),
    )
}

#[module]
pub struct VodBrowsePilot;

#[module]
impl VodBrowsePilot {
    pub fn send(command: VodBrowseCommand, _cx: &mut ModuleCx) {
        dispatch_browse(command);
    }
}

#[cfg(test)]
mod tests {
    use iptv_presentation::vod::Control;
    use nsh_core::element::Runtime;

    use super::{Model, Sessions, VodCommand, VodFrame, bind, dispatch};
    use crate::screens::vod_view::model::{VodHarness, sample_movie, sample_series};

    fn current_frame(surface: usize) -> VodFrame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn reactive_detail_updates_hide_sensitive_fields_and_clear_on_back_or_close() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let movie = sample_movie(
            "m-1",
            "Harbor Lights",
            "A lighthouse keeper tracks a storm.",
        );
        let series = sample_series("s-1", "Northern Line", "Winter railway anthology.");
        let series_key = series.key.clone();

        let harness = VodHarness::open(vec![movie, series], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let f1 = current_frame(0);
        assert!(f1.visible);
        assert_eq!(f1.surface, 0);
        assert_eq!(f1.title, "Harbor Lights");
        assert!(
            f1.metadata.contains("8.4"),
            "rating in metadata: {}",
            f1.metadata
        );
        assert!(
            f1.metadata.contains("2025"),
            "year in metadata: {}",
            f1.metadata
        );
        assert!(
            f1.metadata.contains("115 min"),
            "duration in metadata: {}",
            f1.metadata
        );
        assert!(
            f1.metadata.contains("Synthetic"),
            "source in metadata: {}",
            f1.metadata
        );
        assert_eq!(f1.plot, "A lighthouse keeper tracks a storm.");
        assert!(!f1.is_series);
        let action_ids: Vec<&str> = f1.actions.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            action_ids,
            vec!["vod-action-play", "vod-action-restart", "vod-action-block"]
        );
        assert!(
            !f1.title.contains("secret.example.invalid")
                && !f1.metadata.contains("secret.example.invalid")
                && !f1.plot.contains("secret.example.invalid")
                && !f1.metadata.contains("token="),
            "provider URLs and tokens must never enter VodFrame"
        );

        // Selecting a different title updates the mounted frame with a higher version.
        harness.select_card(series_key);
        let f2 = current_frame(0);
        assert!(f2.visible);
        assert_eq!(f2.mount, f1.mount);
        assert!(f2.version > f1.version);
        assert_eq!(f2.title, "Northern Line");
        assert!(
            f2.metadata.contains("9.1"),
            "series rating: {}",
            f2.metadata
        );
        assert!(f2.metadata.contains("2023"), "series year: {}", f2.metadata);
        assert_eq!(f2.plot, "Winter railway anthology.");
        assert!(f2.is_series);
        assert_eq!(touches.get(), 0);

        // Leaving details hides the detail header projection without touching other surfaces.
        harness.back();
        let f3 = current_frame(0);
        assert!(!f3.visible);
        assert!(f3.title.is_empty());
        assert!(f3.actions.is_empty());

        // Out-of-range surface returns an empty invisible frame.
        let out_of_range = current_frame(crate::playback::player::SURFACES + 1);
        assert!(!out_of_range.visible);
        assert!(out_of_range.title.is_empty());

        harness.close();
        harness.dispose();
    }

    #[test]
    fn detail_actions_route_through_store_preserve_focus_and_reject_stale_item_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = sample_movie("m-alpha", "Alpha Dawn", "First plot.");
        let second = sample_movie("m-beta", "Beta Dusk", "Second plot.");
        let first_key = first.key.clone();
        let second_key = second.key.clone();

        let harness = VodHarness::open_with_trailer(
            vec![first, second],
            Some(0),
            Some("https://example.invalid/trailer".into()),
        );
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        let f1 = current_frame(0);
        let trailer_btn = f1
            .actions
            .iter()
            .find(|a| a.id == "vod-action-trailer")
            .expect("trailer offered when details provide trailer");
        assert!(
            f1.actions.iter().any(|a| a.id == "vod-action-restart"),
            "restart offered"
        );
        let block_btn = f1
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .expect("block offered");

        let delayed = harness.model.project().resolve(block_btn.action).unwrap();

        // Pressing Trailer updates control focus and opens trailer via Rust store.
        assert!(dispatch(VodCommand {
            surface: f1.surface,
            mount: f1.mount,

            action: trailer_btn.action,
        }));
        assert_eq!(touches.get(), 1);
        assert_eq!(
            harness.state.borrow().opened_trailers,
            vec!["https://example.invalid/trailer"]
        );
        let f_after_trailer = current_frame(0);
        assert!(
            f_after_trailer
                .actions
                .iter()
                .find(|a| a.id == "vod-action-trailer")
                .is_some_and(|a| a.selected),
            "Trailer action must preserve control focus state"
        );

        // Pressing Play from beginning dispatches play(true) on the current item.
        let restart_after = f_after_trailer
            .actions
            .iter()
            .find(|a| a.id == "vod-action-restart")
            .unwrap()
            .action;
        assert!(dispatch(VodCommand {
            surface: f_after_trailer.surface,
            mount: f_after_trailer.mount,

            action: restart_after,
        }));
        assert_eq!(
            harness.state.borrow().plays,
            vec![(first_key.clone(), true)]
        );

        // Capture current Block command, then switch to second item.
        let f_before_switch = current_frame(0);
        let stale_block = f_before_switch
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .unwrap()
            .action;
        harness.select_card(second_key.clone());
        let f_second = current_frame(0);
        assert_eq!(f_second.title, "Beta Dusk");
        assert!(f_second.version > f_before_switch.version);

        // Stale command from previous item/version must be ignored.
        assert!(!dispatch(VodCommand {
            surface: f_before_switch.surface,
            mount: f_before_switch.mount,

            action: stale_block,
        }));
        assert!(!dispatch(VodCommand {
            surface: f1.surface,
            mount: f1.mount,

            action: block_btn.action,
        }));
        assert_eq!(
            harness.blocked_toggles.get(),
            0,
            "stale block command must not reach second item"
        );

        // The captured typed action also rechecks the live store target.
        assert!(!delayed(harness.model));
        assert_eq!(harness.blocked_toggles.get(), 0);

        // Current Block command on second item succeeds.
        let current_block = f_second
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .unwrap()
            .action;
        assert!(dispatch(VodCommand {
            surface: f_second.surface,
            mount: f_second.mount,

            action: current_block,
        }));
        assert_eq!(harness.blocked_toggles.get(), 1);

        harness.dispose();
    }

    fn command(frame: &VodFrame, id: &str) -> VodCommand {
        VodCommand {
            surface: frame.surface,
            mount: frame.mount,

            action: frame.actions.iter().find(|a| a.id == id).unwrap().action,
        }
    }

    #[test]
    fn queued_episode_actions_reject_a_new_episode_with_identical_labels() {
        use iptv_core::vod::{Details, Episode, Key, Kind};
        use iptv_nav::Action;

        let rt = Runtime::default();
        let _entered = rt.enter();
        for id in ["vod-action-play", "vod-action-restart", "vod-action-next"] {
            let series = sample_series("series", "Generated series", "Generated plot");
            let episodes: Vec<_> = (1..=3)
                .map(|number| Episode {
                    key: Key {
                        source: 1,
                        kind: Kind::Episode,
                        id: format!("episode-{number}"),
                    },
                    season: 1,
                    number,
                    title: format!("Generated episode {number}"),
                    plot: None,
                    duration_secs: None,
                    progress: Default::default(),
                })
                .collect();
            let first = episodes[0].key.clone();
            let second = episodes[1].key.clone();
            let third = episodes[2].key.clone();
            let harness = VodHarness::open(vec![series.clone()], None);
            harness.store.return_from_player(
                Details {
                    item: series,
                    incarnation: "synthetic".into(),
                    backdrop: None,
                    trailer: None,
                    episodes,
                    resume_episode: None,
                },
                &first,
                false,
            );
            harness.store.set_control(Control::Episodes);
            let (touch, touches) = VodHarness::touch_hook();
            harness.owner.run(|| bind(0, harness.model, touch));
            let before = current_frame(0);
            assert_eq!(
                harness.store.details().selected_episode,
                Some(first.clone())
            );
            // The opposing directions are separate real input actions, with no
            // intervening frame read. Returning to the original target retires the press.
            harness.store.key(Action::MoveRight);
            harness.store.key(Action::MoveLeft);
            assert_eq!(harness.store.details().selected_episode, Some(first));
            assert!(!dispatch(command(&before, id)), "round-trip stale {id}");
            let before = current_frame(0);
            harness.store.key(Action::MoveRight);
            assert_eq!(
                harness.store.details().selected_episode,
                Some(second.clone())
            );
            let after = current_frame(0);
            assert_eq!(
                before.actions.iter().map(|a| &a.title).collect::<Vec<_>>(),
                after.actions.iter().map(|a| &a.title).collect::<Vec<_>>()
            );
            assert!(!dispatch(command(&before, id)), "stale {id}");
            assert!(harness.state.borrow().plays.is_empty());
            assert_eq!(touches.get(), 0);
            assert!(dispatch(command(&after, id)));
            let expected = if id == "vod-action-next" {
                third
            } else {
                second
            };
            assert_eq!(
                harness.state.borrow().plays,
                [(expected, id == "vod-action-restart")]
            );
            // Native episode rows select and play their captured keyed episode.
            // A row press replacing the target must also invalidate queued detail actions.
            let before_row = current_frame(0);
            let row = harness.store.episode_at(0).unwrap();
            let row_key = row.episode.key.clone();
            harness.store.select_and_play_episode(&row);
            assert_eq!(
                harness.store.details().selected_episode,
                Some(row_key.clone())
            );
            assert_eq!(harness.state.borrow().plays.last(), Some(&(row_key, false)));
            assert!(!dispatch(command(&before_row, "vod-action-restart")));
            assert_eq!(touches.get(), 1);
            harness.dispose();
        }
    }

    #[test]
    fn pending_play_rejects_queued_detail_actions() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let movie = sample_movie("movie", "Generated movie", "Plot");
        let key = movie.key.clone();
        let harness = VodHarness::open(vec![movie], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        let already_resolved = harness
            .model
            .project()
            .resolve(command(&before, "vod-action-restart").action)
            .unwrap();
        let (reply, pending) = futures_channel::oneshot::channel();
        harness.state.borrow_mut().play_reply = Some(pending);
        assert!(dispatch(command(&before, "vod-action-play")));
        assert!(harness.store.chrome().busy);
        assert!(!dispatch(command(&before, "vod-action-play")));
        assert!(!dispatch(command(&before, "vod-action-restart")));
        assert!(!dispatch(command(&before, "vod-action-block")));
        assert!(!already_resolved(harness.model));
        assert!(
            current_frame(0)
                .actions
                .iter()
                .all(|action| action.action == 0)
        );
        assert_eq!(harness.state.borrow().plays, [(key.clone(), false)]);
        assert_eq!(touches.get(), 1);
        assert!(harness.state.borrow().reserved_surfaces.is_empty());
        // Complete with a failure so the detail remains visible and Retry is offered.
        drop(reply);
        harness.finish_pending();
        assert!(!harness.store.chrome().busy);
        let after = current_frame(0);
        assert!(!dispatch(command(&before, "vod-action-play")));
        assert!(
            after
                .actions
                .iter()
                .any(|action| action.id == "vod-retry" && action.action != 0)
        );
        let (reply, pending) = futures_channel::oneshot::channel();
        harness.state.borrow_mut().play_reply = Some(pending);
        assert!(dispatch(command(&after, "vod-action-play")));
        assert!(!dispatch(command(&after, "vod-action-play")));
        reply.send(()).unwrap();
        harness.finish_pending();
        assert_eq!(
            harness.state.borrow().plays,
            [(key.clone(), false), (key, false)]
        );
        assert_eq!(
            harness.state.borrow().reserved_surfaces,
            [(0, iptv_library::SourceId(1))]
        );
        assert!(!current_frame(0).visible);
        assert_eq!(touches.get(), 2);
        harness.dispose();
    }

    #[test]
    fn retry_pending_authorization_retires_pre_retry_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let h = VodHarness::open(
            vec![sample_movie("movie", "Generated movie", "Plot")],
            Some(0),
        );
        let (touch, touches) = VodHarness::touch_hook();
        h.owner.run(|| bind(0, h.model, touch));
        assert!(dispatch(command(&current_frame(0), "vod-action-play")));
        let before = current_frame(0);
        let generation = h.store.catalog().generation;
        h.parental_state.has_pin.set(true);
        h.parental_state.check_locked.set(true);
        let (reply, pending) = futures_channel::oneshot::channel();
        h.parental_state.check_reply.replace(Some(pending));
        assert!(dispatch(command(&before, "vod-retry")));
        assert!(h.parental_state.check_reply.borrow().is_none());
        assert!(!h.parental.is_open());
        assert!(!h.store.chrome().busy);
        assert_eq!(h.store.catalog().generation, generation);
        let checks = h.parental_state.calls.borrow().len();
        assert!(!dispatch(command(&before, "vod-action-play")));
        assert!(!dispatch(command(&before, "vod-action-restart")));
        assert!(!dispatch(command(&before, "vod-retry")));
        assert_eq!(h.parental_state.calls.borrow().len(), checks);
        assert_eq!(touches.get(), 2);
        assert_eq!(h.state.borrow().plays.len(), 1);
        h.parental_state.check_locked.set(false);
        assert!(dispatch(command(&current_frame(0), "vod-action-play")));
        assert_eq!(h.state.borrow().plays.len(), 2);
        reply.send(()).unwrap();
        h.finish_pending();
        assert!(!h.parental.is_open());
        assert_eq!(touches.get(), 3);
        h.dispose();
    }

    #[test]
    fn retry_prompt_cancel_and_reopen_retires_the_previous_press() {
        use crate::kit::overlay::Overlay;
        use crate::stores::window::FixtureStores;
        use iptv_nav::Action;
        use nsh_core::prelude::computed;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let movie = sample_movie("movie", "Generated movie", "Plot");
        let key = movie.key.clone();
        let harness = VodHarness::open(vec![movie], Some(0));
        let owner = harness.owner;
        let (touch, touches) = VodHarness::touch_hook();
        owner.run(|| {
            FixtureStores::default()
                .with(harness.store)
                .with(harness.parental)
                .provide();
            let covered = computed(move || Overlay::Vod.accessibility_covered(owner));
            bind(0, Model::mount_unscaled(harness.store, covered), touch);
        });
        let before = current_frame(0);
        assert!(dispatch(command(&before, "vod-action-play")));
        // The fake returns a genuine retryable playback failure.
        assert_eq!(harness.state.borrow().plays, [(key, false)]);
        let retry = current_frame(0);
        harness.parental_state.has_pin.set(true);
        harness.parental_state.check_locked.set(true);
        assert!(dispatch(command(&retry, "vod-retry")));
        assert!(harness.parental.is_open());
        // Cancel through the same store action called by modal input routing.
        // No intermediary frame read or dispatch forces the covered projection.
        harness.parental.key(Action::Back);
        assert!(!harness.parental.is_open());
        assert!(!dispatch(command(&retry, "vod-retry")));
        assert_eq!(touches.get(), 2);
        let fresh = current_frame(0);
        assert!(dispatch(command(&fresh, "vod-retry")));
        assert!(harness.parental.is_open());
        harness.parental.key(Action::Back);
        assert!(!harness.parental.is_open());
        assert_eq!(touches.get(), 3);
        assert_eq!(harness.state.borrow().plays.len(), 1);
        harness.dispose();
    }

    #[test]
    fn play_prompt_cancel_without_intermediate_frame_retires_detail_play_and_block() {
        use crate::kit::overlay::Overlay;
        use crate::stores::window::FixtureStores;
        use iptv_nav::Action;
        use nsh_core::prelude::computed;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let movie = sample_movie("movie", "Generated movie", "Plot");
        let harness = VodHarness::open(vec![movie], Some(0));
        let owner = harness.owner;
        let (touch, touches) = VodHarness::touch_hook();
        owner.run(|| {
            FixtureStores::default()
                .with(harness.store)
                .with(harness.parental)
                .provide();
            let covered = computed(move || Overlay::Vod.accessibility_covered(owner));
            bind(0, Model::mount_unscaled(harness.store, covered), touch);
        });
        let before = current_frame(0);
        harness.parental_state.has_pin.set(true);
        harness.parental_state.check_locked.set(true);
        // Open and cancel the parental PIN prompt within a single reactive batch so no
        // intermediate `project()` runs while `covered == true`.
        nsh_core::element::batch(|| {
            assert!(dispatch(command(&before, "vod-action-play")));
            assert!(harness.parental.is_open());
            harness.parental.key(Action::Back);
            assert!(!harness.parental.is_open());
        });
        // Pre-prompt play, restart, and block tokens must all be retired by generation bump.
        assert!(!dispatch(command(&before, "vod-action-play")));
        assert!(!dispatch(command(&before, "vod-action-restart")));
        assert!(!dispatch(command(&before, "vod-action-block")));
        assert_eq!(touches.get(), 1);
        assert_eq!(harness.blocked_toggles.get(), 0);
        harness.dispose();
    }

    #[test]
    fn queued_block_rejects_unobserved_polarity_change() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = VodHarness::open(vec![sample_movie("m", "Generated movie", "Plot")], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        assert!(before.actions.iter().any(|a| a.title == "Block content"));
        harness.state.borrow_mut().explicitly_blocked = true;
        assert!(!dispatch(command(&before, "vod-action-block")));
        assert_eq!(harness.blocked_toggles.get(), 0);
        assert_eq!(touches.get(), 0);
        harness.store.set_control(Control::Block);
        let after = current_frame(0);
        assert!(after.actions.iter().any(|a| a.title == "Unblock content"));
        assert!(dispatch(command(&after, "vod-action-block")));
        assert_eq!(harness.blocked_toggles.get(), 1);
        harness.dispose();
    }

    #[test]
    fn queued_play_survives_focus_only_repaint() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let movie = sample_movie("movie", "Generated movie", "Plot");
        let key = movie.key.clone();
        let harness = VodHarness::open(vec![movie], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        harness.store.set_control(Control::Restart);
        let after = current_frame(0);
        assert!(after.version > before.version);
        assert!(dispatch(command(&before, "vod-action-play")));
        assert_eq!(harness.state.borrow().plays, [(key, false)]);
        assert_eq!(touches.get(), 1);
        harness.dispose();
    }

    #[test]
    fn queued_play_survives_same_target_metadata_publication() {
        use iptv_core::vod::Details;
        let rt = Runtime::default();
        let _entered = rt.enter();
        let movie = sample_movie("movie", "Generated movie", "");
        let key = movie.key.clone();
        let harness = VodHarness::open(vec![movie.clone()], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        assert!(before.plot.is_empty());
        let mut refreshed = movie;
        refreshed.plot = Some("Generated later plot".into());
        // Publish new detail facts for the same item and incarnation through
        // the store's actual details-return path, without replacing the mount.
        harness.store.return_from_player(
            Details {
                item: refreshed,
                incarnation: "synthetic".into(),
                backdrop: None,
                trailer: None,
                episodes: Vec::new(),
                resume_episode: None,
            },
            &key,
            false,
        );
        let after = current_frame(0);
        assert_eq!(after.plot, "Generated later plot");
        assert!(after.version > before.version);
        // `return_from_player` bumps `s.generation` (a real player round-trip boundary),
        // retiring pre-player Play tokens; a fresh Play command after return succeeds.
        assert!(!dispatch(command(&before, "vod-action-play")));
        assert_eq!(touches.get(), 0);
        assert!(dispatch(command(&after, "vod-action-play")));
        assert_eq!(harness.state.borrow().plays, [(key, false)]);
        assert_eq!(touches.get(), 1);
        harness.dispose();
    }

    #[test]
    fn modal_cover_retires_queued_vod_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = VodHarness::open(vec![sample_movie("m", "Generated movie", "Plot")], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        harness.covered.set(true);
        assert!(!dispatch(command(&before, "vod-action-block")));
        assert_eq!(harness.blocked_toggles.get(), 0);
        assert_eq!(touches.get(), 0);
        harness.covered.set(false);
        let after = current_frame(0);
        assert!(!dispatch(command(&before, "vod-action-block")));
        assert_eq!(harness.blocked_toggles.get(), 0);
        assert!(dispatch(command(&after, "vod-action-block")));
        assert_eq!(harness.blocked_toggles.get(), 1);
        harness.dispose();
    }

    #[test]
    fn backing_out_and_reselecting_same_title_retires_the_detail_press() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let movie = sample_movie("movie", "Generated movie", "Plot");
        let key = movie.key.clone();
        let harness = VodHarness::open(vec![movie], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        harness.store.key(iptv_nav::Action::Back);
        harness.store.select(key);
        let reopened = current_frame(0);
        assert!(reopened.visible);
        assert_eq!(before.title, reopened.title);
        assert!(!dispatch(command(&before, "vod-action-block")));
        assert_eq!(touches.get(), 0);
        assert!(dispatch(command(&reopened, "vod-action-block")));
        assert_eq!(touches.get(), 1);
        harness.dispose();
    }

    #[test]
    fn peer_details_reject_cross_surface_closed_covered_and_reused_mount_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let card = sample_movie("same", "Generated movie", "Generated plot");
        let main = VodHarness::open(vec![card.clone()], Some(0));
        let peer = VodHarness::open(vec![card.clone()], Some(0));
        let (main_touch, main_touches) = VodHarness::touch_hook();
        let (peer_touch, peer_touches) = VodHarness::touch_hook();
        main.owner.run(|| bind(0, main.model, main_touch));
        peer.owner.run(|| bind(1, peer.model, peer_touch));
        let main_frame = current_frame(0);
        let peer_frame = current_frame(1);
        assert_eq!(main_frame.title, peer_frame.title);
        assert_ne!(main_frame.mount, peer_frame.mount);
        let mut misrouted = command(&main_frame, "vod-action-block");
        misrouted.surface = 1;
        assert!(!dispatch(misrouted));
        assert_eq!(peer_touches.get(), 0);
        assert_eq!(peer.blocked_toggles.get(), 0);

        peer.covered.set(true);
        let covered = current_frame(1);
        assert!(covered.actions.iter().all(|action| action.action == 0));
        assert!(!dispatch(command(&peer_frame, "vod-action-block")));
        assert_eq!(current_frame(0), main_frame);
        peer.covered.set(false);
        let uncovered = current_frame(1);
        assert!(!dispatch(command(&peer_frame, "vod-action-block")));
        assert!(dispatch(command(&uncovered, "vod-action-block")));
        assert_eq!(peer.blocked_toggles.get(), 1);
        assert_eq!(main_touches.get(), 0);
        peer.close();
        assert!(!current_frame(1).visible);
        assert!(!dispatch(command(&uncovered, "vod-action-block")));

        let successor = VodHarness::open(vec![card], Some(0));
        let (touch, touches) = VodHarness::touch_hook();
        successor.owner.run(|| bind(1, successor.model, touch));
        peer.dispose();
        let replacement = current_frame(1);
        assert_ne!(replacement.mount, uncovered.mount);
        assert!(!dispatch(command(&uncovered, "vod-action-block")));
        assert_eq!(touches.get(), 0);
        assert!(dispatch(command(&replacement, "vod-action-block")));
        assert_eq!(successor.blocked_toggles.get(), 1);
        assert_eq!(current_frame(0), main_frame);
        assert!(dispatch(command(&main_frame, "vod-action-block")));
        assert_eq!(main.blocked_toggles.get(), 1);
        successor.dispose();
        main.dispose();
    }

    #[test]
    fn detail_season_action_keeps_episode_selection_native_and_rejects_old_season() {
        use iptv_core::vod::{Details, Episode, Key, Kind};
        let rt = Runtime::default();
        let _entered = rt.enter();
        let series = sample_series("series", "Generated series", "Generated plot");
        let episodes: Vec<_> = (1..=2)
            .map(|season| Episode {
                key: Key {
                    source: 1,
                    kind: Kind::Episode,
                    id: format!("episode-{season}"),
                },
                season,
                number: 1,
                title: format!("Generated episode {season}"),
                plot: None,
                duration_secs: None,
                progress: Default::default(),
            })
            .collect();
        let first = episodes[0].key.clone();
        let second = episodes[1].key.clone();
        let harness = VodHarness::open(vec![series.clone()], None);
        harness.store.return_from_player(
            Details {
                item: series,
                incarnation: "synthetic".into(),
                backdrop: None,
                trailer: None,
                episodes,
                resume_episode: None,
            },
            &first,
            false,
        );
        let (touch, touches) = VodHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));
        let before = current_frame(0);
        assert_eq!(harness.store.details().season, 1);
        harness.store.set_control(Control::Seasons);
        harness.store.key(iptv_nav::Action::MoveRight);
        harness.store.key(iptv_nav::Action::MoveLeft);
        assert_eq!(harness.store.details().season, 1);
        assert!(!dispatch(command(&before, "vod-season")));
        let before = current_frame(0);
        assert!(dispatch(command(&before, "vod-season")));
        assert_eq!(harness.store.details().season, 2);
        assert_eq!(harness.store.details().selected_episode, Some(second));
        assert_eq!(harness.store.chrome().control, Control::Seasons);
        assert!(!dispatch(command(&before, "vod-season")));
        assert_eq!(touches.get(), 1);
        assert!(harness.state.borrow().plays.is_empty());
        harness.dispose();
    }

    #[test]
    fn old_mount_cleanup_and_callbacks_cannot_affect_replacement_detail_projection() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = VodHarness::open(
            vec![sample_movie("m-old", "Old Feature", "Old plot")],
            Some(0),
        );
        let (touch_old, touches_old) = VodHarness::touch_hook();
        first.owner.run(|| bind(0, first.model, touch_old));
        let old_frame = current_frame(0);
        let old_block = old_frame
            .actions
            .iter()
            .find(|a| a.id == "vod-action-block")
            .unwrap()
            .action;
        assert!(old_frame.visible);
        assert_eq!(old_frame.title, "Old Feature");

        // Mount replacement on the same surface before disposing the old owner.
        let replacement = VodHarness::open(
            vec![sample_movie("m-new", "New Feature", "New plot")],
            Some(0),
        );
        let (touch_new, touches_new) = VodHarness::touch_hook();
        replacement
            .owner
            .run(|| bind(0, replacement.model, touch_new));
        first.dispose();

        let new_frame = current_frame(0);
        assert!(new_frame.visible);
        assert_ne!(new_frame.mount, old_frame.mount);
        assert_eq!(new_frame.title, "New Feature");
        assert_eq!(new_frame.plot, "New plot");

        // Old mount callback must not affect replacement.
        assert!(!dispatch(VodCommand {
            surface: old_frame.surface,
            mount: old_frame.mount,

            action: old_block,
        }));
        assert_eq!(touches_old.get(), 0);
        assert_eq!(touches_new.get(), 0);
        assert_eq!(replacement.blocked_toggles.get(), 0);

        replacement.dispose();
        assert!(!current_frame(0).visible);
    }

    mod full_detail_withdrawal {
        use super::super::bind_browse;
        use super::{VodFrame, VodHarness, bind, command, dispatch, sample_movie};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::screens::vod_view::{VodRenderers, mixed_layer};
        use crate::test_support::headless::Headless;
        use nsh_core::prelude::*;
        use std::rc::Rc;

        // The full-page request can disappear while the ordinary slot stays mounted.
        // Keep it local to this engine, just like the host's custom surface list.
        struct Requested(Signal<bool>);

        impl Default for Requested {
            fn default() -> Self {
                Self(signal(true))
            }
        }

        fn full_request() -> Signal<bool> {
            global::<Requested>().with_untracked(|request| request.0)
        }

        #[component]
        fn WithdrawalHost() -> impl IntoElement {
            crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let mut movie = sample_movie("withdrawal", "Generated film", "Generated plot");
            movie.poster = None;
            let h = VodHarness::open(vec![movie], Some(0));
            let store = h.store;
            let blocks = Rc::clone(&h.blocked_toggles);
            cleanup(move || h.dispose());
            let (touch, touches) = VodHarness::touch_hook();
            let full = full_request();
            let saved = stored(None::<VodFrame>);
            let checks = signal(0usize);
            let renderer = Renderer::new(move |frame: &VodFrame| {
                let frame = frame.clone();
                let blocks = Rc::clone(&blocks);
                let touches = Rc::clone(&touches);
                let id = if frame.full_screen {
                    "withdrawal-full"
                } else {
                    "withdrawal-ordinary"
                };
                view()
                    .test_id(id)
                    .role(AccessibilityRole::Button)
                    .label("Exercise rendered command")
                    .w(px(230.0))
                    .h(px(64.0))
                    .child(text(frame.title.clone()))
                    .on_press(move || {
                        let current = command(&frame, "vod-action-block");
                        assert_ne!(current.action, 0);
                        let count = checks.get_untracked();
                        if count == 0 {
                            assert!(frame.full_screen);
                            saved.replace(Some(frame.clone()));
                        } else {
                            let late = saved
                                .with(|first| command(first.as_ref().unwrap(), "vod-action-block"));
                            assert_eq!(late.surface, current.surface);
                            assert_ne!(late.mount, current.mount);
                            // Both mounts offer the same token for the same movie.
                            // Neither a missing token nor a changed target can mask a leak.
                            assert_eq!(late.action, current.action);
                            assert!(!dispatch(late));
                            assert_eq!((touches.get(), blocks.get()), (count, count));
                        }
                        assert!(dispatch(current));
                        assert_eq!((touches.get(), blocks.get()), (count + 1, count + 1));
                        checks.set(count + 1);
                        if count < 2 {
                            full.set(!frame.full_screen);
                        }
                    })
            });
            view()
                .flex_1()
                .child(mixed_layer(
                    VodRenderers {
                        custom_surface: |kind, full| {
                            full && kind == iptv_core::vod::Kind::Movie && full_request().get()
                        },
                        posters: false,
                        detail: Some(signal(Some(renderer)).into()),
                        browse: None,
                    },
                    move |model| bind(0, model, touch),
                    move |model| bind_browse(0, model, touch),
                    store,
                    kit,
                    touch,
                    || false,
                ))
                .child(
                    view()
                        .absolute()
                        .bottom(px(10.0))
                        .right(px(10.0))
                        .child(text(move || format!("validated presses: {}", checks.get()))),
                )
        }

        #[test]
        fn late_full_movie_command_is_rejected_in_fallback_and_after_reactivation() {
            let root = nsh_core::element::Root::of::<WithdrawalHost>();
            let mut app = Headless::start_controlled(nsh_engine::EngineConfig::new(root)).unwrap();
            let full = "id:withdrawal-full";
            let ordinary = "id:withdrawal-ordinary";
            let native = "id:vod-focused-metadata";
            app.wait_for(full).unwrap();
            assert_eq!(app.screen().count(native).unwrap(), 0);
            app.press(full).unwrap();
            app.wait_for(ordinary).unwrap();
            assert_eq!(app.screen().count(native).unwrap(), 1);
            assert_eq!(app.screen().count(full).unwrap(), 0);
            app.press(ordinary).unwrap();
            app.wait_for(full).unwrap();
            assert_eq!(app.screen().count(native).unwrap(), 0);
            assert_eq!(app.screen().count(ordinary).unwrap(), 0);
            app.press(full).unwrap();
            app.wait_for("text:validated presses: 3").unwrap();
        }
    }

    #[test]
    fn browse_full_screen_tracks_native_state_and_retires_withdrawn_actions() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Kind;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                for kind in [Kind::Movie, Kind::Series] {
                    let h = VodHarness::open(Vec::new(), None);
                    if kind == Kind::Series {
                        h.store.open(kind);
                    }
                    let enabled = signal(true);
                    let (touch, touches) = VodHarness::touch_hook();
                    let frame = h.owner.run(|| {
                        bind_browse(
                            0,
                            BrowseModel::mount(
                                h.store,
                                kit,
                                Scale::new(),
                                computed(move || h.covered.get()),
                            )
                            .with_shelf(computed(|| false))
                            .with_full_screen(computed(move || enabled.get())),
                            touch,
                        )
                    });
                    let press = |f: &super::VodBrowseFrame, action| {
                        dispatch_browse(VodBrowseCommand {
                            surface: f.surface,
                            mount: f.mount,
                            version: f.version,
                            action,
                        })
                    };
                    let empty = frame.get();
                    assert_eq!(empty.part, "screen");
                    assert_eq!(empty.is_series, kind == Kind::Series);
                    assert!(empty.empty && !empty.empty_text.is_empty());
                    assert!(empty.catalog.is_empty() && empty.hero_title.is_empty());
                    assert_eq!((empty.retry_action, empty.load_more_action), (0, 0));

                    h.state.borrow_mut().fail_next_catalog = true;
                    h.store.reload(false);
                    let failed = frame.get();
                    assert!(!failed.empty && !failed.status.is_empty());
                    assert_ne!(failed.retry_action, 0);
                    assert!(!press(&empty, failed.retry_action));
                    let (reply, pending) = futures_channel::oneshot::channel();
                    {
                        let mut state = h.state.borrow_mut();
                        state.catalog_page_size = Some(40);
                        state.cards = (0..41)
                            .map(|i| {
                                let title = format!("Generated {i}");
                                let id = format!("private-{i}");
                                if kind == Kind::Series {
                                    sample_series(&id, &title, "Private plot")
                                } else {
                                    sample_movie(&id, &title, "Private plot")
                                }
                            })
                            .collect();
                        state.list_reply = Some(pending);
                    }
                    assert!(press(&failed, failed.retry_action));
                    let loading = frame.get();
                    assert!(loading.loading && !loading.empty);
                    assert_eq!(loading.retry_action, 0);
                    assert!(!press(&failed, failed.retry_action));
                    reply.send(()).unwrap();
                    h.finish_pending();
                    h.store.set_columns(3);
                    let loaded = frame.get();
                    assert!(!loaded.loading && loaded.has_more);
                    assert_eq!(loaded.catalog_total, 40);
                    assert_eq!(loaded.hero_title, "Generated 0");
                    assert!(press(&loaded, loaded.load_more_action));
                    let all = frame.get();
                    assert_eq!(all.catalog_total, 41);
                    assert_eq!(all.load_more_action, 0);
                    assert!(!press(&loaded, loaded.load_more_action));
                    assert!(press(&all, all.next_page));
                    let page = frame.get();
                    assert_eq!(page.hero_title, "Generated 6");
                    assert!(page.catalog[0].focused);
                    assert!(press(&page, page.previous_category));
                    assert!(h.store.catalog().continue_watching);
                    let recent = frame.get();
                    assert_eq!(recent.previous_category, 0);
                    assert!(press(&recent, recent.next_category));
                    assert!(!h.store.catalog().continue_watching);
                    let active = frame.get();
                    h.covered.set(true);
                    assert_eq!(frame.get().mount, 0);
                    assert!(!press(&active, active.catalog[0].action));
                    h.covered.set(false);
                    let restored = frame.get();
                    enabled.set(false);
                    assert!(!press(&restored, restored.previous_category));
                    let fallback = frame.get();
                    assert!(fallback.part.is_empty());
                    assert!(!press(&fallback, restored.previous_category));
                    assert_eq!(touches.get(), 5);
                    h.dispose();
                }
            })
        });
    }

    #[test]
    fn browse_grid_holds_any_titles_and_grows_without_moving_the_selection() {
        use super::{BrowseModel, TITLES_FROM, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let h = VodHarness::open(Vec::new(), None);
                let posters = signal(true);
                let (touch, touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        )
                        .with_full_screen(computed(|| true))
                        .with_posters(computed(move || posters.get())),
                        touch,
                    )
                });
                let send = |f: &super::VodBrowseFrame, version, action| {
                    dispatch_browse(VodBrowseCommand {
                        surface: f.surface,
                        mount: f.mount,
                        version,
                        action,
                    })
                };
                {
                    let mut state = h.state.borrow_mut();
                    state.catalog_page_size = Some(200);
                    state.cards = (0..250)
                        .map(|i| {
                            sample_movie(&format!("private-{i}"), &format!("Film {i}"), "Plot")
                        })
                        .collect();
                }
                h.store.reload(false);
                h.finish_pending();
                h.store.set_columns(6);
                let opened = frame.get();
                assert_eq!((opened.grid.columns, opened.grid.first), (6, 0));
                assert_eq!(opened.catalog_total, 200);
                assert_eq!(opened.grid.titles[71].card.title, "Film 71");
                assert!(opened.grid.titles[0].poster != 0);
                assert!(!format!("{:?}", opened.grid).contains("private"));
                assert!(opened.grid.groups[1].selected);

                // The request outlives the frame it came with. It selects nothing.
                assert!(send(&opened, opened.grid.version, TITLES_FROM + 63));
                let middle = frame.get();
                assert_eq!((middle.grid.first, middle.grid.focus), (60, Some(0)));
                assert_eq!(middle.grid.titles[0].card.title, "Film 60");
                assert_eq!(middle.catalog_total, 200);
                assert_eq!(touches.get(), 0);
                // Titles of a frame that is gone cannot be chosen by their place.
                assert!(!send(
                    &opened,
                    opened.version,
                    opened.grid.titles[3].card.action
                ));

                // Near its end the list grows, and still holds a full last row.
                assert!(send(&opened, opened.grid.version, TITLES_FROM + 150));
                h.finish_pending();
                let grown = frame.get();
                assert_eq!((grown.catalog_total, grown.has_more), (250, false));
                assert!(send(&opened, opened.grid.version, TITLES_FROM + 9_999));
                let end = frame.get();
                assert_eq!(end.grid.titles.last().unwrap().card.title, "Film 249");
                assert_eq!(end.grid.focus, Some(0));
                assert!(!send(&end, end.version, TITLES_FROM));

                assert!(send(&end, end.version, end.grid.titles[1].card.action));
                h.finish_pending();
                assert!(h.store.chrome().has_details);
                assert_eq!(
                    h.store.hero().card.unwrap().name,
                    format!("Film {}", end.grid.first + 1)
                );
                h.store.back();

                h.covered.set(true);
                assert!(!send(&end, end.grid.version, TITLES_FROM));
                h.covered.set(false);
                posters.set(false);
                assert_eq!(frame.get().grid.columns, 0);
                assert!(!send(&end, end.grid.version, TITLES_FROM));
                h.dispose();
            })
        });
    }

    #[test]
    fn browse_shelf_pages_native_focus_and_rejects_stale_controls() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Kind;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                for (kind, columns) in [(Kind::Movie, 3), (Kind::Series, 2)] {
                    let cards = (0..13)
                        .map(|i| {
                            let id = format!("generated-{i}");
                            if kind == Kind::Series {
                                sample_series(&id, "Repeated title", "")
                            } else {
                                sample_movie(&id, "Repeated title", "")
                            }
                        })
                        .collect();
                    let h = VodHarness::open(cards, None);
                    if kind == Kind::Series {
                        h.store.open(kind);
                    }
                    h.store.set_columns(columns);
                    h.store.set_control(Control::Sort);
                    let (touch, touches) = VodHarness::touch_hook();
                    let enabled = signal(false);
                    let frame = h.owner.run(|| {
                        bind_browse(
                            0,
                            BrowseModel::mount(
                                h.store,
                                kit,
                                Scale::new(),
                                computed(move || h.covered.get()),
                            )
                            .with_shelf(computed(move || enabled.get())),
                            touch,
                        )
                    });
                    let press = |f: &super::VodBrowseFrame, action| {
                        dispatch_browse(VodBrowseCommand {
                            surface: f.surface,
                            mount: f.mount,
                            version: f.version,
                            action,
                        })
                    };
                    let legacy = frame.get();
                    assert_eq!(legacy.catalog.len(), 6);
                    assert_eq!((legacy.columns, legacy.next_page), (0, 0));
                    enabled.set(true);
                    let first = frame.get();
                    assert_eq!(first.columns, columns as u32);
                    assert_eq!((first.catalog_offset, first.catalog_total), (0, 13));
                    assert!(!first.has_more);
                    assert_eq!(first.previous_page, 0);
                    assert_ne!(first.next_page, 0);
                    assert!(!press(&legacy, first.next_page));
                    assert!(press(&first, first.next_page));
                    assert_eq!(h.store.chrome().control, Control::Catalog);
                    assert_eq!(h.store.catalog().focused_index, Some(6));
                    let middle = frame.get();
                    assert_eq!(middle.catalog_offset, 6);
                    assert!(middle.catalog[0].focused);
                    assert!(!press(&first, first.next_page));
                    assert!(!press(&first, first.catalog[0].action));
                    assert!(!press(&middle, 0));
                    h.store.key(iptv_nav::Action::MoveRight);
                    assert!(frame.get().catalog[1].focused);
                    assert!(press(&middle, middle.next_page));
                    let last = frame.get();
                    assert_eq!(last.catalog_offset, 12);
                    assert_eq!(last.catalog.len(), 1);
                    assert!(last.catalog[0].focused);
                    assert_eq!(last.next_page, 0);
                    assert!(!press(&last, middle.next_page));
                    assert!(press(&last, last.previous_page));
                    assert_eq!(h.store.catalog().focused_index, Some(6));
                    let restored = frame.get();
                    enabled.set(false);
                    assert!(!press(&restored, restored.previous_page));
                    let fallback = frame.get();
                    assert_eq!(fallback.columns, 0);
                    assert!(!press(&fallback, restored.next_page));
                    assert_eq!(touches.get(), 3);
                    h.dispose();
                }
            })
        });
    }

    #[test]
    fn browse_catalog_bounds_focus_and_fences_movie_and_series_selection() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Kind;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                for kind in [Kind::Movie, Kind::Series] {
                    let mut cards: Vec<_> = (0..7)
                        .map(|i| {
                            let id = format!("private-{i}");
                            if kind == Kind::Series {
                                sample_series(&id, "Same title", "Private plot")
                            } else {
                                sample_movie(&id, "Same title", "Private plot")
                            }
                        })
                        .collect();
                    cards[0].progress.position_ms = 42_800;
                    cards[0].progress.duration_ms = Some(180_500);
                    cards[6].progress.completed = true;
                    let target = cards[6].key.clone();
                    let h = VodHarness::open(cards, None);
                    if kind == Kind::Series {
                        h.store.open(kind);
                    }
                    h.store.set_columns(1);
                    h.store.set_control(Control::Catalog);
                    let (touch, touches) = VodHarness::touch_hook();
                    let frame = h.owner.run(|| {
                        bind_browse(
                            0,
                            BrowseModel::mount(
                                h.store,
                                kit,
                                Scale::new(),
                                computed(move || h.covered.get()),
                            ),
                            touch,
                        )
                    });
                    let press = |f: &super::VodBrowseFrame, action| {
                        dispatch_browse(VodBrowseCommand {
                            surface: f.surface,
                            mount: f.mount,
                            version: f.version,
                            action,
                        })
                    };
                    let first = frame.get();
                    assert_eq!(first.catalog.len(), 6);
                    let card = &first.catalog[0];
                    assert_eq!(card.title, "Same title");
                    assert_eq!(card.is_series, kind == Kind::Series);
                    assert!(card.focused);
                    assert_eq!(card.position_secs, Some(42));
                    assert_eq!(card.duration_secs, Some(180));
                    assert_eq!(
                        first.catalog[1].duration_secs,
                        (kind == Kind::Movie).then_some(6900)
                    );
                    h.store.key(iptv_nav::Action::MoveDown);
                    let next = frame.get();
                    assert_eq!(next.version, first.version);
                    assert!(!next.catalog[0].focused && next.catalog[1].focused);
                    for _ in 1..6 {
                        h.store.key(iptv_nav::Action::MoveDown);
                    }
                    let last = frame.get();
                    assert_eq!(last.catalog.len(), 1);
                    assert!(last.catalog[0].completed && last.catalog[0].focused);
                    assert_ne!(last.version, first.version);
                    assert!(!press(&first, card.action));
                    assert!(!press(&last, first.catalog[1].action));
                    h.covered.set(true);
                    assert!(frame.get().catalog.is_empty());
                    assert!(!press(&last, last.catalog[0].action));
                    h.covered.set(false);
                    let fresh = frame.get();
                    assert_eq!(touches.get(), 0);
                    let (reply, pending) = futures_channel::oneshot::channel();
                    h.parental_state.check_reply.replace(Some(pending));
                    assert!(press(&fresh, fresh.catalog[0].action));
                    assert!(h.parental_state.check_reply.borrow().is_none());
                    assert!(!h.store.chrome().has_details);
                    assert!(!press(&fresh, fresh.catalog[0].action));
                    reply.send(()).unwrap();
                    h.finish_pending();
                    assert!(h.store.details_item_is(&target));
                    assert!(frame.get().catalog.is_empty());
                    assert!(!press(&fresh, fresh.catalog[0].action));
                    assert_eq!(touches.get(), 1);
                    h.dispose();
                }
            })
        });
    }

    #[test]
    fn browse_pending_select_retires_pre_select_commands() {
        browse_command_identity(false);
    }

    #[test]
    fn browse_same_query_pagination_preserves_commands() {
        browse_command_identity(true);
    }

    fn browse_command_identity(paging: bool) {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::ACTION_SORT;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Sort;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), move |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let h = VodHarness::open(
                    (0..90)
                        .map(|i| {
                            sample_movie(
                                &format!("movie-{i}"),
                                &format!("Generated movie {i}"),
                                "Plot",
                            )
                        })
                        .collect(),
                    None,
                );
                if paging {
                    h.state.borrow_mut().catalog_page_size = Some(40);
                    h.store.reload(false);
                }
                let (touch, touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        ),
                        touch,
                    )
                });
                let sort = |f: &super::VodBrowseFrame| {
                    dispatch_browse(VodBrowseCommand {
                        surface: f.surface,
                        mount: f.mount,
                        version: f.version,
                        action: ACTION_SORT,
                    })
                };
                let before = frame.get();
                let generation = h.store.catalog().generation;
                let (reply, pending) = futures_channel::oneshot::channel();
                if paging {
                    assert!(h.store.catalog().has_more);
                    let count = h.store.catalog().cards_len;
                    h.state.borrow_mut().list_reply = Some(pending);
                    h.store.load_more_if_idle();
                    assert!(h.store.chrome().busy);
                    let loading = frame.get();
                    reply.send(()).unwrap();
                    h.finish_pending();
                    assert!(!h.store.chrome().busy);
                    assert!(h.store.catalog().cards_len > count);
                    assert_eq!(h.store.catalog().generation, generation);
                    assert!(
                        sort(&loading),
                        "same-query pagination must preserve queued Sort"
                    );
                } else {
                    // Native scrolling/focus bindings observe catalog fields.
                    // Starting a check must not invalidate those dependencies.
                    let native_reads = std::rc::Rc::new(std::cell::Cell::new(0));
                    let native_focus = h.owner.run(|| {
                        let reads = std::rc::Rc::clone(&native_reads);
                        let store = h.store;
                        computed(move || {
                            reads.set(reads.get() + 1);
                            store.catalog().focused_index
                        })
                    });
                    let focused = native_focus.get();
                    assert!(focused.is_some());
                    let reads_before = native_reads.get();
                    let key = h.store.card_at(0).unwrap().key;
                    h.parental_state.check_reply.replace(Some(pending));
                    h.store.select(key);
                    assert!(h.parental_state.check_reply.borrow().is_none());
                    assert!(!h.store.chrome().busy);
                    assert!(!h.parental.is_open());
                    assert_eq!(h.store.catalog().generation, generation);
                    assert_eq!(native_focus.get(), focused);
                    assert_eq!(native_reads.get(), reads_before);
                    assert!(
                        !sort(&before),
                        "pre-Select Sort must be retired while checking authorization"
                    );
                    assert_eq!(touches.get(), 0);
                    assert_eq!(h.store.chrome().sort, Sort::Name);
                    assert!(sort(&frame.get()), "current Sort remains available");
                    reply.send(()).unwrap();
                    h.finish_pending();
                    assert!(!h.store.chrome().has_details);
                }
                assert_eq!(touches.get(), 1);
                assert_ne!(h.store.chrome().sort, Sort::Name);
                h.dispose();
            })
        });
    }

    #[test]
    fn browse_controls_keep_stable_stamp_across_paint_and_reject_stale_covered_and_cross_surface() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::{ACTION_OPEN_CATEGORIES, ACTION_SORT};
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Sort;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );

                let h0 = VodHarness::open(
                    vec![sample_movie("m-1", "Harbor Lights", "First plot.")],
                    None,
                );
                let h2 = VodHarness::open(
                    vec![sample_movie("m-2", "Northern Line", "Second plot.")],
                    None,
                );
                let (touch_0, touches_0) = VodHarness::touch_hook();
                let (touch_2, touches_2) = VodHarness::touch_hook();

                let frame_0 = h0.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h0.store,
                            kit,
                            Scale::new(),
                            computed(move || h0.covered.get()),
                        ),
                        touch_0,
                    )
                });
                let frame_2 = h2.owner.run(|| {
                    bind_browse(
                        2,
                        BrowseModel::mount(
                            h2.store,
                            kit,
                            Scale::new(),
                            computed(move || h2.covered.get()),
                        ),
                        touch_2,
                    )
                });

                let f0 = frame_0.get();
                let f2 = frame_2.get();
                assert_eq!(f0.surface, 0);
                assert_eq!(f2.surface, 2);
                assert_ne!(f0.mount, 0);
                assert_ne!(f2.mount, 0);
                assert_ne!(f0.mount, f2.mount);
                assert_eq!(h0.store.chrome().sort, Sort::Name);

                // 1. Panel::paint stability: moving keyboard focus repaints without bumping version,
                //    so an in-flight pointer press with the pre-focus stamp still succeeds.
                h0.store.set_control(Control::Sort);
                let f0_painted = frame_0.get();
                assert_eq!(f0_painted.mount, f0.mount);
                assert_eq!(f0_painted.version, f0.version);
                assert!(
                    f0_painted
                        .tools
                        .iter()
                        .find(|t| t.id == "vod-tool-sort")
                        .is_some_and(|t| t.focused),
                    "paint() must reflect keyboard focus on Sort tool"
                );
                assert!(dispatch_browse(VodBrowseCommand {
                    surface: f0.surface,
                    mount: f0.mount,
                    version: f0.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(touches_0.get(), 1);
                assert_ne!(h0.store.chrome().sort, Sort::Name);

                // 2. After sort changes, the old stamp is retired (stale target rejected).
                let f0_after_sort = frame_0.get();
                assert_ne!(f0_after_sort.version, f0.version);
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f0.surface,
                    mount: f0.mount,
                    version: f0.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(touches_0.get(), 1);

                // 3. Cross-surface stamp is rejected without touching either surface.
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: 0,
                    mount: f2.mount,
                    version: f2.version,
                    action: ACTION_SORT,
                }));
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: 2,
                    mount: f0_after_sort.mount,
                    version: f0_after_sort.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(touches_2.get(), 0);
                assert_eq!(h2.store.chrome().sort, Sort::Name);

                // 4. Changing category retires stale stamps.
                let f0_before_cat = frame_0.get();
                h0.store
                    .choose_category_group(iptv_presentation::vod::CatalogGroup::ContinueWatching);
                let f0_after_cat = frame_0.get();
                assert_ne!(f0_after_cat.version, f0_before_cat.version);
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f0_before_cat.surface,
                    mount: f0_before_cat.mount,
                    version: f0_before_cat.version,
                    action: ACTION_SORT,
                }));

                // 5. Covering surface 0 fences commands and mints a fresh version on uncover.
                h0.covered.set(true);
                assert_eq!(frame_0.get().mount, 0);
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f0_after_cat.surface,
                    mount: f0_after_cat.mount,
                    version: f0_after_cat.version,
                    action: ACTION_OPEN_CATEGORIES,
                }));
                h0.covered.set(false);
                let f0_uncovered = frame_0.get();
                assert_eq!(f0_uncovered.mount, f0_after_cat.mount);
                assert_ne!(f0_uncovered.version, f0_after_cat.version);
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f0_after_cat.surface,
                    mount: f0_after_cat.mount,
                    version: f0_after_cat.version,
                    action: ACTION_OPEN_CATEGORIES,
                }));

                // 5. Reopen / replacement mount on surface 2 before disposing old owner:
                //    delayed disposal of old owner must not clear replacement mount.
                let h2_new = VodHarness::open(
                    vec![sample_movie("m-3", "Replacement", "Third plot.")],
                    None,
                );
                let (touch_2_new, touches_2_new) = VodHarness::touch_hook();
                let frame_2_new = h2_new.owner.run(|| {
                    bind_browse(
                        2,
                        BrowseModel::mount(
                            h2_new.store,
                            kit,
                            Scale::new(),
                            computed(move || h2_new.covered.get()),
                        ),
                        touch_2_new,
                    )
                });
                let f2_new = frame_2_new.get();
                assert_ne!(f2_new.mount, f2.mount);
                h2.dispose();
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f2.surface,
                    mount: f2.mount,
                    version: f2.version,
                    action: ACTION_SORT,
                }));
                assert!(dispatch_browse(VodBrowseCommand {
                    surface: f2_new.surface,
                    mount: f2_new.mount,
                    version: f2_new.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(touches_2_new.get(), 1);

                // 6. Closing VOD retires the browse session.
                h0.store.close();
                assert_eq!(frame_0.get().mount, 0);
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f0_uncovered.surface,
                    mount: f0_uncovered.mount,
                    version: f0_uncovered.version,
                    action: ACTION_OPEN_CATEGORIES,
                }));

                h2_new.dispose();
                h0.dispose();
            })
        });
    }

    #[test]
    fn browse_controls_retire_stale_stamp_on_source_reorder_under_all_playlists() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::ACTION_CYCLE_SOURCE;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Source;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let h = VodHarness::open(
                    vec![sample_movie("m-1", "Harbor Lights", "First plot.")],
                    None,
                );
                let (touch, touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        ),
                        touch,
                    )
                });
                h.state.borrow_mut().sources = vec![
                    Source {
                        id: 1,
                        name: "Alpha".into(),
                    },
                    Source {
                        id: 2,
                        name: "Beta".into(),
                    },
                ];
                h.store.reload(false);
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }

                let f_all_12 = frame.get();
                assert_eq!(f_all_12.source_label, "All playlists");
                h.state.borrow_mut().sources = vec![
                    Source {
                        id: 2,
                        name: "Beta".into(),
                    },
                    Source {
                        id: 1,
                        name: "Alpha".into(),
                    },
                ];
                h.store.reload(false);
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }

                let f_all_21 = frame.get();
                assert_eq!(f_all_21.source_label, "All playlists");
                assert_ne!(
                    f_all_21.version, f_all_12.version,
                    "reordering sources under All playlists must bump BrowseProjection version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f_all_12.surface,
                    mount: f_all_12.mount,
                    version: f_all_12.version,
                    action: ACTION_CYCLE_SOURCE,
                }));
                assert_eq!(touches.get(), 0);
                assert_eq!(h.store.catalog().source_name, None);
                h.dispose();
            })
        });
    }

    #[test]
    fn browse_controls_retire_stale_stamp_on_same_name_source_replacement() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::ACTION_SORT;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::{Sort, Source};
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let h = VodHarness::open(
                    vec![sample_movie("m-1", "Harbor Lights", "First plot.")],
                    None,
                );
                let (touch, _touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        ),
                        touch,
                    )
                });
                h.state.borrow_mut().sources = vec![
                    Source {
                        id: 1,
                        name: "Provider".into(),
                    },
                    Source {
                        id: 2,
                        name: "Provider".into(),
                    },
                ];
                h.store.reload(false);
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }
                h.store.cycle_source();
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }

                let f_src1 = frame.get();
                assert_eq!(f_src1.source_label, "Provider");
                h.store.cycle_source();
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }

                let f_src2 = frame.get();
                assert_eq!(f_src2.source_label, "Provider");
                assert_ne!(
                    f_src2.version, f_src1.version,
                    "switching between same-named sources must bump BrowseProjection version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f_src1.surface,
                    mount: f_src1.mount,
                    version: f_src1.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(h.store.chrome().sort, Sort::Name);
                h.dispose();
            })
        });
    }

    #[test]
    fn browse_controls_retire_stale_stamp_on_active_search_while_preserving_focus_repaint() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::{ACTION_OPEN_CATEGORIES, ACTION_SORT};
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::Sort;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let h = VodHarness::open(
                    vec![sample_movie("m-1", "Harbor Lights", "First plot.")],
                    None,
                );
                let (touch, _touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        ),
                        touch,
                    )
                });

                let f_before_search = frame.get();
                h.store.set_control(Control::Search);
                let f_focus_search = frame.get();
                assert_eq!(
                    f_focus_search.version, f_before_search.version,
                    "focus-only movement onto Search must preserve stamp version"
                );

                h.store.activate_control(Control::Search);
                let f_search_open = frame.get();
                assert_ne!(
                    f_search_open.version, f_before_search.version,
                    "opening search must bump BrowseProjection version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f_before_search.surface,
                    mount: f_before_search.mount,
                    version: f_before_search.version,
                    action: ACTION_OPEN_CATEGORIES,
                }));
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f_before_search.surface,
                    mount: f_before_search.mount,
                    version: f_before_search.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(h.store.chrome().sort, Sort::Name);

                h.store.set_search_text("matrix");
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }
                let f_search_text = frame.get();
                assert_ne!(
                    f_search_text.version, f_search_open.version,
                    "typing search text must bump BrowseProjection version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f_search_open.surface,
                    mount: f_search_open.mount,
                    version: f_search_open.version,
                    action: ACTION_SORT,
                }));
                h.dispose();
            })
        });
    }

    #[test]
    fn browse_controls_retire_stale_stamp_on_same_name_category_id_swap() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::ACTION_SORT;
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::{Category, Sort};
        use iptv_presentation::vod::CatalogGroup;
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let h = VodHarness::open(
                    vec![sample_movie("m-1", "Harbor Lights", "First plot.")],
                    None,
                );
                let (touch, _touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        ),
                        touch,
                    )
                });
                h.state.borrow_mut().categories = vec![Category {
                    source: 1,
                    id: "cat-a".into(),
                    name: "Action".into(),
                    adult: false,
                }];
                h.store.reload(false);
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }
                h.store.choose_category_group(CatalogGroup::Category {
                    source: 1,
                    id: "cat-a".into(),
                });
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }

                let f_cat_a = frame.get();
                assert_eq!(f_cat_a.text, "Action");
                h.state.borrow_mut().categories = vec![Category {
                    source: 1,
                    id: "cat-b".into(),
                    name: "Action".into(),
                    adult: false,
                }];
                h.store.reload(false);
                h.store.choose_category_group(CatalogGroup::Category {
                    source: 1,
                    id: "cat-b".into(),
                });
                for _ in 0..8 {
                    tokio::task::yield_now().await;
                }

                let f_cat_b = frame.get();
                assert_eq!(f_cat_b.text, "Action");
                assert_ne!(
                    f_cat_b.version, f_cat_a.version,
                    "swapping to a different category ID with the same name/index must bump version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: f_cat_a.surface,
                    mount: f_cat_a.mount,
                    version: f_cat_a.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(h.store.chrome().sort, Sort::Name);

                assert!(dispatch_browse(VodBrowseCommand {
                    surface: f_cat_b.surface,
                    mount: f_cat_b.mount,
                    version: f_cat_b.version,
                    action: ACTION_SORT,
                }));
                assert_ne!(h.store.chrome().sort, Sort::Name);
                h.dispose();
            })
        });
    }

    #[test]
    fn browse_controls_retire_stale_stamp_on_same_id_source_reload_and_busy_select() {
        use super::{BrowseModel, VodBrowseCommand, bind_browse, dispatch_browse};
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::scale::Scale;
        use crate::screens::vod_view::{ACTION_CYCLE_SOURCE, ACTION_SORT};
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };
        use iptv_core::vod::{Sort, Source};
        use nsh_core::prelude::*;

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let movie = sample_movie("m-1", "Harbor Lights", "First plot.");
                let key = movie.key.clone();
                let h = VodHarness::open(vec![movie], None);
                let (touch, touches) = VodHarness::touch_hook();
                let frame = h.owner.run(|| {
                    bind_browse(
                        0,
                        BrowseModel::mount(
                            h.store,
                            kit,
                            Scale::new(),
                            computed(move || h.covered.get()),
                        ),
                        touch,
                    )
                });
                let flush = || async {
                    for _ in 0..8 {
                        tokio::task::yield_now().await;
                    }
                };
                h.state.borrow_mut().sources = vec![Source {
                    id: 1,
                    name: "Provider".into(),
                }];
                h.store.reload(false);
                flush().await;

                // 1. Same-ID / same-name source reload bumps generation and retires stale stamps.
                let before_reload = frame.get();
                h.store.reload(false);
                flush().await;
                let after_reload = frame.get();
                assert_ne!(
                    after_reload.version, before_reload.version,
                    "reloading same-ID source must bump BrowseProjection version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: before_reload.surface,
                    mount: before_reload.mount,
                    version: before_reload.version,
                    action: ACTION_SORT,
                }));
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: before_reload.surface,
                    mount: before_reload.mount,
                    version: before_reload.version,
                    action: ACTION_CYCLE_SOURCE,
                }));
                assert_eq!(touches.get(), 0);
                assert_eq!(h.store.chrome().sort, Sort::Name);

                // 2. Starting an async detail open (busy = true, generation bumps) retires
                //    stale pre-select stamps, while a fresh stamp during busy still works
                //    (matching native browser.rs, which allows browse controls while loading).
                let (reply, pending) = futures_channel::oneshot::channel();
                h.state.borrow_mut().details_reply = Some(pending);
                h.store.select(key);
                assert!(h.store.chrome().busy);
                let while_busy = frame.get();
                assert_ne!(
                    while_busy.version, after_reload.version,
                    "starting select() must bump BrowseProjection version"
                );
                assert!(!dispatch_browse(VodBrowseCommand {
                    surface: after_reload.surface,
                    mount: after_reload.mount,
                    version: after_reload.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(touches.get(), 0);
                assert!(dispatch_browse(VodBrowseCommand {
                    surface: while_busy.surface,
                    mount: while_busy.mount,
                    version: while_busy.version,
                    action: ACTION_SORT,
                }));
                assert_eq!(touches.get(), 1);
                assert_ne!(h.store.chrome().sort, Sort::Name);

                drop(reply);
                h.finish_pending();
                flush().await;
                h.dispose();
            })
        });
    }
}
