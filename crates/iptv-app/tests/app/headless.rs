//! Headless application test wrapper with timeout scaling.
//!
//! Direct wait methods (`wait_for`, `wait_for_within`, `wait_for_gone`, and `wait_until`)
//! scale their timeout deadlines by [`crate::isolated::wait_scale`]. Methods advancing
//! simulated time (`run_for`, `wait`, `fast_forward`) remain unscaled to preserve
//! deterministic test advancement and playback timing.

use iptv_app::panic_guard::PanicGuard;
use nsh_core::PayloadValue;
use nsh_core::keymap::{KeyMatch, Keymap, Keystroke};
use nsh_core::picker::{Pick, PickedFile};
use nsh_core::{EventKind, EventPayload, KeyEvent, ROOT_ID, TextEngine};
use nsh_engine::EngineConfig;
use nsh_testing::{DragOptions, Screen};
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

/// Default timeout for playlist and guide imports in headless scenarios.
pub const IMPORT: Duration = Duration::from_secs(20);

/// The app time an import's progress loop sleeps between two reports
/// (`iptv_runtime`'s `PROGRESS_FRAME`). What the loop does once the import
/// ends (show the playlist, stop playback, keep a guide check) waits behind
/// it: wait for that with [`Headless::wait_outside_paced`] or
/// [`Headless::wait_for_import`].
pub const PROGRESS_FRAME: Duration = Duration::from_millis(100);

/// A wrapper around [`nsh_testing::Headless`] that scales scenario wait timeouts
/// and fails the test if its engine thread caught any panics.
///
/// The [`PanicGuard`] field is declared after [`nsh_testing::Headless`] so Rust
/// drops and joins the engine thread before checking recorded panics (catching
/// panics during root disposal and engine shutdown as well).
pub struct Headless(
    nsh_testing::Headless,
    bool,
    Option<Arc<Picker>>,
    bool,
    PanicGuard,
);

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

    /// Waits with a manual clock held still until `selector` resolves to an
    /// enabled press target. Invalid or ambiguous selectors fail immediately;
    /// timeouts fall through so NSH's own press reports missing/disabled state.
    fn wait_for_press_target(&mut self, selector: &str) -> Result<(), String> {
        if self.screen().press_target(selector)?.is_some() {
            return Ok(());
        }
        let immediate_err = std::cell::RefCell::new(None::<String>);
        let wait_res = self.with_paused_clock(|app| {
            app.wait_until(
                &format!("`{selector}` pressable"),
                nsh_testing::WAIT,
                |screen| match screen.press_target(selector) {
                    Ok(Some(_)) => true,
                    Ok(None) => false,
                    Err(err) => {
                        *immediate_err.borrow_mut() = Some(err);
                        true
                    }
                },
            )
        });
        if let Some(err) = immediate_err.into_inner() {
            return Err(err);
        }
        match wait_res {
            Ok(()) => Ok(()),
            Err(err) if err.contains(" never happened in ") => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// Waits with a manual clock held still until `selector` matches a visible
    /// view for `drag` / `drag_and_hold`. Invalid selectors fail immediately;
    /// timeouts fall through to NSH's own drag error.
    fn wait_for_drag_target(&mut self, selector: &str) -> Result<(), String> {
        if self.screen().matches(selector)? {
            return Ok(());
        }
        let immediate_err = std::cell::RefCell::new(None::<String>);
        let wait_res = self.with_paused_clock(|app| {
            app.wait_until(
                &format!("`{selector}` visible"),
                nsh_testing::WAIT,
                |screen| match screen.matches(selector) {
                    Ok(found) => found,
                    Err(err) => {
                        *immediate_err.borrow_mut() = Some(err);
                        true
                    }
                },
            )
        });
        if let Some(err) = immediate_err.into_inner() {
            return Err(err);
        }
        match wait_res {
            Ok(()) => Ok(()),
            Err(err) if err.contains(" never happened in ") => Ok(()),
            Err(err) => Err(err),
        }
    }

    pub fn press(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_press_target(selector)?;
        self.0.press(selector)
    }

    /// Presses `selector` immediately without waiting for it to appear or
    /// become enabled (for negative assertions and optional-control probes).
    pub fn press_now(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.0.press(selector)
    }

    pub fn long_press(&mut self, selector: &str) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_press_target(selector)?;
        self.0.long_press(selector)
    }

    pub fn wait_for_dialog(&mut self, title: &str, timeout: Duration) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        while !self
            .0
            .pending_dialog()
            .is_some_and(|dialog| dialog.title.as_deref() == Some(title))
        {
            if self.0.screen().sent(&nsh_core::Command::ExitApp) {
                return Err(self.enrich_wait_error(
                    format!("app exited before alert dialog `{title}` opened"),
                    app_start,
                ));
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Err(self.enrich_wait_error(
                    format!(
                        "alert dialog `{title}` never opened in {} ms",
                        scaled.as_millis()
                    ),
                    app_start,
                ));
            };
            self.0
                .next_change(left.min(Duration::from_millis(50)))
                .map_err(|err| self.enrich_wait_error(err, app_start))?;
        }
        Ok(())
    }

    pub fn drag(
        &mut self,
        selector: &str,
        by: nsh_core::geometry::Point<nsh_core::prelude::Points>,
    ) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_drag_target(selector)?;
        self.0.drag(selector, by, DragOptions::default())
    }

    pub fn drag_and_hold(
        &mut self,
        selector: &str,
        by: nsh_core::geometry::Point<nsh_core::prelude::Points>,
    ) -> Result<(), String> {
        self.ready_for_input()?;
        self.wait_for_drag_target(selector)?;
        self.0.drag_and_hold(selector, by, DragOptions::default())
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
        let root_id = match test_id {
            Some(id) => self
                .0
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some(id))
                .map(|node| node.id)
                .ok_or("missing mounted app root")?,
            None => self.remote_input_root()?,
        };
        self.0.step(format!("press remote {key:?}"));
        let control = self.0.engine().control();
        control.dispatch_event(
            root_id,
            EventKind::KeyDown,
            EventPayload::Key(event.clone()),
        );
        control.dispatch_event(root_id, EventKind::KeyUp, EventPayload::Key(event));
        self.0.settle();
        self.0.wait(Duration::ZERO)
    }

    /// One raw phase of a remote key as Android reports it: a key down, an
    /// auto-repeat (a key down marked `repeat`) or a release. The app takes
    /// them only after `iptv_app::use_remote_key_phases` (before start).
    /// Neither advances the clock: `run_for` between phases holds the key.
    pub fn remote_phase(&mut self, key: RemoteKey, phase: KeyPhase) -> Result<(), String> {
        self.remote_phase_with(key, phase, None, true)
    }

    /// Like [`Self::remote_phase`], with a monotonic source timestamp
    /// (`KeyEvent.timestamp`, milliseconds) as Android supplies it.
    pub fn remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: u64,
    ) -> Result<(), String> {
        self.remote_phase_with(key, phase, Some(event_ms), true)
    }

    /// Queues a timed remote key phase onto the engine without settling first,
    /// so a caller can advance the clock and exercise a timer racing a queued
    /// release.
    pub fn queue_remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: u64,
    ) -> Result<(), String> {
        self.remote_phase_with(key, phase, Some(event_ms), false)
    }

    fn remote_input_root(&self) -> Result<nsh_core::NodeId, String> {
        let nodes = self.0.screen().layout_nodes();
        nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some("remote-input-root"))
            .or_else(|| {
                nodes
                    .iter()
                    .find(|node| node.id != ROOT_ID && node.parent == ROOT_ID)
            })
            .map(|node| node.id)
            .ok_or_else(|| "missing mounted app root".to_owned())
    }

    /// Blurs the mounted app root (simulating focus loss while a hold is pending).
    pub fn remote_blur(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        let root_id = self.remote_input_root()?;
        self.0.step("remote blur");
        self.0
            .engine()
            .control()
            .dispatch_event(root_id, EventKind::Blur, EventPayload::None);
        self.0.settle();
        self.0.wait(Duration::ZERO)
    }

    fn remote_phase_with(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: Option<u64>,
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
        if let Some(event_ms) = event_ms {
            event.timestamp = event_ms as f64;
        }
        let root_id = self.remote_input_root()?;
        self.0.step(format!("remote {key:?} {phase:?}"));
        let kind = if phase == KeyPhase::Up {
            EventKind::KeyUp
        } else {
            EventKind::KeyDown
        };
        self.0
            .engine()
            .control()
            .dispatch_event(root_id, kind, EventPayload::Key(event));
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
            let root_id = self.remote_input_root()?;
            self.0.step(format!("raw key {name} {kind:?}"));
            self.0
                .engine()
                .control()
                .dispatch_event(root_id, kind, EventPayload::Key(event));
            self.0.settle();
            self.0.wait(Duration::ZERO)?;
        }
        Ok(())
    }

    pub fn back(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        self.0.back()
    }

    /// Process-wide `nsh-extra` registry shared across `Headless` instances in
    /// the same process so overlapping roots (e.g. cold-start restart tests) do
    /// not deadlock on `FakeShare`'s `FAKES_IN_USE` condvar. Tests that inspect
    /// share state (`diagnostics.rs`) run in their own `isolated!()` process.
    fn extra_registry() -> nsh_core::element::Registry {
        static EXTRA: std::sync::LazyLock<nsh_core::element::Registry> =
            std::sync::LazyLock::new(nsh_extra::registry);
        EXTRA.clone()
    }

    /// Starts the headless application runner with `config`.
    pub fn start(config: EngineConfig) -> std::io::Result<Self> {
        Self::start_with_text_engine(config, || nsh_core::ApproxTextEngine)
    }

    /// Starts the headless runner using a custom text engine.
    pub fn start_with_text_engine<M, F>(
        mut config: EngineConfig,
        factory: F,
    ) -> std::io::Result<Self>
    where
        M: TextEngine + 'static,
        F: FnOnce() -> M + Send + 'static,
    {
        config.ui_sets.push(Self::extra_registry());
        let (panics, recorder) = PanicGuard::new();
        match nsh_testing::Headless::start_with_text_engine(config, move || {
            recorder.register_current_thread();
            factory()
        }) {
            Ok(inner) => Ok(Self(inner, false, None, false, panics)),
            Err(err) => {
                let _ = panics.into_panics();
                Err(err)
            }
        }
    }

    /// Drains panics caught on this engine thread so far while continuing to
    /// watch it for later panics (including during shutdown).
    #[allow(dead_code)]
    pub fn take_panics(&mut self) -> Vec<String> {
        self.4.take_panics()
    }

    /// Shuts down the engine and returns all panics caught on its thread
    /// without asserting.
    pub fn into_panics(self) -> Vec<String> {
        let Self(inner, _, _, _, panics) = self;
        drop(inner);
        panics.into_panics()
    }

    /// Pauses a manual clock so waits and settling do not advance app time.
    pub fn pause_clock(&mut self) -> Result<(), String> {
        self.0.pause_clock()?;
        self.3 = true;
        Ok(())
    }

    /// Resumes a paused manual clock.
    pub fn resume_clock(&mut self) -> Result<(), String> {
        self.0.resume_clock()?;
        self.3 = false;
        Ok(())
    }

    /// Runs `f` with a manual clock paused, restoring its earlier paused state
    /// on every return path (errors included).
    fn with_paused_clock<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let should_pause = self.clock().is_manual() && !self.3;
        if should_pause {
            self.pause_clock()?;
        }
        let result = f(self);
        if should_pause {
            let resume = self.resume_clock();
            return result.and_then(|value| resume.map(|()| value));
        }
        result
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

    /// Checks whether the screen currently displays an exact plain text string.
    ///
    /// Rejects selector prefixes (`id:`, `text:`, `role:`, `label:`, `view:`)
    /// because [`nsh_testing::Headless::shows`] compares plain text; passing a
    /// selector always returns `false`. Use `app.screen().matches(selector).unwrap()`
    /// for selectors.
    #[track_caller]
    pub fn shows(&self, text: &str) -> bool {
        assert!(
            !["id:", "text:", "role:", "label:", "view:"]
                .iter()
                .any(|p| text.starts_with(p)),
            "`shows` compares plain text; use `screen().matches({text:?})`"
        );
        self.0.shows(text)
    }

    /// Replaces the remaining-budget timeout reported by `nsh_testing` after
    /// [`Self::answering_picks`] consumed part or all of `full` with the full
    /// wait timeout so timeout errors never report `0 ms`.
    fn rewrite_wait_timeout(err: String, reported: Duration, full: Duration) -> String {
        if reported == full {
            return err;
        }
        let from = format!(" never happened in {} ms", reported.as_millis());
        let to = format!(" never happened in {} ms", full.as_millis());
        err.replacen(&from, &to, 1)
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
            .map_err(|err| Self::rewrite_wait_timeout(err, left, timeout))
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
            .map_err(|err| Self::rewrite_wait_timeout(err, left, timeout))
            .map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Answers any file pick the app has asked for and nobody answered yet,
    /// while the manual clock is paused and bounded by `deadline`.
    fn answer_pending_picks(&mut self, deadline: Instant) -> Result<(), String> {
        let Some(picker) = self.2.clone() else {
            return Ok(());
        };
        while Instant::now() < deadline && picker.pending(self.0.screen()) {
            let Some(pick) = self.0.pending_pick() else {
                return Err("a pending pick disappeared before it could be answered".into());
            };
            let files = picker.answer(&pick);
            self.0.answer_pick(files)?;
        }
        Ok(())
    }

    /// Applies batches until `done` holds for the screen, scaled `timeout` at most.
    ///
    /// Moves a manual clock while it waits, as [`Headless::wait_for`] does,
    /// unless [`Headless::pause_clock`] holds it. To wait for a worker while a
    /// key is held or an app timer runs, use [`Headless::wait_until_fixed_clock`].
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
            .map_err(|err| Self::rewrite_wait_timeout(err, left, timeout))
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
        done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let done = std::cell::RefCell::new(done);
        let result = self.with_paused_clock(|app| {
            loop {
                if app.clock().is_manual() {
                    app.0.fast_forward(Duration::ZERO)?;
                }
                app.answer_pending_picks(deadline)?;
                if (done.borrow_mut())() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let slice = left.min(Duration::from_millis(50));
                let picker = app.2.clone();
                match app.0.wait_until(what, slice, |screen| {
                    picker.as_ref().is_some_and(|p| p.pending(screen)) || (done.borrow_mut())()
                }) {
                    Ok(()) => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                    }
                    Err(err) if err.contains(" never happened in ") => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "{what} never happened in {} ms",
                                scaled.as_millis()
                            ));
                        }
                    }
                    Err(err) => {
                        if err.contains("the app left") && (done.borrow_mut())() {
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
        });
        result.map_err(|err| self.enrich_wait_error(err, app_start))
    }

    /// Like [`Headless::wait_outside`], for state that waits behind a known
    /// app timer which may come round more than once: an import's progress
    /// loop sleeps `period` of app time between reports
    /// ([`PROGRESS_FRAME`]) before it hands over its result.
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
        if !self.clock().is_manual() {
            return self.wait_until(what, timeout, done);
        }
        self.paced(timeout, period, |app, look| {
            app.try_wait_until_fixed_clock(what, look, &done)
        })
    }

    /// Waits for an import's result at the pace of real time.
    pub fn wait_for_import(&mut self, selector: &str) -> Result<(), String> {
        let _ = self.screen().matches(selector)?;
        if !self.clock().is_manual() {
            return self.wait_for_within(selector, IMPORT);
        }
        self.wait_until_paced(selector, IMPORT, PROGRESS_FRAME, |screen| {
            screen.matches(selector).unwrap()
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
        let scale = crate::isolated::wait_scale().max(1);
        let deadline = Instant::now() + scaled;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let slice = period.min(left);
            // Inner wait helpers apply `scaled_duration` again; divide once so
            // each look lasts `slice` of real time rather than `scale * slice`.
            let unscaled_slice = (slice / scale).max(Duration::from_millis(1));
            match look(self, unscaled_slice) {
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
        done: impl FnMut() -> bool,
    ) -> Result<(), String> {
        let app_start = self.clock().now();
        let scaled = crate::isolated::scaled_duration(timeout);
        let deadline = Instant::now() + scaled;
        let clock_end = self
            .clock()
            .is_manual()
            .then(|| self.clock().now() + scaled);
        let done = std::cell::RefCell::new(done);
        let result = self.with_paused_clock(|app| {
            loop {
                app.answer_pending_picks(deadline)?;
                if (done.borrow_mut())() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let clock_left = clock_end
                    .map(|end| end.saturating_duration_since(app.clock().now()))
                    .unwrap_or(Duration::ZERO);
                if !clock_left.is_zero() {
                    app.0.run_for(clock_left.min(nsh_core::time::FRAME))?;
                    app.answer_pending_picks(deadline)?;
                    if (done.borrow_mut())() {
                        return Ok(());
                    }
                    if app.0.screen().sent(&nsh_core::Command::ExitApp) {
                        return Err(format!("{what} never happened: app exited"));
                    }
                    continue;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let slice = left.min(Duration::from_millis(50));
                let picker = app.2.clone();
                match app.0.wait_until(what, slice, |screen| {
                    picker.as_ref().is_some_and(|p| p.pending(screen)) || (done.borrow_mut())()
                }) {
                    Ok(()) => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                    }
                    Err(err) if err.contains(" never happened in ") => {
                        if (done.borrow_mut())() {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "{what} never happened in {} ms",
                                scaled.as_millis()
                            ));
                        }
                    }
                    Err(err) => {
                        if err.contains("the app left") && (done.borrow_mut())() {
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
        });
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
        let result = self.with_paused_clock(|app| {
            loop {
                app.0.fast_forward(Duration::ZERO)?;
                app.answer_pending_picks(deadline)?;
                if done(app.screen()) {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{what} never happened in {} ms",
                        scaled.as_millis()
                    ));
                }
                let left = deadline.saturating_duration_since(Instant::now());
                let slice = left.min(Duration::from_millis(50));
                let picker = app.2.clone();
                match app.0.wait_until(what, slice, |screen| {
                    done(screen) || picker.as_ref().is_some_and(|p| p.pending(screen))
                }) {
                    Ok(()) => {
                        if done(app.screen()) {
                            return Ok(());
                        }
                    }
                    Err(err) if err.contains(" never happened in ") => {
                        if done(app.screen()) {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "{what} never happened in {} ms",
                                scaled.as_millis()
                            ));
                        }
                    }
                    Err(err) => {
                        if err.contains("the app left") && done(app.screen()) {
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
        });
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

#[cfg(test)]
mod panic_guard_tests {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        time::Duration,
    };

    use nsh_core::{
        element::{Root, effect, signal},
        prelude::*,
        time::Clock,
    };
    use nsh_engine::EngineConfig;

    use super::Headless;

    #[component]
    fn HandlerPanicApp() -> impl IntoElement {
        view().child(text("Trigger panic").on_press(|| panic!("deliberate app handler panic")))
    }

    #[component]
    fn EffectPanicApp() -> impl IntoElement {
        let trigger = signal(false);
        effect(move || {
            if trigger.get() {
                panic!("deliberate app effect panic");
            }
        });
        view().child(text("Trigger effect").on_press(move || trigger.set(true)))
    }

    #[component]
    fn TimerPanicApp() -> impl IntoElement {
        let _timer = set_timeout(Duration::from_millis(50), || {
            panic!("deliberate app timer panic");
        });
        view().child(text("Timer armed"))
    }

    #[component]
    fn ShutdownPanicApp() -> impl IntoElement {
        nsh_core::element::desktop::on_app_quit(|| {
            panic!("deliberate app shutdown panic");
            #[allow(unreachable_code)]
            async {}
        });
        view().child(text("Shutdown armed"))
    }

    #[component]
    fn CleanApp() -> impl IntoElement {
        view().child(text("All good"))
    }

    fn panic_text(err: Box<dyn std::any::Any + Send>) -> String {
        err.downcast_ref::<String>()
            .cloned()
            .or_else(|| err.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default()
    }

    #[test]
    fn app_headless_fails_on_caught_handler_panic() {
        let err = catch_unwind(AssertUnwindSafe(|| {
            let mut app =
                Headless::start(EngineConfig::new(Root::of::<HandlerPanicApp>())).unwrap();
            app.wait_for("text:Trigger panic").unwrap();
            app.press("text:Trigger panic").unwrap();
        }))
        .expect_err("handler panic must fail when Headless drops");
        let msg = panic_text(err);
        assert!(
            msg.contains("deliberate app handler panic"),
            "unexpected panic message: {msg}"
        );
    }

    #[test]
    fn app_headless_fails_on_caught_effect_panic() {
        let err = catch_unwind(AssertUnwindSafe(|| {
            let mut app = Headless::start(EngineConfig::new(Root::of::<EffectPanicApp>())).unwrap();
            app.wait_for("text:Trigger effect").unwrap();
            app.press("text:Trigger effect").unwrap();
        }))
        .expect_err("effect panic must fail when Headless drops");
        let msg = panic_text(err);
        assert!(
            msg.contains("deliberate app effect panic"),
            "unexpected panic message: {msg}"
        );
    }

    #[test]
    fn app_headless_fails_on_caught_timer_panic() {
        let err = catch_unwind(AssertUnwindSafe(|| {
            let mut config = EngineConfig::new(Root::of::<TimerPanicApp>());
            config.clock = Clock::manual(std::time::SystemTime::now());
            let mut app = Headless::start(config).unwrap();
            app.wait_for("text:Timer armed").unwrap();
            app.run_for(Duration::from_millis(100)).unwrap();
        }))
        .expect_err("timer panic must fail when Headless drops");
        let msg = panic_text(err);
        assert!(
            msg.contains("deliberate app timer panic"),
            "unexpected panic message: {msg}"
        );
    }

    #[test]
    fn app_headless_fails_on_caught_shutdown_panic() {
        let err = catch_unwind(AssertUnwindSafe(|| {
            let mut app =
                Headless::start(EngineConfig::new(Root::of::<ShutdownPanicApp>())).unwrap();
            app.wait_for("text:Shutdown armed").unwrap();
        }))
        .expect_err("shutdown cleanup panic must fail when Headless drops");
        let msg = panic_text(err);
        assert!(
            msg.contains("deliberate app shutdown panic"),
            "unexpected panic message: {msg}"
        );
    }

    #[test]
    fn app_headless_isolates_caught_panics_between_two_apps() {
        let mut clean = Headless::start(EngineConfig::new(Root::of::<CleanApp>())).unwrap();
        let mut panicking =
            Headless::start(EngineConfig::new(Root::of::<HandlerPanicApp>())).unwrap();
        clean.wait_for("text:All good").unwrap();
        panicking.wait_for("text:Trigger panic").unwrap();
        panicking.press("text:Trigger panic").unwrap();

        let caught = panicking.into_panics();
        assert_eq!(caught.len(), 1, "expected one panic: {caught:?}");
        assert!(
            caught[0].contains("deliberate app handler panic"),
            "unexpected panic message: {:?}",
            caught
        );
        // Dropping `clean` must succeed with zero panics recorded for its thread.
        drop(clean);
    }

    #[test]
    fn app_headless_does_not_double_panic_when_test_already_unwinding() {
        let err = catch_unwind(AssertUnwindSafe(|| {
            let mut app =
                Headless::start(EngineConfig::new(Root::of::<HandlerPanicApp>())).unwrap();
            app.wait_for("text:Trigger panic").unwrap();
            app.press("text:Trigger panic").unwrap();
            panic!("outer test failure");
        }))
        .expect_err("outer test panic should unwind without aborting");
        let msg = panic_text(err);
        assert!(
            msg.contains("outer test failure"),
            "expected outer panic to remain intact: {msg}"
        );
    }
}
