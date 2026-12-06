//! Headless application test wrapper with timeout scaling.
//!
//! Direct wait methods (`wait_for`, `wait_for_within`, `wait_for_gone`, and `wait_until`)
//! scale their timeout deadlines by [`crate::isolated::wait_scale`]. Methods advancing
//! simulated time (`run_for`, `wait`, `fast_forward`) remain unscaled to preserve
//! deterministic test advancement and playback timing.

use nsh_core::PayloadValue;
use nsh_core::keymap::{KeyMatch, Keymap, Keystroke};
use nsh_core::picker::{Pick, PickedFile};
use nsh_core::{EventKind, EventPayload, KeyEvent, ROOT_ID, TextEngine};
use nsh_engine::EngineConfig;
use nsh_testing::{PumpClock, PumpStatus, Screen};
use nsh_tv::RemoteKey;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A raw remote key phase ([`Headless::remote_phase`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    Down,
    Repeat,
    Up,
}

/// A wrapper around [`nsh_testing::Headless`] that scales scenario wait timeouts.
pub struct Headless(nsh_testing::Headless, bool, Option<Arc<Picker>>);

/// What the user picks for a pick the app asks for ([`Headless::on_pick`]).
type PickHandler = Box<dyn FnMut(&Pick) -> Vec<PickedFile> + Send>;

/// The files the user picks ([`Headless::on_pick`]), and how many picks they
/// answered.
pub struct Picker {
    handler: Mutex<PickHandler>,
    answered: AtomicUsize,
}

impl Picker {
    fn answer(&self, pick: &Pick) -> Vec<PickedFile> {
        self.answered.fetch_add(1, Ordering::SeqCst);
        (self.handler.lock().unwrap_or_else(|e| e.into_inner()))(pick)
    }

    /// A pick the app asked for that nobody answered yet.
    fn pending(&self, screen: &Screen) -> bool {
        screen.picks().len() > self.answered.load(Ordering::SeqCst)
    }
}

const TRANSIENT_CONTROL_IDS: &[&str] = &[
    "startup-splash",
    "play-bar-layer",
    "player-panels",
    "player-top-bar",
    "player-controls",
    "player-actions",
    "player-banner",
    "player-card",
    "chooser-items",
    "menu-layer",
    "description-layer",
    "channel-list-layer",
    "multiview-picker",
    "multiview-menu",
    "settings-layer",
    "settings-screen",
    "settings-editor",
    "playlists-screen",
    "playlists-task",
    "parental-layer",
    "quit-confirm",
    "swipe-preview",
    "keep-picture-mode",
    "favorites-editor",
    "search-screen",
    "vod-screen",
    "app-update-panel",
    "app-update-notice",
    "play-bar-airplay-picker",
    "store-startup-failure",
    "store-recovery-confirm-fresh",
    "remote-editor-screen",
    "organization-screen",
    "custom-groups-screen",
    "guide-sources-screen",
    "guide-inspection-screen",
    "guide-repair-screen",
    "recording-delete-confirmation",
];

fn mounted_transient_controls(screen: &Screen) -> Vec<&'static str> {
    let nodes = screen.layout_nodes();
    TRANSIENT_CONTROL_IDS
        .iter()
        .copied()
        .filter(|target| {
            nodes
                .iter()
                .any(|node| node.test_id.as_deref() == Some(*target))
        })
        .collect()
}

pub(crate) fn format_wait_diagnostics(
    is_manual_clock: bool,
    app_time_moved: Duration,
    mounted_controls: &[&str],
) -> String {
    let clock_kind = if is_manual_clock { "manual" } else { "system" };
    let controls = if mounted_controls.is_empty() {
        "none".to_owned()
    } else {
        mounted_controls.join(", ")
    };
    format!(
        "clock={clock_kind}, app_time_moved={} ms, mounted_controls=[{controls}]",
        app_time_moved.as_millis()
    )
}

impl Headless {
    fn wait_diagnostics(&self, app_start: nsh_core::time::Instant) -> String {
        let moved = self.clock().now().saturating_duration_since(app_start);
        let mounted = mounted_transient_controls(self.screen());
        format_wait_diagnostics(self.clock().is_manual(), moved, &mounted)
    }

    fn enrich_wait_error(&self, err: String, app_start: nsh_core::time::Instant) -> String {
        format!("{err} ({})", self.wait_diagnostics(app_start))
    }

    /// Observe initial mounts normally, but wait for the splash before input.
    fn ready_for_input(&mut self) -> Result<(), String> {
        if !self.1 {
            self.wait_until("initial app frame", Duration::from_secs(20), |screen| {
                !screen.layout_nodes().is_empty()
            })?;
            self.wait_for_gone("id:startup-splash", Duration::from_secs(20))?;
            self.1 = true;
        }
        Ok(())
    }

    pub fn press(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.0.press(selector)
    }

    /// Open groups through the retained navigation, corner Back or keyboard route.
    pub fn open_guide_groups(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        if self.screen().layout_nodes().iter().any(|node| {
            node.test_id.as_deref() == Some("guide-groups") && node.bounds.size.width.0 > 0.0
        }) {
            // Live TV is the second rail destination in every language. It
            // restores group focus and activates the main window without tuning.
            return self.press("id:navigation-rail >> role:tab >> nth=1");
        }
        let back = "id:guide-corner-back >> label:Groups";
        if self.screen().matches(back)? {
            self.press(back)
        } else {
            self.press_key("tab")
        }
    }

    /// Settings → Playlists (the rail's Settings, then its Playlists page):
    /// every stored playlist with its check box, then adding, refreshing
    /// and ordering them. The playlists replaced the rail's own entry.
    pub fn open_settings_playlists(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        let page = "id:settings-content >> role:tab[Playlists]";
        if !self.screen().matches(page)? {
            let item = "id:navigation-rail >> label:Settings";
            if !self.screen().matches(item)? {
                self.open_guide_groups()?;
                self.wait_for(item)?;
            }
            self.press(item)?;
            self.wait_for(page)?;
        }
        self.press(page)?;
        // Its rows: the playlists first (many push the commands below).
        self.wait_until("the Playlists page", Duration::from_secs(5), |screen| {
            screen
                .matches("id:settings-content >> text:Add a playlist")
                .unwrap_or(false)
                || screen
                    .matches("id:settings-content >> role:checkbox")
                    .unwrap_or(false)
        })
    }

    /// Open a source's full management controls in Settings → Playlists.
    pub fn open_playlist_actions(&mut self, name: &str) -> Result<(), String> {
        if !self.screen().matches("id:playlists-screen")? {
            self.open_settings_playlists()?;
            let manage = "id:settings-content >> text:Manage playlists";
            if !self.screen().matches(manage)? {
                self.press_key("right")?;
                while !self.screen().matches(manage)? {
                    let previous = self.panel_texts("settings-content");
                    self.press_key("pagedown")?;
                    if previous == self.panel_texts("settings-content") {
                        break;
                    }
                }
            }
            self.press(manage)?;
        }
        let list = "id:playlists-list";
        let source = format!("{list} >> text:{name}");
        self.wait_for(list)?;
        if !self.screen().matches(&source)? {
            let half_page = self
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("playlists-list"))
                .map(|node| nsh_core::prelude::px(node.bounds.size.height.0 / 2.0))
                .ok_or_else(|| "the playlist picker has no scroll viewport".to_owned())?;
            while !self.screen().matches(&source)? {
                self.0
                    .scroll(list, half_page)
                    .map_err(|err| format!("could not find playlist {name}: {err}"))?;
            }
        }
        self.press(&source)?;
        self.wait_for("id:playlist-actions-list")
    }

    pub fn panel_texts(&self, panel_id: &str) -> Vec<String> {
        let nodes = self.screen().layout_nodes();
        let Some(panel) = nodes
            .iter()
            .find(|n| n.test_id.as_deref() == Some(panel_id))
            .map(|n| n.id)
        else {
            return Vec::new();
        };
        let parent: std::collections::HashMap<_, _> =
            nodes.iter().map(|n| (n.id, n.parent)).collect();
        let inside = |mut id| {
            while let Some(&up) = parent.get(&id) {
                if up == panel {
                    return true;
                }
                id = up;
            }
            false
        };
        let mut found: Vec<(String, f32)> = nodes
            .iter()
            .filter(|n| inside(n.id))
            .filter_map(|n| Some((n.text.as_ref()?.text.text.to_string(), n.bounds.origin.y.0)))
            .collect();
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        found.into_iter().map(|t| t.0).collect()
    }

    /// Closes the settings (after a playlist's task there ended): their
    /// Close button where shown, else Back until they are gone.
    pub fn close_settings(&mut self) -> Result<(), String> {
        self.wait_for_gone("id:playlists-task", Duration::from_secs(10))?;
        let close = "id:settings-content >> text:Close";
        if self.screen().matches(close)? {
            self.press(close)?;
        } else {
            for _ in 0..3 {
                if !self.screen().matches("id:settings-screen")? {
                    break;
                }
                self.back()?;
            }
        }
        self.wait_for_gone("id:settings-screen", Duration::from_secs(5))
    }

    pub fn play_bar_option(&mut self, name: &str) -> Result<(), String> {
        let direct = format!("id:play-bar-layer >> label:{name}");
        if self.screen().matches(&direct)? {
            return self.press(&direct);
        }
        self.press("id:play-bar-more")?;
        self.press(&format!("id:chooser-items >> text:{name}"))
    }

    pub fn press_key(&mut self, key: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.0.press_key(key)
    }

    /// Auto-repeat a named shortcut in the main window, outside text input.
    /// Match the latest observed `MountItem::Keymap` and dispatch the public
    /// binding as native hosts do; `press_key` is always a fresh press.
    pub fn repeat_key_binding(&mut self, key: &str, keymap: &Keymap) -> Result<KeyMatch, String> {
        self.ready_for_input()?;
        let stroke = Keystroke::parse_with(key, false).map_err(|e| e.to_string())?;
        let found = keymap.find(stroke, false, true);
        self.0
            .step(format!("repeat named shortcut {key}: {found:?}"));
        if let Some(id) = found.fired() {
            self.engine().control().dispatch_event(
                ROOT_ID,
                EventKind::KeyCommand,
                EventPayload::Value(PayloadValue::Number(f64::from(id))),
            );
        }
        self.0.settle();
        self.0.wait(Duration::ZERO)?;
        Ok(found)
    }

    /// Deliver a hardware-only remote key through the mounted raw listener.
    /// NSH's simulated keyboard accepts named keystrokes only.
    pub fn press_remote(&mut self, key: RemoteKey) -> Result<(), String> {
        self.press_remote_in(key, None)
    }

    /// Route a remote event to the app root or a specific auxiliary root.
    pub fn press_remote_in(&mut self, key: RemoteKey, test_id: Option<&str>) -> Result<(), String> {
        self.ready_for_input()?;
        let mut event = KeyEvent::default();
        if let Some(transported) = nsh_tv::transport::TABLE
            .iter()
            .find(|entry| entry.key == key)
        {
            event.code = transported.dom_code.into();
        } else {
            event.key = match key {
                RemoteKey::Back => "GoBack",
                RemoteKey::Menu => "ContextMenu",
                RemoteKey::Stop => "MediaStop",
                RemoteKey::Play => "MediaPlay",
                RemoteKey::Pause => "MediaPause",
                RemoteKey::PlayPause => "MediaPlayPause",
                _ => return Err(format!("missing raw event for {key:?}")),
            }
            .into();
        }
        let root = self
            .0
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| match test_id {
                Some(id) => node.test_id.as_deref() == Some(id),
                None => node.id != ROOT_ID && node.parent == ROOT_ID,
            })
            .ok_or("missing mounted app root")?;
        self.0.step(format!("press remote {key:?}"));
        let control = self.0.engine().control();
        control.dispatch_event(
            root.id,
            EventKind::KeyDown,
            EventPayload::Key(event.clone()),
        );
        control.dispatch_event(root.id, EventKind::KeyUp, EventPayload::Key(event));
        self.0.settle();
        self.0.wait(Duration::ZERO)
    }

    /// One raw phase of a remote key as Android reports it: a key down, an
    /// auto-repeat (a key down marked `repeat`) or a release. The app takes
    /// them only after `iptv_app::use_remote_key_phases` (before start).
    /// Neither advances the clock: `run_for` between phases holds the key.
    pub fn remote_phase(&mut self, key: RemoteKey, phase: KeyPhase) -> Result<(), String> {
        self.remote_phase_with(key, phase, None, false, true)
    }

    /// Like [`Self::remote_phase`], with monotonic source timestamps
    /// `(down_time_ms, event_time_ms)` as Android's `KeyEvent` supplies them.
    pub fn remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        down_ms: u64,
        event_ms: u64,
    ) -> Result<(), String> {
        self.remote_phase_with(key, phase, Some((down_ms, event_ms)), false, true)
    }

    /// Queues a timed remote key phase onto the engine without settling first,
    /// so a caller can advance the clock and exercise a timer racing a queued
    /// release.
    pub fn queue_remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        down_ms: u64,
        event_ms: u64,
    ) -> Result<(), String> {
        self.remote_phase_with(key, phase, Some((down_ms, event_ms)), false, false)
    }

    /// A cancelled key release (`FLAG_CANCELED` or `keyReset`), carrying its
    /// source timestamps when supplied.
    pub fn remote_cancel(
        &mut self,
        key: RemoteKey,
        down_ms: u64,
        event_ms: u64,
    ) -> Result<(), String> {
        self.remote_phase_with(key, KeyPhase::Up, Some((down_ms, event_ms)), true, true)
    }

    /// Blurs the mounted app root (simulating focus loss while a hold is pending).
    pub fn remote_blur(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        let root = self
            .0
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.id != ROOT_ID && node.parent == ROOT_ID)
            .ok_or("missing mounted app root")?;
        self.0.step("remote blur");
        self.0
            .engine()
            .control()
            .dispatch_event(root.id, EventKind::Blur, EventPayload::None);
        self.0.settle();
        self.0.wait(Duration::ZERO)
    }

    fn remote_phase_with(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        source: Option<(u64, u64)>,
        cancelled: bool,
        settle: bool,
    ) -> Result<(), String> {
        self.ready_for_input()?;
        let mut event = KeyEvent::default();
        let name = match key {
            RemoteKey::Up => "ArrowUp",
            RemoteKey::Down => "ArrowDown",
            RemoteKey::Left => "ArrowLeft",
            RemoteKey::Right => "ArrowRight",
            RemoteKey::Ok => "Enter",
            RemoteKey::Menu => "ContextMenu",
            RemoteKey::PlayPause => "MediaPlayPause",
            RemoteKey::Pause => "MediaPause",
            RemoteKey::Previous => "MediaTrackPrevious",
            RemoteKey::Back => "GoBack",
            RemoteKey::Digit(d) => ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"][d as usize],
            _ => nsh_tv::transport::TABLE
                .iter()
                .find(|entry| entry.key == key)
                .map(|entry| entry.dom_code)
                .ok_or_else(|| format!("missing raw phase event for {key:?}"))?,
        };
        event.key = if nsh_tv::transport::TABLE
            .iter()
            .any(|entry| entry.key == key)
        {
            "Unidentified"
        } else {
            name
        }
        .into();
        event.code = match key {
            RemoteKey::Digit(d) => format!("Digit{d}").into(),
            _ => name.into(),
        };
        event.repeat = phase == KeyPhase::Repeat;
        if let Some((down_ms, event_ms)) = source {
            event.down_time_ms = Some(down_ms);
            event.event_time_ms = Some(event_ms);
        }
        event.cancelled = cancelled;
        let root = self
            .0
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.id != ROOT_ID && node.parent == ROOT_ID)
            .ok_or("missing mounted app root")?;
        self.0.step(format!("remote {key:?} {phase:?}"));
        let kind = if phase == KeyPhase::Up {
            EventKind::KeyUp
        } else {
            EventKind::KeyDown
        };
        self.0
            .engine()
            .control()
            .dispatch_event(root.id, kind, EventPayload::Key(event));
        if settle {
            self.0.settle();
            self.0.wait(Duration::ZERO)?;
        }
        Ok(())
    }

    /// A quick tap of a remote key: down and up at the same instant.
    pub fn remote_tap(&mut self, key: RemoteKey) -> Result<(), String> {
        self.remote_phase(key, KeyPhase::Down)?;
        self.remote_phase(key, KeyPhase::Up)
    }

    /// A quick tap of a raw DOM key name (e.g. `"PageUp"`, `"PageDown"`)
    /// through the mounted raw key listener.
    pub fn raw_key_tap(&mut self, name: &'static str) -> Result<(), String> {
        for kind in [EventKind::KeyDown, EventKind::KeyUp] {
            self.ready_for_input()?;
            let mut event = KeyEvent::default();
            event.key = name.into();
            event.code = name.into();
            let root = self
                .0
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.id != ROOT_ID && node.parent == ROOT_ID)
                .ok_or("missing mounted app root")?;
            self.0.step(format!("raw key {name} {kind:?}"));
            self.0
                .engine()
                .control()
                .dispatch_event(root.id, kind, EventPayload::Key(event));
            self.0.settle();
            self.0.wait(Duration::ZERO)?;
        }
        Ok(())
    }

    pub fn back(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        self.0.back()
    }

    /// Starts the headless application runner with `config`.
    pub fn start(config: EngineConfig) -> std::io::Result<Self> {
        nsh_testing::Headless::start(config).map(|inner| Self(inner, false, None))
    }

    /// Starts the headless application runner opening `url`.
    pub fn start_with_link(config: EngineConfig, url: &str) -> std::io::Result<Self> {
        nsh_testing::Headless::start_with_link(config, url).map(|inner| Self(inner, false, None))
    }

    /// Starts the headless runner using a custom text engine.
    pub fn start_with_text_engine<M, F>(config: EngineConfig, factory: F) -> std::io::Result<Self>
    where
        M: TextEngine + 'static,
        F: FnOnce() -> M + Send + 'static,
    {
        nsh_testing::Headless::start_with_text_engine(config, factory)
            .map(|inner| Self(inner, false, None))
    }

    /// The user picks the files `handler` returns whenever the app asks
    /// (`Picker.pickFiles`), as [`nsh_testing::Headless::on_pick`]. A step
    /// answers only a pick asked for before it settles, and the app asks from
    /// a task that may run later; the waits below answer such a late pick.
    pub fn on_pick(&mut self, handler: impl FnMut(&Pick) -> Vec<PickedFile> + Send + 'static) {
        let picker = Arc::new(Picker {
            handler: Mutex::new(Box::new(handler)),
            // Picks asked for before this one were answered already.
            answered: AtomicUsize::new(self.0.picks().len()),
        });
        let steps = picker.clone();
        self.0.on_pick(move |pick| steps.answer(pick));
        self.2 = Some(picker);
    }

    /// Waits up to `timeout` for `done`, answering every pick the app asks
    /// for meanwhile ([`Headless::on_pick`]). The time left: the caller's own
    /// wait then checks `done` (and reports it) as it would have.
    fn answering_picks(&mut self, timeout: Duration, done: impl Fn(&Screen) -> bool) -> Duration {
        let Some(picker) = self.2.clone() else {
            return timeout;
        };
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let waited = self
                .0
                .wait_until("a pick or the condition", left, |screen| {
                    picker.pending(screen) || done(screen)
                });
            if waited.is_err() || !picker.pending(self.0.screen()) {
                return deadline.saturating_duration_since(Instant::now());
            }
            let Some(pick) = self.0.pending_pick() else {
                return deadline.saturating_duration_since(Instant::now());
            };
            let files = picker.answer(&pick);
            if self.0.answer_pick(files).is_err() {
                return deadline.saturating_duration_since(Instant::now());
            }
        }
    }

    /// The step `waitFor(<selector>)`: applies batches until a view on
    /// screen matches `selector`, waiting scaled [`nsh_testing::WAIT`] at most.
    pub fn wait_for(&mut self, selector: &str) -> Result<(), String> {
        self.wait_for_within(selector, nsh_testing::WAIT)
    }

    /// [`Headless::wait_for`], waiting scaled `timeout` at most.
    pub fn wait_for_within(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        let app_start = self.clock().now();
        let timeout = crate::isolated::scaled_duration(timeout);
        let left = self.answering_picks(timeout, |screen| screen.matches(selector).unwrap_or(true));
        self.0
            .wait_for_within(selector, left)
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// The step `waitFor(<selector>, gone)`: applies batches until no view
    /// on screen matches `selector`, waiting scaled `timeout` at most.
    pub fn wait_for_gone(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        let app_start = self.clock().now();
        let timeout = crate::isolated::scaled_duration(timeout);
        let left =
            self.answering_picks(timeout, |screen| !screen.matches(selector).unwrap_or(false));
        self.0
            .wait_for_gone(selector, left)
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Answers any file pick the app has asked for and nobody answered yet,
    /// without entering the settling loop (so a manual clock stays fixed) and
    /// bounded by `deadline`. Returns whether the app exited while draining.
    fn answer_pending_picks(&mut self, deadline: Instant) -> Result<bool, String> {
        let Some(picker) = self.2.clone() else {
            return Ok(false);
        };
        while Instant::now() < deadline && picker.pending(self.0.screen()) {
            let Some(pick) = self.0.pending_pick() else {
                return Err("a pending pick disappeared before it could be answered".into());
            };
            let files = picker.answer(&pick);
            self.0.dispatch_pick(files)?;
            if self.0.catch_up_until(deadline)? == PumpStatus::Exited {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Applies batches until `done` holds for the screen, scaled `timeout` at most.
    pub fn wait_until(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let timeout = crate::isolated::scaled_duration(timeout);
        let left = self.answering_picks(timeout, &done);
        self.0
            .wait_until(what, left, done)
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Waits until `done`, which reads state outside the screen (a database
    /// row, a mock server's requests, a native fake), scaled `timeout` at
    /// most; the app runs meanwhile. Unlike [`Headless::wait_until`], which
    /// looks again only when the app sends a batch (so an idle screen would
    /// wait out the whole timeout), this looks again at least every 50 ms.
    ///
    /// On a manual clock, the clock stays fixed so real-thread latency cannot
    /// push app timers (such as the play bar's auto-hide) ahead of the awaited
    /// work. Use [`Headless::wait_outside_advancing`] only when the awaited
    /// event itself requires an app timer to fire.
    pub fn wait_outside(
        &mut self,
        what: &str,
        timeout: Duration,
        mut done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let result = (|| -> Result<(), String> {
            loop {
                let exited = self.0.catch_up_until(deadline)? == PumpStatus::Exited
                    || self.answer_pending_picks(deadline)?;
                if done() {
                    return Ok(());
                }
                if exited {
                    return Err(format!("{what} never happened: the app left"));
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let slice_deadline = deadline.min(Instant::now() + Duration::from_millis(50));
                if self.0.pump_until(slice_deadline, PumpClock::Fixed)? == PumpStatus::Exited {
                    if done() {
                        return Ok(());
                    }
                    return Err(format!("{what} never happened: the app left"));
                }
            }
        })();
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Like [`Headless::wait_outside`], for state that waits behind a known
    /// app timer which may come round more than once: an import's progress
    /// loop sleeps `period` of app time between reports
    /// (`cov_data::PROGRESS_FRAME`) before it hands over its result.
    ///
    /// Looks with the clock fixed for `period` of real time; only when that
    /// look ends without `done` does a manual clock move by `period`. App
    /// time therefore never runs ahead of real time, so the scenario's other
    /// timers (toasts, the play bar's auto-hide) fire no sooner than they
    /// would for a user. Scaled `timeout` of real time at most.
    pub fn wait_outside_paced(
        &mut self,
        what: &str,
        timeout: Duration,
        period: Duration,
        mut done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        self.paced(timeout, period, |app, look| {
            app.wait_outside(what, look, &mut done)
        })
    }

    /// [`Headless::wait_outside_paced`] for a predicate that also reads the
    /// screen.
    pub fn wait_until_paced(
        &mut self,
        what: &str,
        timeout: Duration,
        period: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        self.paced(timeout, period, |app, look| {
            app.try_wait_until_fixed_clock(what, look, &done)
        })
    }

    /// Runs fixed-clock `look`s of `period` until one succeeds, moving a
    /// manual clock by `period` after each that timed out; scaled `timeout`
    /// of real time at most. Any other failure ends the wait.
    fn paced(
        &mut self,
        timeout: Duration,
        period: Duration,
        mut look: impl FnMut(&mut Self, Duration) -> Result<(), String>,
    ) -> Result<(), String> {
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match look(self, period.min(left)) {
                Ok(()) => return Ok(()),
                Err(err) if !err.contains(" never happened in ") => return Err(err),
                Err(err) if Instant::now() >= deadline => {
                    return Err(format!(
                        "{err}; paced by {} ms for {} ms in all",
                        period.as_millis(),
                        scaled.as_millis()
                    ));
                }
                Err(_) => {}
            }
            if self.clock().is_manual() {
                self.run_for(period)?;
            }
        }
    }

    /// Like [`Headless::wait_outside`], but on a manual clock advances app
    /// time one display frame per look (up to scaled `timeout`), then pumps
    /// with the clock fixed for the rest of its real-time budget so app timers
    /// such as retry backoffs can fire while waiting without spinning past the
    /// deadline or after the app exits.
    pub fn wait_outside_advancing(
        &mut self,
        what: &str,
        timeout: Duration,
        mut done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let clock_end = self
            .clock()
            .is_manual()
            .then(|| self.clock().now() + scaled);
        let result = (|| -> Result<(), String> {
            loop {
                let exited = self.0.catch_up_until(deadline)? == PumpStatus::Exited
                    || self.answer_pending_picks(deadline)?;
                if done() {
                    return Ok(());
                }
                if exited {
                    return Err(format!("{what} never happened: the app left"));
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                // The clock shows every move asked for so far: NSH withdraws
                // one that missed its slice's deadline (or finishes it within
                // the slice, else fails the run), so none is still queued to
                // land later, under a fixed-clock step.
                let clock_left = clock_end
                    .map(|end| end.saturating_duration_since(self.clock().now()))
                    .unwrap_or(Duration::ZERO);
                let mode = if !clock_left.is_zero() {
                    PumpClock::Advance(clock_left)
                } else {
                    PumpClock::Fixed
                };
                let slice_deadline = deadline.min(Instant::now() + Duration::from_millis(50));
                if self.0.pump_until(slice_deadline, mode)? == PumpStatus::Exited {
                    if done() {
                        return Ok(());
                    }
                    return Err(format!("{what} never happened: the app left"));
                }
            }
        })();
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Applies batches and pumps work from other threads while leaving a manual
    /// clock fixed, bounded by scaled `timeout`.
    ///
    /// Reports app errors, app exit, and failed pick answers immediately
    /// instead of spinning. Use this for screen waits on worker results or
    /// transient controls where advancing app time could fire unrelated timers.
    pub fn try_wait_until_fixed_clock(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        assert!(
            self.clock().is_manual(),
            "fixed-clock wait requires a manual clock"
        );
        let app_start = self.clock().now();
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let result = (|| -> Result<(), String> {
            loop {
                let exited = self.0.catch_up_until(deadline)? == PumpStatus::Exited
                    || self.answer_pending_picks(deadline)?;
                if done(self.screen()) {
                    return Ok(());
                }
                if exited {
                    return Err(format!("{what} never happened: the app left"));
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let slice_deadline = deadline.min(Instant::now() + Duration::from_millis(50));
                if self.0.pump_until(slice_deadline, PumpClock::Fixed)? == PumpStatus::Exited {
                    if done(self.screen()) {
                        return Ok(());
                    }
                    return Err(format!("{what} never happened: the app left"));
                }
            }
        })();
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Like [`Headless::wait_for`], but holds a manual clock fixed while
    /// waiting for `selector` to appear.
    pub fn wait_for_fixed_clock(&mut self, selector: &str) -> Result<(), String> {
        self.wait_for_within_fixed_clock(selector, nsh_testing::WAIT)
    }

    /// Like [`Headless::wait_for_within`], but holds a manual clock fixed while
    /// waiting for `selector` to appear.
    pub fn wait_for_within_fixed_clock(
        &mut self,
        selector: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.screen().matches(selector)?;
        self.0.step(format!("waitForFixed({selector})"));
        self.try_wait_until_fixed_clock(&format!("`{selector}` showing"), timeout, |s| {
            s.matches(selector) == Ok(true)
        })
    }

    /// Like [`Headless::wait_for_gone`], but holds a manual clock fixed while
    /// waiting for `selector` to disappear.
    pub fn wait_for_gone_fixed_clock(
        &mut self,
        selector: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.screen().matches(selector)?;
        self.0.step(format!("waitForFixed({selector}, gone)"));
        self.try_wait_until_fixed_clock(&format!("`{selector}` gone"), timeout, |s| {
            s.matches(selector) == Ok(false)
        })
    }

    /// Pumps work from other threads while leaving the manual clock fixed.
    #[track_caller]
    pub fn wait_until_fixed_clock(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) {
        if let Err(err) = self.try_wait_until_fixed_clock(what, timeout, done) {
            panic!("{err}");
        }
    }
}

impl Deref for Headless {
    type Target = nsh_testing::Headless;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Headless {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
