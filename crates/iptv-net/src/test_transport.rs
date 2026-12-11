//! HTTP/1 connections on Tokio duplex streams for the paused-clock fault soak.
//! Both sides run on the test thread. The runtime advances time only after all
//! in-memory I/O has settled, including response-body and connection-close wakes.
//! The loopback tests cover reqwest's connector, redirect policy and diagnostics.

use std::{
    cell::RefCell,
    collections::HashMap,
    io,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use http_body_util::Empty;
use hyper::{Request, body::Bytes, client::conn::http1};
use hyper_util::rt::TokioIo;
use reqwest::{Response, ResponseBuilderExt, Url};
use tokio::{
    io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf},
    sync::mpsc,
    time::{Sleep, sleep},
};

thread_local! {
    static LISTENERS: RefCell<HashMap<u16, mpsc::Sender<DuplexStream>>> =
        RefCell::new(HashMap::new());
}

pub(crate) struct Listener {
    port: u16,
    incoming: mpsc::Receiver<DuplexStream>,
}

impl Listener {
    pub(crate) fn bind(port: u16) -> Self {
        assert_eq!(
            tokio::runtime::Handle::current().runtime_flavor(),
            tokio::runtime::RuntimeFlavor::CurrentThread,
            "in-memory HTTP listeners belong to the current test thread"
        );
        let (connections, incoming) = mpsc::channel(12);
        LISTENERS.with_borrow_mut(|listeners| {
            assert!(listeners.insert(port, connections).is_none());
        });
        Self { port, incoming }
    }

    pub(crate) async fn accept(&mut self) -> io::Result<DuplexStream> {
        self.incoming
            .recv()
            .await
            .ok_or(io::ErrorKind::BrokenPipe.into())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        LISTENERS.with_borrow_mut(|listeners| listeners.remove(&self.port));
    }
}

fn listener(url: &Url) -> Option<mpsc::Sender<DuplexStream>> {
    if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") {
        return None;
    }
    LISTENERS.with_borrow(|listeners| listeners.get(&url.port()?).cloned())
}

pub(crate) fn listens_to(url: &Url) -> bool {
    listener(url).is_some()
}

pub(crate) async fn get(url: &Url, timeout: Duration) -> Option<io::Result<Response>> {
    let listener = listener(url)?;
    Some(request(listener, url, timeout).await)
}

async fn request(
    listener: mpsc::Sender<DuplexStream>,
    url: &Url,
    timeout: Duration,
) -> io::Result<Response> {
    let (client, server) = tokio::io::duplex(64 * 1024);
    listener.send(server).await.map_err(io::Error::other)?;
    let client = IdleTimeout {
        socket: client,
        timeout,
        waiting: None,
    };
    let (mut http, connection) = http1::handshake(TokioIo::new(client))
        .await
        .map_err(io::Error::other)?;
    tokio::spawn(connection);

    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let request = Request::get(path)
        .header(
            "Host",
            &url[url::Position::BeforeHost..url::Position::AfterPort],
        )
        .header("Connection", "close")
        .body(Empty::<Bytes>::new())
        .expect("synthetic HTTP request");
    let response = http.send_request(request).await.map_err(io::Error::other)?;
    let (parts, body) = response.into_parts();
    let mut builder = hyper::Response::builder()
        .status(parts.status)
        .version(parts.version)
        .url(url.clone());
    *builder.headers_mut().expect("valid response") = parts.headers;
    Ok(builder
        .body(reqwest::Body::wrap(body))
        .expect("valid response")
        .into())
}

/// The soak uses the same idle budgets as the two reqwest clients.
struct IdleTimeout {
    socket: DuplexStream,
    timeout: Duration,
    waiting: Option<Pin<Box<Sleep>>>,
}

impl AsyncRead for IdleTimeout {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if let Poll::Ready(result) = Pin::new(&mut this.socket).poll_read(cx, buf) {
            this.waiting = None;
            return Poll::Ready(result);
        }
        let timer = this
            .waiting
            .get_or_insert_with(|| Box::pin(sleep(this.timeout)));
        timer
            .as_mut()
            .poll(cx)
            .map(|()| Err(io::ErrorKind::TimedOut.into()))
    }
}

impl AsyncWrite for IdleTimeout {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.socket).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_shutdown(cx)
    }
}
