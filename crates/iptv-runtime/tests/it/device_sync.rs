//! End-to-end runtime device sync integration tests over loopback Iroh QUIC
//! against encrypted SQLCipher stores.

#![cfg(feature = "test-support")]

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake};
use std::time::{Duration, Instant};

use iptv_providers::model::{ContentKind, M3uSourceConfig, Source, SourceConfig};
use iptv_providers::{ContentId, SecretUrl};
use iptv_runtime::sync::{SyncFailure, SyncPhase, SyncScope};
use iptv_runtime::{LocalTask, Ports, Runtime};
use iptv_store_sqlite::{DatabaseKey, Store};

const KEY_A: [u8; 32] = [0xA1; 32];
const KEY_B: [u8; 32] = [0xB2; 32];

struct Unpark(std::thread::Thread);
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

#[derive(Default)]
struct LocalTasks {
    tasks: RefCell<Vec<LocalTask>>,
}

impl LocalTasks {
    fn push(&self, task: LocalTask) {
        self.tasks.borrow_mut().push(task);
    }

    fn poll_all(&self, cx: &mut Context<'_>) {
        loop {
            let mut batch = std::mem::take(&mut *self.tasks.borrow_mut());
            if batch.is_empty() {
                return;
            }
            let mut pending = Vec::new();
            let mut progressed = false;
            for mut task in batch.drain(..) {
                if task.as_mut().poll(cx).is_pending() {
                    pending.push(task);
                } else {
                    progressed = true;
                }
            }
            let spawned_more = !self.tasks.borrow().is_empty();
            let mut rest = self.tasks.borrow_mut();
            pending.append(&mut rest);
            *rest = pending;
            if !progressed && !spawned_more {
                return;
            }
        }
    }

    fn run_until(&self, timeout: Duration, mut done: impl FnMut() -> bool) {
        let waker = Arc::new(Unpark(std::thread::current())).into();
        let mut cx = Context::from_waker(&waker);
        let deadline = Instant::now() + timeout;
        loop {
            self.poll_all(&mut cx);
            if done() {
                return;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "timed out waiting for sync condition");
            std::thread::park_timeout(remaining.min(Duration::from_millis(25)));
        }
    }
}

fn make_runtime(root: &Path, key: [u8; 32], tasks: &Rc<LocalTasks>) -> Rc<Runtime> {
    let owner = Rc::new(Runtime::new(Ports::new(root.into(), move |_| {
        Ok(DatabaseKey::from_bytes(key))
    })));
    owner.start_services();
    owner.set_sync_loopback_for_test(true);
    let q = Rc::clone(tasks);
    owner.bind_tasks(
        move |task| q.push(task),
        |_| Box::pin(std::future::pending()),
    );
    owner
}

#[test]
fn two_encrypted_runtimes_sync_playlist_favorite_and_history_over_iroh() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();

    // Seed Device A's encrypted SQLCipher store with a remote M3U, favorite, and watch history.
    {
        let mut store_a = Store::open_encrypted(
            dir_a.path().join("iptv.sqlite"),
            &DatabaseKey::from_bytes(KEY_A),
        )
        .unwrap();
        let src_id = store_a
            .add_source(&Source {
                name: "Synthetic Lounge M3U".to_owned(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://synthetic.invalid/lounge.m3u"),
                    origin: None,
                    user_agent: None,
                    referrer: None,
                }),
            })
            .unwrap();
        store_a
            .set_favorite(src_id, &ContentId::from_stored("ch-lounge-1"), true)
            .unwrap();
        store_a
            .record_watch(
                src_id,
                &ContentId::from_stored("ch-lounge-1"),
                ContentKind::Live,
                1700_000_000,
                None,
            )
            .unwrap();
    }

    let tasks = Rc::new(LocalTasks::default());
    let dev_a = make_runtime(dir_a.path(), KEY_A, &tasks);
    let dev_b = make_runtime(dir_b.path(), KEY_B, &tasks);

    // Start hosting on Device A and wait for the one-time pairing ticket.
    dev_a.start_sync_host("Living Room TV".to_owned());
    tasks.run_until(Duration::from_secs(10), || {
        matches!(dev_a.sync_status().phase, SyncPhase::Hosting { .. })
    });

    let ticket = match dev_a.sync_status().phase {
        SyncPhase::Hosting { ref ticket, .. } => {
            // Debug output of SyncPhase must redact the pairing ticket.
            let dbg = format!("{:?}", dev_a.sync_status().phase);
            assert!(!dbg.contains(ticket));
            assert!(dbg.contains("<redacted>"));
            ticket.clone()
        }
        other => panic!("expected Hosting, got {other:?}"),
    };

    // Connect from Device B using the ticket.
    dev_b.connect_sync_ticket(ticket, "My Tablet".to_owned());
    tasks.run_until(Duration::from_secs(10), || {
        matches!(dev_a.sync_status().phase, SyncPhase::Completed { .. })
            && matches!(dev_b.sync_status().phase, SyncPhase::Completed { .. })
    });

    // Both devices recorded each other as paired peers.
    assert_eq!(dev_a.sync_status().peers.len(), 1);
    assert_eq!(dev_a.sync_status().peers[0].device_name, "My Tablet");
    assert_eq!(dev_b.sync_status().peers.len(), 1);
    assert_eq!(dev_b.sync_status().peers[0].device_name, "Living Room TV");

    // Device B's encrypted store now contains Device A's playlist, favorite, and watch history.
    let store_b = Store::open_encrypted(
        dir_b.path().join("iptv.sqlite"),
        &DatabaseKey::from_bytes(KEY_B),
    )
    .unwrap();
    let exported_b = store_b.export_sync_state(SyncScope::ALL).unwrap();
    assert_eq!(exported_b.sources.len(), 1);
    assert_eq!(exported_b.sources[0].name, "Synthetic Lounge M3U");
    assert_eq!(exported_b.favorites.len(), 1);
    assert_eq!(exported_b.watch_history.len(), 1);
}

#[test]
fn scope_change_cancels_active_host_and_invalid_inputs_emit_typed_failures() {
    let dir = tempfile::tempdir().unwrap();
    let tasks = Rc::new(LocalTasks::default());
    let dev = make_runtime(dir.path(), KEY_A, &tasks);

    // Invalid ticket emits typed InvalidTicket failure.
    dev.connect_sync_ticket("not-a-valid-ticket".to_owned(), "Phone".to_owned());
    assert_eq!(
        dev.sync_status().phase,
        SyncPhase::Failed(SyncFailure::InvalidTicket)
    );

    // Empty scope emits typed EmptyScope failure.
    dev.set_sync_scope(SyncScope {
        playlists: false,
        favorites_and_organization: false,
        watch_history: false,
    });
    dev.start_sync_host("Phone".to_owned());
    assert_eq!(
        dev.sync_status().phase,
        SyncPhase::Failed(SyncFailure::EmptyScope)
    );

    // Changing scope while hosting cancels the active hosting session cleanly.
    dev.set_sync_scope(SyncScope::ALL);
    dev.start_sync_host("Phone".to_owned());
    tasks.run_until(Duration::from_secs(10), || {
        matches!(dev.sync_status().phase, SyncPhase::Hosting { .. })
    });
    dev.set_sync_scope(SyncScope {
        playlists: false,
        favorites_and_organization: true,
        watch_history: true,
    });
    assert_eq!(dev.sync_status().phase, SyncPhase::Idle);
}
