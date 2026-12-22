//! Focused tests for browser fetch error mapping, destination policy,
//! streaming EOF/cancellation, redirects and invalid deliveries.

use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use iptv_import::{BodyStream, Fetch, FetchErrorKind};
use iptv_providers::{HttpRequest, Method};

use super::{Fake, write_input};
use crate::host::install;

#[test]
fn host_error_kinds_map_every_code_and_preserve_detail() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());

    for (code, expected, detail) in [
        (1, FetchErrorKind::Connect, "synthetic connect"),
        (2, FetchErrorKind::Timeout, "synthetic timeout"),
        (3, FetchErrorKind::Body, "synthetic body"),
        (4, FetchErrorKind::InvalidRequest, "synthetic invalid"),
        (5, FetchErrorKind::TooLarge, "synthetic too large"),
        (7, FetchErrorKind::Deadline, "synthetic deadline"),
        (99, FetchErrorKind::Other, "synthetic other"),
    ] {
        let mut pending =
            std::pin::pin!(fetch.fetch_stream(HttpRequest::get("https://example.test/list.m3u")));
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        let (id, _, _) = fake.requests.borrow_mut().pop().expect("host request");
        crate::on_error(id, code, write_input(detail.as_bytes()));
        let Poll::Ready(Err(error)) = pending.as_mut().poll(&mut cx) else {
            panic!("error code {code} must fail the request");
        };
        assert_eq!(error.kind, expected, "code {code}");
        assert_eq!(error.detail, detail, "code {code}");
        assert!(
            fake.closed.borrow().contains(&id),
            "pending status guard closes slot {id} on error"
        );
    }
}

#[test]
fn destination_policy_refuses_non_public_content_and_non_http_addresses() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());

    // Content-supplied private address is rejected before reaching the host.
    let mut private_content = HttpRequest::get("http://192.168.1.20/guide.xml");
    private_content.public_only = true;
    let mut pending = std::pin::pin!(fetch.fetch_stream(private_content));
    let Poll::Ready(Err(error)) = pending.as_mut().poll(&mut cx) else {
        panic!("private content-supplied URL must be refused");
    };
    assert_eq!(error.kind, FetchErrorKind::InvalidRequest);
    assert!(fake.requests.borrow().is_empty());

    // Non-HTTP(S) chosen address is rejected before reaching the host.
    let mut pending =
        std::pin::pin!(fetch.fetch_stream(HttpRequest::get("file:///etc/synthetic.m3u")));
    let Poll::Ready(Err(error)) = pending.as_mut().poll(&mut cx) else {
        panic!("non-HTTP(S) URL must be refused");
    };
    assert_eq!(error.kind, FetchErrorKind::Unsupported);
    assert!(fake.requests.borrow().is_empty());

    // Public content-supplied address is accepted and reaches the host.
    let mut public_content = HttpRequest::get("https://example.test/guide.xml");
    public_content.public_only = true;
    let mut pending = std::pin::pin!(fetch.fetch_stream(public_content));
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    let (id, _, _) = fake.requests.borrow_mut().pop().expect("public request");
    crate::on_status(id, 200, 42.0);
    let Poll::Ready(Ok(response)) = pending.as_mut().poll(&mut cx) else {
        panic!("public content-supplied URL must succeed");
    };
    assert_eq!(response.status, 200);
    assert_eq!(response.content_length, Some(42));
}

#[test]
fn canceling_pending_fetch_and_buffered_error_after_status_manage_abort_cleanly() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());

    // 1. Dropping a streaming request before status aborts once and ignores late deliveries.
    let canceled_id = {
        let mut pending = std::pin::pin!(
            fetch.fetch_stream(HttpRequest::get("https://example.test/canceled.m3u"))
        );
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        fake.requests.borrow_mut().pop().expect("host request").0
    };
    assert_eq!(*fake.closed.borrow(), [canceled_id]);
    crate::on_status(canceled_id, 200, -1.0);
    crate::on_error(canceled_id, 2, write_input(b"late timeout"));
    assert_eq!(*fake.closed.borrow(), [canceled_id]);

    // 2. Dropping a buffered request after status (before body) aborts once.
    let dropped_buffered_id = {
        let mut pending =
            std::pin::pin!(fetch.fetch(HttpRequest::get("https://example.test/half.json")));
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        let id = fake.requests.borrow_mut().pop().expect("host request").0;
        crate::on_status(id, 200, 16.0);
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        id
    };
    assert_eq!(*fake.closed.borrow(), [canceled_id, dropped_buffered_id]);
    crate::on_body(dropped_buffered_id, write_input(b"late body"));

    // 3. Buffered DELETE request failing with a body error after status does not abort again.
    let mut delete_req = HttpRequest::get("https://example.test/item/1");
    delete_req.method = Method::Delete;
    let mut pending = std::pin::pin!(fetch.fetch(delete_req));
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    let (err_id, json, stream) = fake.requests.borrow_mut().pop().expect("DELETE request");
    assert!(!stream);
    assert_eq!(json["method"], "DELETE");
    crate::on_status(err_id, 200, 100.0);
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    crate::on_error(err_id, 3, write_input(b"synthetic truncated body"));
    let Poll::Ready(Err(error)) = pending.as_mut().poll(&mut cx) else {
        panic!("body error must fail buffered fetch");
    };
    assert_eq!(error.kind, FetchErrorKind::Body);
    assert_eq!(error.detail, "synthetic truncated body");
    assert!(!fake.closed.borrow().contains(&err_id));
}

#[test]
fn stream_end_sets_done_ignores_subsequent_reads_and_drops_without_abort() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());

    let mut request =
        std::pin::pin!(fetch.fetch_stream(HttpRequest::get("https://example.test/eof.xml")));
    assert!(request.as_mut().poll(&mut cx).is_pending());
    let (id, _, _) = fake.requests.borrow_mut().pop().expect("stream request");
    crate::on_status(id, 200, 5.0);
    let Poll::Ready(Ok(mut response)) = request.as_mut().poll(&mut cx) else {
        panic!("stream status ready");
    };

    {
        let mut first = std::pin::pin!(response.body.next_chunk());
        assert!(first.as_mut().poll(&mut cx).is_pending());
        crate::on_chunk(id, write_input(b"hello"));
        assert_eq!(
            first.as_mut().poll(&mut cx),
            Poll::Ready(Ok(Some(b"hello".to_vec())))
        );
    }
    {
        let mut eof = std::pin::pin!(response.body.next_chunk());
        assert!(eof.as_mut().poll(&mut cx).is_pending());
        crate::on_end(id);
        assert_eq!(eof.as_mut().poll(&mut cx), Poll::Ready(Ok(None)));
    }

    let reads_before = fake.next.borrow().len();
    {
        let mut after_eof = std::pin::pin!(response.body.next_chunk());
        assert_eq!(after_eof.as_mut().poll(&mut cx), Poll::Ready(Ok(None)));
    }
    assert_eq!(
        fake.next.borrow().len(),
        reads_before,
        "reads after EOF must not ask the host for another chunk"
    );

    drop(response);
    assert!(
        fake.closed.borrow().is_empty(),
        "dropping a completed stream must not call fetch_close"
    );
}

#[test]
fn redirects_allow_same_origin_https_and_refuse_public_only_private_hops() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());

    // Valid HTTPS -> HTTPS redirect is allowed and completes normally.
    let mut ok_req =
        std::pin::pin!(fetch.fetch_stream(HttpRequest::get("https://example.test/old.m3u")));
    assert!(ok_req.as_mut().poll(&mut cx).is_pending());
    let ok_id = fake.requests.borrow_mut().pop().expect("ok redirect").0;
    crate::on_redirect(ok_id, write_input(b"https://example.test/new.m3u"));
    assert!(!fake.closed.borrow().contains(&ok_id));
    crate::on_status(ok_id, 200, -1.0);
    assert!(matches!(ok_req.as_mut().poll(&mut cx), Poll::Ready(Ok(_))));

    // Content-supplied (public_only) request redirected to a private address is refused.
    let mut content_req = HttpRequest::get("https://example.test/feed.xml");
    content_req.public_only = true;
    let mut bad_req = std::pin::pin!(fetch.fetch_stream(content_req));
    assert!(bad_req.as_mut().poll(&mut cx).is_pending());
    let bad_id = fake.requests.borrow_mut().pop().expect("bad redirect").0;
    crate::on_redirect(bad_id, write_input(b"https://10.0.0.5/internal.xml"));
    assert!(fake.closed.borrow().contains(&bad_id));
    let Poll::Ready(Err(error)) = bad_req.as_mut().poll(&mut cx) else {
        panic!("private hop on public_only request must fail");
    };
    assert_eq!(error.kind, FetchErrorKind::Redirect);
}

#[test]
fn unknown_delivery_ids_and_clamped_status_are_handled_safely() {
    let fake = Rc::new(Fake::default());
    install(fake.clone());

    // Unknown delivery IDs must be silently ignored without aborting or panicking.
    let unknown = 999_999;
    crate::on_status(unknown, 200, 10.0);
    crate::on_redirect(unknown, write_input(b"http://127.0.0.1/ignored"));
    crate::on_body(unknown, write_input(b"ignored"));
    crate::on_chunk(unknown, write_input(b"ignored"));
    crate::on_end(unknown);
    crate::on_error(unknown, 1, write_input(b"ignored"));
    assert!(fake.closed.borrow().is_empty());

    // Out-of-range status clamps to u16::MAX.
    let fetch = crate::adapters::HostFetch::new();
    let mut cx = Context::from_waker(Waker::noop());
    let mut pending =
        std::pin::pin!(fetch.fetch_stream(HttpRequest::get("https://example.test/clamp")));
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    let id = fake.requests.borrow_mut().pop().expect("clamp request").0;
    crate::on_status(id, u32::MAX, -5.0);
    let Poll::Ready(Ok(response)) = pending.as_mut().poll(&mut cx) else {
        panic!("clamped status should still complete");
    };
    assert_eq!(response.status, u16::MAX);
    assert_eq!(response.content_length, None);
}
