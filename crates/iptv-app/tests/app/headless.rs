//! App-specific headless test helpers built as an extension trait on
//! [`iptv_test_headless::Headless`].

pub use iptv_test_headless::{
    FROZEN_CLOCK_ADVICE, Headless, IMPORT, PROGRESS_FRAME, add_frozen_clock_note,
    format_frozen_clock_note, format_wait_diagnostics,
};

use nsh_core::PayloadValue;
use nsh_core::keymap::{KeyMatch, Keymap, Keystroke};
use nsh_core::{EventKind, EventPayload, KeyEvent, ROOT_ID};
use nsh_tv::RemoteKey;
use std::time::Duration;

/// Replay a desktop click whose small final mouse move is queued at release.
/// NSH delivers the queued move before the press callback in the same turn.
#[cfg(feature = "mixed-pilot")]
pub(crate) fn press_with_queued_mouse_move(app: &mut Headless, selector: &str) {
    use nsh_core::{MouseEvent, Point, Points, PressEvent};

    app.wait_for(selector).unwrap();
    let screen = app.screen();
    let root = screen.id("id:main-ui").unwrap();
    let target = screen.press_target(selector).unwrap().unwrap();
    let nodes = screen.layout_nodes();
    let bounds = |id| nodes.iter().find(|node| node.id == id).unwrap().bounds;
    let root_origin = bounds(root).origin;
    let bounds = bounds(target);
    let release = bounds.center();
    let anchor = Point::new(Points(release.x.0 - 5.0), release.y);
    assert!(bounds.contains(&anchor));
    let control = app.engine().control();
    let mouse = |at| {
        EventPayload::Mouse(MouseEvent::new(
            at - root_origin,
            at,
            Default::default(),
            None,
        ))
    };

    // Anchor and deliver a stationary move. At this same app-clock instant
    // the next move is throttled until the release, even across engine turns.
    let now = app.clock().now();
    control.dispatch_event(root, EventKind::MouseEnter, mouse(anchor));
    control.dispatch_event(root, EventKind::MouseMove, mouse(anchor));
    control.dispatch_event(root, EventKind::MouseEnter, mouse(anchor));
    assert!(app.settle());
    assert_eq!(app.clock().now(), now);
    control.dispatch_event(root, EventKind::MouseMove, mouse(release));
    control.dispatch_event(
        target,
        EventKind::Press,
        EventPayload::Press(PressEvent {
            position: release - bounds.origin,
            page_position: release,
            clicks: 1,
            ..PressEvent::default()
        }),
    );
}

/// A raw remote key phase ([`AppHeadlessExt::remote_phase`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    Down,
    Repeat,
    Up,
    /// A platform-cancelled key-up, with no tap or hold action.
    Cancel,
}

/// App-aware navigation, settings, play-bar, and TV-remote helpers for
/// [`Headless`].
#[allow(dead_code)]
pub trait AppHeadlessExt {
    /// Wait for the first-run Welcome's Add control and splash dismissal on a
    /// fixed app clock. Reaching the splash cap alone does not prove readiness.
    #[track_caller]
    fn wait_for_first_run_wizard(&mut self, welcome: &str) -> Result<(), String>;

    /// Assert UI quiescence after a transition has already been acknowledged.
    #[track_caller]
    fn assert_quiet(&mut self, quiet: Duration);

    /// Open groups through the retained navigation, corner Back or keyboard route.
    fn open_guide_groups(&mut self) -> Result<(), String>;

    /// Wait for the active Settings renderer (`id:tsx-settings` in mixed TSX
    /// mode, or native `settings_view::layer` without `id:tsx-settings` in
    /// native mode) to mount and expose its controls.
    fn wait_for_settings_renderer(&mut self) -> Result<(), String>;

    /// Verify Settings mounted using the expected renderer (`expect_tsx = true`
    /// requires `id:tsx-settings` controls; `false` requires native Rust
    /// without `id:tsx-settings`).
    fn wait_for_settings_renderer_mode(&mut self, expect_tsx: bool) -> Result<(), String>;

    /// Open a Settings page by its stable `page_key` (TSX `id:page-<key>` with
    /// visible `role:tab[<label>]`, tab text, and `id:active-page-<key>`
    /// confirmation when mixed; `role:tab[<label>]` when native).
    fn open_settings_page(&mut self, page_key: &str, label: &str) -> Result<(), String>;

    /// Wait for a Settings row by its stable `key`, visible `label`, and
    /// accessibility `role` (`"switch"`, `"button"`, `"checkbox"`) in a single
    /// frame check (positive TSX ID + visible text + role when mixed; visible
    /// text + role when native).
    fn wait_for_settings_row(&mut self, key: &str, label: &str, role: &str) -> Result<(), String>;

    /// Wait for a Settings row (`wait_for_settings_row`) and press it.
    fn press_settings_row(&mut self, key: &str, label: &str, role: &str) -> Result<(), String>;

    /// Wait for a Settings editor button (positive TSX ID + `role:button[<label>]`
    /// + visible text in one frame check) and press it.
    fn press_settings_editor_button(&mut self, tsx_id: &str, label: &str) -> Result<(), String>;

    /// Settings → Playlists (the rail's Settings, then its Playlists page).
    fn open_settings_playlists(&mut self) -> Result<(), String>;

    /// Open a source's full management controls in Settings → Playlists.
    fn open_playlist_actions(&mut self, name: &str) -> Result<(), String>;

    /// Sorted visible texts inside a panel node identified by `panel_id`.
    fn panel_texts(&self, panel_id: &str) -> Vec<String>;

    /// Closes the settings after any playlist task has finished.
    fn close_settings(&mut self) -> Result<(), String>;

    /// Presses `selector`, going Back first while the screen hides it, at
    /// most `max_backs` times: the one approved way to "press it, or Back
    /// and try again" (docs/test-stability.md category 4; the architecture
    /// check `press_probes` rejects hand-written probe-and-Back code).
    ///
    /// Each round presses the target once ([`Headless::press_now`]). Back
    /// follows only when nothing on screen can take the press (a panel
    /// folded it away or hides it, or it is disabled) or another view covers
    /// it; any other failure (ambiguous) is returned as it is. After each Back it waits, within the scaled
    /// [`nsh_testing::WAIT`], for the screen to answer it — the covering
    /// view moves or goes, or the screen's layout or text changes — so the
    /// next probe never reads a screen Back left unchanged. A screen can
    /// answer a Back while a transition is still under way (the hub gone,
    /// a full-screen video still being handed over), so a probe that finds
    /// the cover it backed under still there presses no Back: it waits,
    /// within the same bound, for that cover itself to move or go, and
    /// probes again. A cover that does neither fails rather than being
    /// backed past. A Back the screen never answers fails, and so does a
    /// target still hidden after `max_backs`, naming what hides it.
    /// NSH reports a cover only by refusing a press, so the probe presses
    /// the target when it is reachable. Call it once the screen before the
    /// first Back has settled: its first probe does not wait.
    fn back_until_pressed(&mut self, selector: &str, max_backs: usize) -> Result<(), String>;

    /// Goes Back until `done` holds for the screen, at most `max_backs`
    /// times, waiting after each Back for the screen to answer it as
    /// [`Self::back_until_pressed`] does: the approved form of "Back until
    /// the guide shows again" loops. `what` names the state for the error.
    /// `done` is read on the screen as each wait leaves it, so it should
    /// name the end state itself (the preview's width), not a container.
    fn back_until(
        &mut self,
        what: &str,
        max_backs: usize,
        done: impl Fn(&nsh_testing::Screen) -> bool,
    ) -> Result<(), String>;

    /// Presses a play-bar action directly or via the More chooser.
    fn play_bar_option(&mut self, name: &str) -> Result<(), String>;

    /// Auto-repeat a named shortcut in the main window, outside text input.
    fn repeat_key_binding(&mut self, key: &str, keymap: &Keymap) -> Result<KeyMatch, String>;

    /// Deliver a hardware-only remote key through the mounted raw listener.
    fn press_remote(&mut self, key: RemoteKey) -> Result<(), String>;

    /// Route a remote event to the app root or a specific auxiliary root.
    fn press_remote_in(&mut self, key: RemoteKey, test_id: Option<&str>) -> Result<(), String>;

    /// One raw phase of a remote key as Android reports it.
    fn remote_phase(&mut self, key: RemoteKey, phase: KeyPhase) -> Result<(), String>;

    /// Like [`Self::remote_phase`], with a monotonic source timestamp (ms).
    fn remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: u64,
    ) -> Result<(), String>;

    /// Queues a timed remote key phase onto the engine without settling first.
    fn queue_remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: u64,
    ) -> Result<(), String>;

    /// Blurs the mounted app root (simulating focus loss while a hold is pending).
    fn remote_blur(&mut self) -> Result<(), String>;

    /// A quick tap of a remote key: down and up at the same instant.
    fn remote_tap(&mut self, key: RemoteKey) -> Result<(), String>;

    /// A quick tap of a raw DOM key name through the mounted raw key listener.
    fn raw_key_tap(&mut self, name: &'static str) -> Result<(), String>;
}

fn remote_input_root(app: &Headless) -> Result<nsh_core::NodeId, String> {
    let nodes = app.screen().layout_nodes();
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

fn remote_phase_with(
    app: &mut Headless,
    key: RemoteKey,
    phase: KeyPhase,
    event_ms: Option<u64>,
    settle: bool,
) -> Result<(), String> {
    app.ready_for_input()?;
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
    event.cancelled = phase == KeyPhase::Cancel;
    if let Some(event_ms) = event_ms {
        event.timestamp = event_ms as f64;
    }
    let root_id = remote_input_root(app)?;
    app.step(format!("remote {key:?} {phase:?}"));
    let kind = match phase {
        KeyPhase::Up | KeyPhase::Cancel => EventKind::KeyUp,
        KeyPhase::Down | KeyPhase::Repeat => EventKind::KeyDown,
    };
    app.engine()
        .control()
        .dispatch_event(root_id, kind, EventPayload::Key(event));
    if settle {
        app.settle();
        app.wait(Duration::ZERO)?;
    }
    Ok(())
}

impl AppHeadlessExt for Headless {
    #[track_caller]
    fn wait_for_first_run_wizard(&mut self, welcome: &str) -> Result<(), String> {
        let add = format!("{welcome} >> id:wizard-welcome-add");
        // Bypass the app harness's splash-cap wait: publication depends on
        // real store work and can dismiss the splash even on a fixed clock.
        std::ops::DerefMut::deref_mut(self)
            .wait_until(
                &format!("`{welcome}` showing"),
                crate::isolated::scaled_duration(IMPORT),
                |screen| {
                    screen.matches(&add) == Ok(true)
                        && screen.matches("id:startup-splash") == Ok(false)
                },
            )
            .map_err(|error| format!("{error}; requires `{add}` and no startup splash"))
    }

    fn assert_quiet(&mut self, quiet: Duration) {
        assert!(
            self.idle(quiet).unwrap(),
            "UI never became quiet for {quiet:?}"
        );
    }

    fn open_guide_groups(&mut self) -> Result<(), String> {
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

    fn wait_for_settings_renderer(&mut self) -> Result<(), String> {
        self.wait_for_settings_renderer_mode(mixed_settings_active())
    }

    fn wait_for_settings_renderer_mode(&mut self, expect_tsx: bool) -> Result<(), String> {
        self.wait_for("id:settings-screen >> id:settings-content")?;
        let has_tsx = self.screen().matches("id:tsx-settings")?;
        if expect_tsx {
            if !has_tsx {
                return Err(
                    "expected production mixed TSX Settings renderer (`id:tsx-settings`), \
                     but Settings mounted native fallback"
                        .to_owned(),
                );
            }
            self.wait_for("id:settings-screen >> id:tsx-settings >> id:settings-content")?;
            self.wait_for("id:tsx-settings >> id:close")?;
        } else if has_tsx {
            return Err(
                "expected native Settings renderer, but `id:tsx-settings` is mounted".to_owned(),
            );
        }
        Ok(())
    }

    fn open_settings_page(&mut self, page_key: &str, label: &str) -> Result<(), String> {
        self.wait_for_settings_renderer()?;
        let tab = settings_page_selector(page_key, label);
        if mixed_settings_active() {
            let visible_tab = format!("id:settings-content >> role:tab[{label}]");
            let tab_text = format!("id:tsx-settings >> id:page-{page_key} >> text:{label}");
            if !self.screen().matches(&visible_tab)? || !self.screen().matches(&tab_text)? {
                return Err(format!(
                    "expected visible TSX Settings tab {label:?} ({visible_tab}, {tab_text})"
                ));
            }
        }
        self.press(&tab)?;
        if mixed_settings_active() {
            self.wait_for(&format!("id:tsx-settings >> id:active-page-{page_key}"))?;
        }
        Ok(())
    }

    fn wait_for_settings_row(&mut self, key: &str, label: &str, role: &str) -> Result<(), String> {
        let row = settings_row_selector(key, label);
        let mixed = mixed_settings_active();
        let role_sel = if mixed {
            format!("id:tsx-settings >> id:settings-content >> role:{role}[/^{label}/]")
        } else {
            format!("id:settings-content >> role:{role}[/^{label}/]")
        };
        let text_sel = mixed.then(|| format!("id:tsx-settings >> id:row-{key} >> text:{label}"));
        self.wait_until(
            &format!("settings row {key} ({label})"),
            Duration::from_secs(5),
            |screen| {
                screen.matches(&row).unwrap_or(false)
                    && screen.matches(&role_sel).unwrap_or(false)
                    && text_sel
                        .as_ref()
                        .is_none_or(|sel| screen.matches(sel).unwrap_or(false))
            },
        )
    }

    fn press_settings_row(&mut self, key: &str, label: &str, role: &str) -> Result<(), String> {
        self.wait_for_settings_row(key, label, role)?;
        self.press(&settings_row_selector(key, label))
    }

    fn press_settings_editor_button(&mut self, tsx_id: &str, label: &str) -> Result<(), String> {
        let button = settings_editor_button_selector(tsx_id, label);
        let editor = settings_editor_selector();
        let role_sel = format!("{editor} >> role:button[{label}]");
        let text_sel = if mixed_settings_active() {
            format!("{editor} >> id:{tsx_id} >> text:{label}")
        } else {
            format!("{editor} >> text:{label}")
        };
        self.wait_until(
            &format!("settings editor button {tsx_id} ({label})"),
            Duration::from_secs(5),
            |screen| {
                screen.matches(&button).unwrap_or(false)
                    && screen.matches(&role_sel).unwrap_or(false)
                    && screen.matches(&text_sel).unwrap_or(false)
            },
        )?;
        self.press(&button)
    }

    fn open_settings_playlists(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        let page = settings_page_selector("playlists", "Playlists");
        if !self.screen().matches(&page)? {
            let item = "id:navigation-rail >> label:Settings";
            if !self.screen().matches(item)? {
                self.open_guide_groups()?;
                self.wait_for(item)?;
            }
            self.press(item)?;
            self.wait_for_settings_renderer()?;
            self.wait_for(&page)?;
        }
        self.open_settings_page("playlists", "Playlists")?;
        // Its rows: the playlists first (many push the commands below).
        let add = if mixed_settings_active() {
            "id:tsx-settings >> id:settings-content >> text:Add a playlist"
        } else {
            "id:settings-content >> text:Add a playlist"
        };
        let checkbox = if mixed_settings_active() {
            "id:tsx-settings >> id:settings-content >> role:checkbox"
        } else {
            "id:settings-content >> role:checkbox"
        };
        self.wait_until("the Playlists page", Duration::from_secs(5), |screen| {
            screen.matches(add).unwrap_or(false) || screen.matches(checkbox).unwrap_or(false)
        })
    }

    fn open_playlist_actions(&mut self, name: &str) -> Result<(), String> {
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
                self.scroll(list, half_page)
                    .map_err(|err| format!("could not find playlist {name}: {err}"))?;
            }
        }
        self.press(&source)?;
        self.wait_for("id:playlist-actions-list")
    }

    fn panel_texts(&self, panel_id: &str) -> Vec<String> {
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

    fn close_settings(&mut self) -> Result<(), String> {
        self.wait_for_gone("id:playlists-task", Duration::from_secs(10))?;
        let close = if mixed_settings_active() {
            "id:tsx-settings >> id:close"
        } else {
            "id:settings-content >> text:Close"
        };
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
        if mixed_settings_active() {
            self.wait_for_gone("id:tsx-settings", Duration::from_secs(5))?;
        }
        self.wait_for_gone("id:settings-screen", Duration::from_secs(5))
    }

    fn back_until_pressed(&mut self, selector: &str, max_backs: usize) -> Result<(), String> {
        let mut backs = 0;
        // What hid the target when the last Back was pressed.
        let mut backed_under = String::new();
        loop {
            let (cover, error) = if self.screen().press_target(selector)?.is_some() {
                let error = match self.press_now(selector) {
                    Ok(()) => return Ok(()),
                    Err(error) => error,
                };
                match covering_view(&error) {
                    Some(cover) => (format!("covered by {cover}"), error),
                    None => return Err(error),
                }
            } else {
                ("not pressable on screen".to_owned(), String::new())
            };
            if backs > 0 && cover == backed_under && cover.starts_with("covered by ") {
                // The Back was answered, but the view it was pressed under
                // still covers the target: a transition still under way, not
                // a cue for another Back. Wait for the cover itself.
                let Some(still) = cover_layout(self.screen(), &cover) else {
                    return Err(format!(
                        "`{selector}` is still {cover} after Back {backs}, and that cover \
                         cannot be found on screen to wait on: {error}"
                    ));
                };
                self.wait_until(
                    &format!(
                        "{} over `{selector}` to move or go after Back {backs}",
                        &cover["covered by ".len()..]
                    ),
                    nsh_testing::WAIT,
                    |screen| cover_layout(screen, &cover) != Some(still),
                )?;
                continue;
            }
            if backs == max_backs {
                return Err(format!(
                    "`{selector}` is still {cover} after {backs} Back presses \
                     (back_until_pressed allows {max_backs}){}{error}",
                    if error.is_empty() { "" } else { ": " }
                ));
            }
            let before = ScreenState::of(self.screen(), &cover);
            self.back()?;
            backs += 1;
            backed_under.clone_from(&cover);
            self.wait_until(
                &format!("Back {backs} to change the screen while `{selector}` is {cover}"),
                nsh_testing::WAIT,
                |screen| ScreenState::of(screen, &cover) != before,
            )?;
        }
    }

    fn back_until(
        &mut self,
        what: &str,
        max_backs: usize,
        done: impl Fn(&nsh_testing::Screen) -> bool,
    ) -> Result<(), String> {
        for backs in 0..=max_backs {
            if done(self.screen()) {
                return Ok(());
            }
            if backs == max_backs {
                break;
            }
            let before = ScreenState::of(self.screen(), "");
            self.back()?;
            self.wait_until(
                &format!("Back {} to change the screen before {what}", backs + 1),
                nsh_testing::WAIT,
                |screen| ScreenState::of(screen, "") != before,
            )?;
        }
        Err(format!(
            "{what} never showed after {max_backs} Back presses (back_until allows {max_backs})"
        ))
    }

    fn play_bar_option(&mut self, name: &str) -> Result<(), String> {
        let direct = format!("id:play-bar-layer >> label:{name}");
        if self.screen().matches(&direct)? {
            return self.press(&direct);
        }
        self.press("id:play-bar-more")?;
        self.press(&format!("id:chooser-items >> text:{name}"))
    }

    fn repeat_key_binding(&mut self, key: &str, keymap: &Keymap) -> Result<KeyMatch, String> {
        self.ready_for_input()?;
        let stroke = Keystroke::parse_with(key, false).map_err(|e| e.to_string())?;
        let found = keymap.find(stroke, false, true);
        self.step(format!("repeat named shortcut {key}: {found:?}"));
        if let Some(id) = found.fired() {
            self.engine().control().dispatch_event(
                ROOT_ID,
                EventKind::KeyCommand,
                EventPayload::Value(PayloadValue::Number(f64::from(id))),
            );
        }
        self.settle();
        self.wait(Duration::ZERO)?;
        Ok(found)
    }

    fn press_remote(&mut self, key: RemoteKey) -> Result<(), String> {
        self.press_remote_in(key, None)
    }

    fn press_remote_in(&mut self, key: RemoteKey, test_id: Option<&str>) -> Result<(), String> {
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
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some(id))
                .map(|node| node.id)
                .ok_or("missing mounted app root")?,
            None => remote_input_root(self)?,
        };
        self.step(format!("press remote {key:?}"));
        let control = self.engine().control();
        control.dispatch_event(
            root_id,
            EventKind::KeyDown,
            EventPayload::Key(event.clone()),
        );
        control.dispatch_event(root_id, EventKind::KeyUp, EventPayload::Key(event));
        self.settle();
        self.wait(Duration::ZERO)
    }

    fn remote_phase(&mut self, key: RemoteKey, phase: KeyPhase) -> Result<(), String> {
        remote_phase_with(self, key, phase, None, true)
    }

    fn remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: u64,
    ) -> Result<(), String> {
        remote_phase_with(self, key, phase, Some(event_ms), true)
    }

    fn queue_remote_phase_timed(
        &mut self,
        key: RemoteKey,
        phase: KeyPhase,
        event_ms: u64,
    ) -> Result<(), String> {
        remote_phase_with(self, key, phase, Some(event_ms), false)
    }

    fn remote_blur(&mut self) -> Result<(), String> {
        self.ready_for_input()?;
        let root_id = remote_input_root(self)?;
        self.step("remote blur");
        self.engine()
            .control()
            .dispatch_event(root_id, EventKind::Blur, EventPayload::None);
        self.settle();
        self.wait(Duration::ZERO)
    }

    fn remote_tap(&mut self, key: RemoteKey) -> Result<(), String> {
        self.remote_phase(key, KeyPhase::Down)?;
        self.remote_phase(key, KeyPhase::Up)
    }

    fn raw_key_tap(&mut self, name: &'static str) -> Result<(), String> {
        for kind in [EventKind::KeyDown, EventKind::KeyUp] {
            self.ready_for_input()?;
            let mut event = KeyEvent::default();
            event.key = name.into();
            event.code = name.into();
            let root_id = remote_input_root(self)?;
            self.step(format!("raw key {name} {kind:?}"));
            self.engine()
                .control()
                .dispatch_event(root_id, kind, EventPayload::Key(event));
            self.settle();
            self.wait(Duration::ZERO)?;
        }
        Ok(())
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
            let config = EngineConfig::new(Root::of::<TimerPanicApp>());
            let mut app = Headless::start_controlled(config).unwrap();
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

/// What covers the target of a press NSH refused as covered: the selector in
/// "`<target>` is covered: a press there reaches `<cover>`" (`id:…`, a text,
/// or `view:<n>`), or its plain description (what draws over a scroll
/// view's edge). `None` for any other failure.
fn covering_view(error: &str) -> Option<String> {
    let (_, cover) = error.split_once("` is covered: a press there reaches ")?;
    let cover = cover.split("; ").next().unwrap_or(cover);
    Some(cover.trim().to_owned())
}

/// What [`AppHeadlessExt::back_until_pressed`] waits on to change after a
/// Back: the covering view's layout, when its selector names one view, and
/// every view's place, visibility and text.
#[derive(PartialEq)]
struct ScreenState {
    /// The cover's bounds, whether it is hidden, whether it is clipped.
    cover: Option<(Area, bool, bool)>,
    /// Each view: its id, `testID`, bounds, and whether it is hidden.
    views: Vec<(nsh_core::NodeId, Option<std::sync::Arc<str>>, Area, bool)>,
    texts: Vec<String>,
}

type Area = nsh_core::geometry::Bounds<nsh_core::geometry::Points>;

/// The layout of the view `cover` ("covered by `<selector>`") names: its
/// bounds, whether it is hidden, whether it is clipped; `None` when it is
/// gone, or `cover` names none.
fn cover_layout(screen: &nsh_testing::Screen, cover: &str) -> Option<(Area, bool, bool)> {
    let selector = cover
        .strip_prefix("covered by `")
        .and_then(|c| c.strip_suffix('`'))?;
    let selector = if selector.starts_with("id:") || selector.starts_with("view:") {
        selector.to_owned()
    } else {
        format!("text:{selector}")
    };
    let layout = screen.layout(&selector).ok().flatten()?;
    Some((layout.bounds, layout.hidden, layout.clipped))
}

impl ScreenState {
    fn of(screen: &nsh_testing::Screen, cover: &str) -> Self {
        let cover = cover_layout(screen, cover);
        let views = screen
            .layout_nodes()
            .into_iter()
            .map(|node| (node.id, node.test_id, node.bounds, node.hidden))
            .collect();
        let texts = screen.texts().into_iter().map(str::to_owned).collect();
        Self {
            cover,
            views,
            texts,
        }
    }
}

/// Whether this headless run boots Settings through the production mixed TSX
/// route (`MixedRoot` + `SettingsBridge` + `renderSettings`). The deliberate
/// missing-renderer control explicitly expects native Settings in a mixed root.
pub(crate) fn mixed_settings_active() -> bool {
    cfg!(feature = "mixed-pilot")
        && std::env::var_os("PATINA_MIXED_BUNDLE").is_some()
        && std::env::var("PATINA_NATIVE_SETTINGS").as_deref() != Ok("1")
}

pub(crate) fn settings_page_selector(page_key: &str, label: &str) -> String {
    if mixed_settings_active() {
        format!("id:tsx-settings >> id:page-{page_key}")
    } else {
        format!("id:settings-content >> role:tab[{label}]")
    }
}

pub(crate) fn settings_row_selector(key: &str, label: &str) -> String {
    if mixed_settings_active() {
        format!("id:tsx-settings >> id:row-{key}")
    } else {
        format!("id:settings-content >> text:{label}")
    }
}

pub(crate) fn settings_editor_selector() -> &'static str {
    if mixed_settings_active() {
        "id:tsx-settings >> id:settings-editor"
    } else {
        "id:settings-editor"
    }
}

pub(crate) fn settings_editor_button_selector(tsx_id: &str, label: &str) -> String {
    if mixed_settings_active() {
        format!("id:tsx-settings >> id:settings-editor >> id:{tsx_id}")
    } else {
        format!("id:settings-editor >> role:button[{label}]")
    }
}

pub(crate) fn settings_config(config: nsh_engine::EngineConfig) -> nsh_engine::EngineConfig {
    #[cfg(feature = "mixed-pilot")]
    let config = {
        let mut config = config;
        mount_mixed_bundle(&mut config);
        config
    };
    config
}

/// Select the same TSX application and registry for every opt-in desktop fixture.
#[cfg(feature = "mixed-pilot")]
pub(crate) fn mount_mixed_bundle(config: &mut nsh_engine::EngineConfig) -> bool {
    let Some(path) = std::env::var_os("PATINA_MIXED_BUNDLE") else {
        return false;
    };
    config.app = nsh_engine::Bundle::source(std::fs::read_to_string(path).unwrap()).into();
    let registry = if std::env::var_os("PATINA_SCREENS_GATE_TEST").is_some() {
        iptv_app::mixed::screens_registry()
    } else {
        iptv_app::mixed::registry()
    };
    config.ui_sets.push(registry);
    true
}

/// Match the tablet environment to the simulated mobile host for editor workflows.
pub(crate) fn configure_mobile_editor(config: &mut nsh_engine::EngineConfig) {
    use nsh_core::platform::{Idiom, Os};

    config.environment.os = match std::env::var("IPTV_TEST_PLATFORM").as_deref() {
        Ok("android") => Os::Android,
        Ok("ipad") => Os::Ios,
        _ => return,
    };
    config.environment.idiom = Idiom::Pad;
}
