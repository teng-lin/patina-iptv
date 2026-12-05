//! Explicit synthetic native journey driver; compiled only with test-support.
//! Owned by the real root; normal builds have neither a probe nor file writes.
use nsh_core::time::Instant;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use serde_json::{Value, json};

#[derive(Clone, PartialEq)]
pub(crate) struct Probe {
    started: Instant,
    reads: u64,
    opens: u64,
    expected: u64,
    events: Vec<Value>,
    path: PathBuf,
}

impl Probe {
    pub(crate) fn record_first_render(&mut self, token: u64) -> bool {
        let first = self.events.len() == 1;
        self.events.push(json!({
            "kind": "first-render",
            "selection": 1,
            "token": token,
            "at_us": self.started.elapsed().as_micros() as u64,
        }));
        first
    }
}

/// Only explicit synthetic journeys exclude unrelated periodic view work.
pub(crate) fn enabled() -> bool {
    std::env::var_os("IPTV_PERF_SAMPLE").is_some()
        || std::env::var_os("IPTV_PERF_NATIVE_SAMPLE").is_some()
}

pub(crate) fn bind(ui: nsh_core::prelude::Owner) {
    let Some(path) = std::env::var_os("IPTV_PERF_NATIVE_SAMPLE") else {
        return;
    };
    let path = PathBuf::from(path);
    let ready = std::env::var_os("IPTV_PERF_NATIVE_READY").map(PathBuf::from);
    let armed = Rc::new(Cell::new(false));
    let _poll = set_interval(Duration::from_millis(25), move || {
        if armed.get() {
            return;
        }
        if ready.as_ref().is_some_and(|path| !path.exists()) {
            return;
        }
        if !crate::kit::startup::marked("guide frame")
            || crate::root::shared::library_shown_untracked(ui).is_none()
            || crate::root::guide::visible_rows_untracked(ui).is_none()
        {
            return;
        }
        armed.set(true);
        let path = path.clone();
        let _settle = set_timeout(Duration::from_millis(500), move || {
            assert!(
                crate::root::player::playing_untracked(ui).is_none(),
                "synthetic fixture must start without playback"
            );
            crate::root::guide::command(ui, crate::root::guide::GuideCommand::FocusGuideTop);
            let Some(player) = crate::root::player::try_player(ui) else {
                return;
            };
            let expected = player.main().token.get_untracked() + 1;
            crate::root::chrome::apply(
                ui,
                crate::root::chrome::ChromeCommand::SetPerformance(Some(Probe {
                    started: Instant::now(),
                    reads: crate::store_reads(),
                    opens: crate::player_opens(0),
                    expected,
                    path,
                    events: vec![
                        json!({"kind": "start", "at_us": 0, "selection": 1, "token": expected}),
                    ],
                })),
            );
            crate::shell::input::synthetic_enter(ui);
        });
    });
}

/// Keep the originating token, including a stale one; the parser rejects it.
pub(crate) fn rendered(ui: nsh_core::prelude::Owner, surface: usize, token: u64) {
    if surface != 0 {
        return;
    }
    if !crate::root::chrome::record_performance_render(ui, token) {
        return;
    }
    let _observe = set_timeout(Duration::from_millis(500), move || {
        let probe = crate::root::chrome::performance_untracked(ui)
            .expect("active synthetic selection probe");
        let sample = json!({
            "invocation": std::env::var("IPTV_PERF_INVOCATION").ok(),
            "journey": "selection", "build_commit": env!("IPTV_GIT_HASH"),
            "build_mode": if cfg!(debug_assertions) { "debug-test-support" } else { "release-test-support" },
            "events": probe.events, "expected_token": probe.expected,
            "counters": {"store_reads": crate::store_reads() - probe.reads,
                         "player_opens": crate::player_opens(0) - probe.opens},
        });
        // Publish only complete JSON: the native test observes path existence
        // from GTK's main thread while this runs on the engine thread.
        let pending = probe.path.with_extension("pending");
        std::fs::write(&pending, serde_json::to_vec_pretty(&sample).unwrap()).unwrap();
        std::fs::rename(pending, &probe.path).unwrap();
    });
}
