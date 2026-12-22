//! Adapter, cooperative executor and C ABI delivery tests through a fake host.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};

use serde_json::Value;

use crate::host::{Host, install};

#[derive(Default)]
struct Fake {
    requests: RefCell<Vec<(u32, Value, bool)>>,
    next: RefCell<Vec<u32>>,
    closed: RefCell<Vec<u32>>,
    kv: RefCell<std::collections::HashMap<String, Vec<u8>>>,
    gets: RefCell<Vec<(u32, String)>>,
    timers: RefCell<Vec<(u32, f64)>>,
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
        0.0
    }
    fn wall_ms(&self) -> f64 {
        1_800_000_000_000.0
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
