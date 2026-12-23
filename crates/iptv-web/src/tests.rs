//! Adapter, cooperative executor and C ABI delivery tests through a fake host.

mod fetch;

// The fake host records timers. Only an explicit on_wake delivery completes one.
use crate::adapters::sleep as host_timer;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};

use serde_json::Value;

use crate::host::{Host, install};

struct Fake {
    requests: RefCell<Vec<(u32, Value, bool)>>,
    next: RefCell<Vec<u32>>,
    closed: RefCell<Vec<u32>>,
    kv: RefCell<std::collections::HashMap<String, Vec<u8>>>,
    gets: RefCell<Vec<(u32, String)>>,
    timers: RefCell<Vec<(u32, f64)>>,
    monotonic: std::cell::Cell<f64>,
    wall: std::cell::Cell<f64>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            requests: RefCell::default(),
            next: RefCell::default(),
            closed: RefCell::default(),
            kv: RefCell::default(),
            gets: RefCell::default(),
            timers: RefCell::default(),
            monotonic: std::cell::Cell::new(0.0),
            wall: std::cell::Cell::new(1_800_000_000_000.0),
        }
    }
}

impl Host for Fake {
    fn fetch(&self, id: u32, request: &str, stream: bool) {
        self.requests
            .borrow_mut()
            .push((id, serde_json::from_str(request).unwrap(), stream));
    }
    fn fetch_next(&self, id: u32) {
        self.next.borrow_mut().push(id);
    }
    fn fetch_close(&self, id: u32) {
        self.closed.borrow_mut().push(id);
    }
    fn sleep(&self, id: u32, ms: f64) {
        self.timers.borrow_mut().push((id, ms));
    }
    fn store_get(&self, id: u32, key: &str) {
        self.gets.borrow_mut().push((id, key.to_owned()));
    }
    fn store_put(&self, key: &str, value: &[u8]) {
        let mut kv = self.kv.borrow_mut();
        if value.is_empty() {
            kv.remove(key);
        } else {
            kv.insert(key.to_owned(), value.to_vec());
        }
    }
    fn monotonic_ms(&self) -> f64 {
        self.monotonic.get()
    }
    fn wall_ms(&self) -> f64 {
        self.wall.get()
    }
}

fn write_input(bytes: &[u8]) -> u32 {
    let ptr = crate::input(bytes.len() as u32);
    // SAFETY: `input` allocated `bytes.len()` writable bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    bytes.len() as u32
}

#[test]
fn a_redirect_may_not_downgrade_https() {
    use iptv_import::{Fetch, FetchErrorKind};
    use std::task::{Context, Poll, Waker};

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());
    let mut pending = std::pin::pin!(fetch.fetch_stream(iptv_providers::HttpRequest::get(
        "https://lists.example.com/list.m3u"
    )));
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    let id = fake.requests.borrow_mut().remove(0).0;
    crate::on_redirect(id, write_input(b"http://lists.example.com/list.m3u"));
    assert!(fake.closed.borrow().contains(&id));
    let Poll::Ready(Err(error)) = pending.as_mut().poll(&mut cx) else {
        panic!("an HTTPS downgrade redirect must be refused");
    };
    assert_eq!(error.kind, FetchErrorKind::Redirect);
}

#[test]
fn a_task_woken_by_a_later_task_of_the_same_poll_runs_in_that_poll() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let (send, receive) = futures_like::channel();
    let done = Rc::new(std::cell::Cell::new(false));
    let seen = done.clone();
    crate::exec::spawn(async move {
        receive.await;
        seen.set(true);
    });
    crate::exec::spawn(async move { send.send() });
    crate::exec::poll();
    assert!(done.get(), "the waiting task ran once its reply arrived");
    assert_eq!(crate::exec::pending_tasks(), 0);
}

#[test]
fn a_task_spawned_outside_a_poll_asks_the_host_for_one() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    crate::exec::poll();
    let before = fake.timers.borrow().len();
    crate::exec::spawn(async {});
    assert_eq!(fake.timers.borrow().len(), before + 1);
    crate::exec::poll();
    assert_eq!(crate::exec::pending_tasks(), 0);
}

/// A one-shot that registers its waker, as a real channel does.
mod futures_like {
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    #[derive(Default)]
    struct Shared {
        sent: bool,
        waker: Option<Waker>,
    }
    pub struct Sender(Rc<RefCell<Shared>>);
    pub struct Receiver(Rc<RefCell<Shared>>);
    pub fn channel() -> (Sender, Receiver) {
        let shared = Rc::default();
        (Sender(Rc::clone(&shared)), Receiver(shared))
    }
    impl Sender {
        pub fn send(self) {
            let mut shared = self.0.borrow_mut();
            shared.sent = true;
            if let Some(waker) = shared.waker.take() {
                waker.wake();
            }
        }
    }
    impl Future for Receiver {
        type Output = ();
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
            let mut shared = self.0.borrow_mut();
            if shared.sent {
                Poll::Ready(())
            } else {
                shared.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[test]
fn a_spawn_before_any_host_does_not_silence_later_wakes() {
    // No host on this thread yet: nothing can be asked for.
    crate::exec::spawn(async {});
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    crate::exec::spawn(async {});
    assert_eq!(
        fake.timers.borrow().len(),
        1,
        "the second spawn asks for a poll"
    );
    crate::exec::poll();
    assert_eq!(crate::exec::pending_tasks(), 0);
}

#[test]
fn a_request_wakes_its_task_under_another_executor() {
    use iptv_import::Fetch;
    use std::task::Context;
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let count = Arc::new(WakeCount::default());
    let waker = Waker::from(count.clone());
    let mut cx = Context::from_waker(&waker);
    let fetch = crate::exec::HostFetch::new();
    let mut request = std::pin::pin!(fetch.fetch_stream(iptv_providers::HttpRequest::get(
        "https://example.test/list.m3u"
    )));
    assert!(request.as_mut().poll(&mut cx).is_pending());
    let id = fake.requests.borrow()[0].0;
    crate::exec::deliver_status(id, 200, None);
    assert_eq!(
        count.0.load(Ordering::SeqCst),
        1,
        "the delivery woke the task"
    );
    assert!(request.as_mut().poll(&mut cx).is_ready());
}

#[derive(Default)]
struct WakeCount(AtomicUsize);

impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn a_buffered_request_waits_for_the_body_and_preserves_its_bytes() {
    use iptv_import::Fetch;
    use iptv_providers::{HttpRequest, Method};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::default().with_idle_timeout(Duration::from_secs(7));
    let mut request = HttpRequest::get("https://example.test/catalog");
    request.method = Method::Post;
    request.body = Some(vec![0, 128, 255]);
    request.timeout = Some(Duration::from_millis(250));

    let mut cx = Context::from_waker(Waker::noop());
    let mut pending = std::pin::pin!(fetch.fetch(request));
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    let (id, json, stream) = fake.requests.borrow_mut().pop().expect("host request");
    assert!(!stream);
    assert_eq!(json["method"], "POST");
    assert_eq!(json["body"], serde_json::json!([0, 128, 255]));
    assert_eq!(json["timeoutMs"], 250);
    assert_eq!(json["idleMs"], 7000);

    let body = [255, 0, 128];
    crate::on_status(id, 200, body.len() as f64);
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    crate::on_body(id, write_input(&body));
    let Poll::Ready(Ok(response)) = pending.as_mut().poll(&mut cx) else {
        panic!("the body should complete the buffered request");
    };
    assert_eq!(response.status, 200);
    assert_eq!(response.body, body);
    assert!(
        fake.closed.borrow().is_empty(),
        "the host already ended the request"
    );
}

#[test]
fn a_stream_preserves_a_host_body_error_after_status() {
    use iptv_import::{BodyStream, Fetch, FetchErrorKind};
    use iptv_providers::HttpRequest;
    use std::task::{Context, Poll};

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());
    let mut request =
        std::pin::pin!(fetch.fetch_stream(HttpRequest::get("https://example.test/guide.xml")));
    assert!(request.as_mut().poll(&mut cx).is_pending());
    let (id, _, stream) = fake.requests.borrow_mut().pop().expect("stream request");
    assert!(stream);
    crate::on_status(id, 200, -1.0);
    let Poll::Ready(Ok(mut response)) = request.as_mut().poll(&mut cx) else {
        panic!("the host has delivered the stream status");
    };

    {
        let mut chunk = std::pin::pin!(response.body.next_chunk());
        assert!(chunk.as_mut().poll(&mut cx).is_pending());
        assert_eq!(*fake.next.borrow(), [id]);
        crate::on_error(id, 3, write_input(b"synthetic interrupted read"));
        let Poll::Ready(Err(error)) = chunk.as_mut().poll(&mut cx) else {
            panic!("the host error should complete the streamed read");
        };
        assert_eq!(error.kind, FetchErrorKind::Body);
        assert_eq!(error.detail, "synthetic interrupted read");
    }
    drop(response);
    assert!(
        fake.closed.borrow().is_empty(),
        "the host already ended the stream"
    );
}

#[test]
fn a_stream_keeps_one_chunk_read_in_flight_and_aborts_once_when_dropped() {
    use iptv_import::{BodyStream, Fetch};
    use iptv_providers::HttpRequest;
    use std::task::{Context, Poll, Waker};

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());
    let mut request =
        std::pin::pin!(fetch.fetch_stream(HttpRequest::get("https://example.test/guide.xml")));
    assert!(request.as_mut().poll(&mut cx).is_pending());
    let (id, _, stream) = fake.requests.borrow_mut().pop().expect("stream request");
    assert!(stream);
    crate::on_status(id, 206, -1.0);
    let Poll::Ready(Ok(mut response)) = request.as_mut().poll(&mut cx) else {
        panic!("the host has delivered the stream status");
    };
    assert_eq!(response.status, 206);
    assert_eq!(response.content_length, None);

    {
        let mut chunk = std::pin::pin!(response.body.next_chunk());
        assert!(chunk.as_mut().poll(&mut cx).is_pending());
    }
    {
        let mut retry = std::pin::pin!(response.body.next_chunk());
        assert!(retry.as_mut().poll(&mut cx).is_pending());
        assert_eq!(
            *fake.next.borrow(),
            [id],
            "the host owns the outstanding read"
        );
        crate::on_chunk(id, write_input(b"synthetic chunk"));
        assert_eq!(
            retry.as_mut().poll(&mut cx),
            Poll::Ready(Ok(Some(b"synthetic chunk".to_vec())))
        );
    }

    let count = Arc::new(WakeCount::default());
    let waker = Waker::from(count.clone());
    {
        let mut pending_chunk = std::pin::pin!(response.body.next_chunk());
        assert!(
            pending_chunk
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
        );
        assert_eq!(*fake.next.borrow(), [id, id]);
    }
    drop(response);
    assert_eq!(*fake.closed.borrow(), [id]);
    crate::on_chunk(id, write_input(b"late chunk"));
    crate::on_end(id);
    assert_eq!(
        count.0.load(Ordering::SeqCst),
        0,
        "dropping the body frees its suspended read"
    );
    assert_eq!(*fake.closed.borrow(), [id], "late deliveries are ignored");
}

#[test]
fn a_chosen_address_may_not_redirect_to_a_private_origin() {
    use iptv_import::Fetch;
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::exec::HostFetch::new();
    let request = |url: &str| {
        let fetch = fetch.clone();
        let url = url.to_owned();
        async move {
            fetch
                .fetch_stream(iptv_providers::HttpRequest::get(url))
                .await
        }
    };
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut elsewhere = std::pin::pin!(request("https://example.test/list.m3u"));
    assert!(elsewhere.as_mut().poll(&mut cx).is_pending());
    let id = fake.requests.borrow().last().unwrap().0;
    crate::exec::deliver_redirect(id, "https://192.168.1.20/list.m3u");
    match elsewhere.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(Err(error)) => {
            assert_eq!(error.kind, iptv_import::FetchErrorKind::Redirect)
        }
        _ => panic!("a private origin after a redirect is refused"),
    }
    // A chosen LAN address keeps its own origin.
    let mut home = std::pin::pin!(request("https://192.168.1.20/list.m3u"));
    assert!(home.as_mut().poll(&mut cx).is_pending());
    let id = fake.requests.borrow().last().unwrap().0;
    crate::exec::deliver_redirect(id, "https://192.168.1.20/other.m3u");
    crate::exec::deliver_status(id, 200, None);
    assert!(matches!(
        home.as_mut().poll(&mut cx),
        std::task::Poll::Ready(Ok(_))
    ));
}

#[test]
fn a_delivery_asks_for_no_extra_poll() {
    use iptv_import::Fetch;
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::exec::HostFetch::new();
    crate::exec::spawn(async move {
        let _ = fetch
            .fetch_stream(iptv_providers::HttpRequest::get(
                "https://example.test/list.m3u",
            ))
            .await;
    });
    crate::exec::poll();
    let timers = fake.timers.borrow().len();
    let id = fake.requests.borrow()[0].0;
    // As an export does: deliver, then poll.
    crate::exec::deliver_status(id, 200, None);
    crate::exec::poll();
    assert_eq!(
        fake.timers.borrow().len(),
        timers,
        "the export's own poll suffices"
    );
    assert_eq!(crate::exec::pending_tasks(), 0);
}

#[test]
fn adapters_wall_and_monotonic_reflect_host_clocks_and_clamp_negative_values() {
    use std::time::Duration;

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    assert_eq!(crate::adapters::monotonic(), Duration::ZERO);
    assert_eq!(crate::adapters::wall(), Duration::from_secs(1_800_000_000));

    fake.monotonic.set(12_345.0);
    fake.wall.set(1_800_000_005_500.0);
    assert_eq!(crate::adapters::monotonic(), Duration::from_millis(12_345));
    assert_eq!(
        crate::adapters::wall(),
        Duration::from_millis(1_800_000_005_500)
    );

    fake.monotonic.set(-500.0);
    fake.wall.set(-1.0);
    assert_eq!(crate::adapters::monotonic(), Duration::ZERO);
    assert_eq!(crate::adapters::wall(), Duration::ZERO);
}

#[test]
fn adapters_storage_put_and_get_deliver_stored_missing_and_delete() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());

    crate::adapters::storage_put("prefs", b"synthetic-v1");
    assert_eq!(
        fake.kv.borrow().get("prefs").map(Vec::as_slice),
        Some(b"synthetic-v1".as_slice())
    );
    crate::adapters::storage_put("prefs", b"synthetic-v2");
    assert_eq!(
        fake.kv.borrow().get("prefs").map(Vec::as_slice),
        Some(b"synthetic-v2".as_slice())
    );
    crate::adapters::storage_put("prefs", b"");
    assert!(!fake.kv.borrow().contains_key("prefs"));

    let got_present = Rc::new(RefCell::new(None::<Option<Vec<u8>>>));
    let got_absent = Rc::new(RefCell::new(None::<Option<Vec<u8>>>));
    let present_slot = Rc::clone(&got_present);
    crate::adapters::spawn(async move {
        *present_slot.borrow_mut() = Some(crate::adapters::storage_get("present").await);
    });
    let absent_slot = Rc::clone(&got_absent);
    crate::adapters::spawn(async move {
        *absent_slot.borrow_mut() = Some(crate::adapters::storage_get("absent").await);
    });
    crate::adapters::poll();

    let gets = fake.gets.borrow().clone();
    assert_eq!(gets.len(), 2);
    assert_eq!(gets[0].1, "present");
    assert_eq!(gets[1].1, "absent");
    assert!(got_present.borrow().is_none());
    assert!(got_absent.borrow().is_none());

    crate::on_stored(gets[0].0, write_input(b"saved-bytes"));
    assert_eq!(*got_present.borrow(), Some(Some(b"saved-bytes".to_vec())));
    assert!(got_absent.borrow().is_none());

    crate::on_missing(gets[1].0);
    assert_eq!(*got_absent.borrow(), Some(None));
    assert_eq!(crate::exec::pending_tasks(), 0);
}

#[test]
fn adapters_sleep_wakes_on_host_timer_and_clamps_to_i32_max() {
    use std::cell::Cell;
    use std::time::Duration;

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    crate::adapters::poll();
    fake.timers.borrow_mut().clear();

    let first_done = Rc::new(Cell::new(false));
    let second_done = Rc::new(Cell::new(false));
    let done1 = Rc::clone(&first_done);
    crate::adapters::spawn(async move {
        host_timer(Duration::from_millis(250)).await;
        done1.set(true);
    });
    let done2 = Rc::clone(&second_done);
    crate::adapters::spawn(async move {
        host_timer(Duration::from_secs(u64::from(u32::MAX))).await;
        done2.set(true);
    });
    crate::adapters::poll();

    let sleep_timers: Vec<(u32, f64)> = fake
        .timers
        .borrow()
        .iter()
        .copied()
        .filter(|(_, ms)| *ms > 0.0)
        .collect();
    assert_eq!(sleep_timers.len(), 2);
    assert_eq!(sleep_timers[0].1, 250.0);
    assert_eq!(sleep_timers[1].1, f64::from(i32::MAX));
    assert!(!first_done.get());
    assert!(!second_done.get());

    // Out-of-order wake completes only the matching timer.
    crate::on_wake(sleep_timers[1].0);
    assert!(!first_done.get());
    assert!(second_done.get());
    assert_eq!(crate::exec::pending_tasks(), 1);

    crate::on_wake(sleep_timers[0].0);
    assert!(first_done.get());
    assert_eq!(crate::exec::pending_tasks(), 0);
}

#[test]
fn dropped_storage_get_and_sleep_ignore_late_and_stale_deliveries() {
    use std::cell::Cell;
    use std::task::Context;
    use std::time::Duration;

    let fake = Rc::new(Fake::default());
    install(fake.clone());
    crate::adapters::poll();
    fake.timers.borrow_mut().clear();

    let dropped_wakes = Arc::new(WakeCount::default());
    let waker = Waker::from(Arc::clone(&dropped_wakes));
    let mut cx = Context::from_waker(&waker);

    {
        let mut dropped_get = std::pin::pin!(crate::adapters::storage_get("dropped-key"));
        assert!(dropped_get.as_mut().poll(&mut cx).is_pending());
        let mut dropped_sleep = std::pin::pin!(host_timer(Duration::from_millis(500)));
        assert!(dropped_sleep.as_mut().poll(&mut cx).is_pending());
    }
    let dropped_get_id = fake.gets.borrow_mut().remove(0).0;
    let dropped_timer_id = fake
        .timers
        .borrow()
        .iter()
        .copied()
        .find(|(_, ms)| *ms == 500.0)
        .expect("dropped sleep timer")
        .0;

    let live_value = Rc::new(RefCell::new(None::<Option<Vec<u8>>>));
    let live_woke = Rc::new(Cell::new(false));
    let live_value_slot = Rc::clone(&live_value);
    crate::adapters::spawn(async move {
        *live_value_slot.borrow_mut() = Some(crate::adapters::storage_get("live-key").await);
    });
    let live_woke_slot = Rc::clone(&live_woke);
    crate::adapters::spawn(async move {
        host_timer(Duration::from_millis(100)).await;
        live_woke_slot.set(true);
    });
    crate::adapters::poll();

    let live_get_id = fake.gets.borrow_mut().remove(0).0;
    let live_timer_id = fake
        .timers
        .borrow()
        .iter()
        .copied()
        .find(|(_, ms)| *ms == 100.0)
        .expect("live sleep timer")
        .0;

    // Stale deliveries for dropped and unknown IDs must neither wake dropped futures
    // nor disturb live in-flight tasks.
    crate::on_stored(dropped_get_id, write_input(b"late-bytes"));
    crate::on_missing(dropped_get_id);
    crate::on_stored(u32::MAX, write_input(b"unknown-id"));
    crate::on_missing(u32::MAX);
    crate::on_wake(dropped_timer_id);
    crate::on_wake(u32::MAX);
    assert_eq!(dropped_wakes.0.load(Ordering::SeqCst), 0);
    assert!(live_value.borrow().is_none());
    assert!(!live_woke.get());
    assert_eq!(crate::exec::pending_tasks(), 2);

    // Matching deliveries complete the live tasks.
    crate::on_stored(live_get_id, write_input(b"fresh"));
    assert_eq!(*live_value.borrow(), Some(Some(b"fresh".to_vec())));
    assert!(!live_woke.get());
    crate::on_wake(live_timer_id);
    assert!(live_woke.get());
    assert_eq!(crate::exec::pending_tasks(), 0);

    // Duplicate late deliveries after completion are ignored cleanly.
    crate::on_stored(live_get_id, write_input(b"duplicate"));
    crate::on_missing(live_get_id);
    crate::on_wake(live_timer_id);
    assert_eq!(*live_value.borrow(), Some(Some(b"fresh".to_vec())));
    assert_eq!(crate::exec::pending_tasks(), 0);
}

#[test]
fn missing_browser_host_never_reports_random_bytes_or_a_successful_save() {
    use crate::adapters::{chunks, fill_random, utc_offset_minutes};
    use std::task::{Context, Poll};

    let mut bytes = [42; 8];
    assert_eq!(
        fill_random(&mut bytes).unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
    assert_eq!(utc_offset_minutes(1_800_000_000), 0);
    assert_eq!(chunks::stored_size(), Ok(None));
    assert!(!chunks::read_stored(0, &mut bytes));
    assert_eq!(bytes, [42; 8]);
    chunks::release_stored();

    let save = chunks::save([(0, bytes.as_slice())].into_iter(), 8);
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(std::pin::pin!(save).poll(&mut cx), Poll::Ready(false));
}

#[test]
fn a_save_requires_its_own_positive_commit_reply() {
    use crate::exec::Saving;
    use std::task::{Context, Poll};

    install(Rc::new(Fake::default()));
    let mut cx = Context::from_waker(Waker::noop());
    for (reply, committed) in [(1, true), (0, false), (2, false)] {
        let save = Saving::new();
        let id = save.id();
        let mut answer = std::pin::pin!(save.answer());
        crate::on_chunks_saved(id.wrapping_sub(1), 1);
        assert_eq!(answer.as_mut().poll(&mut cx), Poll::Pending);
        crate::on_chunks_saved(id, reply);
        assert_eq!(answer.poll(&mut cx), Poll::Ready(committed));
    }
}
