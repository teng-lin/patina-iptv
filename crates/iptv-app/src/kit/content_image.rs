//! Provider artwork crosses the same DNS/redirect boundary as other content.
//! NSH receives bytes as a data URI, never an untrusted address to fetch itself.
use base64::Engine;
use futures_channel::oneshot;
use nsh_core::prelude::*;
use nsh_core::time::Instant;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};
use tokio::sync::Semaphore;

use iptv_core::vod::Key;
use iptv_import::Fetch;
use iptv_runtime::network::{Client, Network};
use std::sync::Arc;

const IMAGE_BYTES: u64 = 4 << 20;
/// A computer scrolls whole walls of posters, and back.
const CACHE_BYTES: usize = if cfg!(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux"
)) {
    48 << 20
} else {
    8 << 20
};
/// Small logos reach this before the byte limit: a few screens of a guide.
const CACHE_ENTRIES: usize = 256;
/// How long an address that gave no image is left alone. Its host may only
/// have been away, but a dead one holds a download's place until it times
/// out, so a step in the guide must not ask it again.
const FAILURE_REST: Duration = Duration::from_secs(5 * 60);
const IMAGE_SIDE: u32 = 8192;
const IMAGE_PIXELS: u64 = 16 * 1024 * 1024;

/// Shown where a channel has no logo (an image needs a source).
pub(crate) fn no_logo() -> String {
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/%3E"
        .to_owned()
}

/// A channel's logo address, for imported channels with an http(s) logo.
/// Read through the trait, so a combined ("All playlists") schedule finds
/// the logo in the playlist that owns the channel. Only http(s) addresses
/// go on to the image loader.
pub(crate) fn channel_logo(
    schedule: &dyn iptv_core::guide::Schedule,
    channel: usize,
) -> Option<String> {
    let logo = schedule.channel_logo(channel)?;
    let logo = logo.trim();
    (logo.starts_with("http://") || logo.starts_with("https://")).then(|| logo.to_owned())
}

/// Encoded size alone does not bound a raster decoder's allocation. Read its
/// header before handing bytes to any native backend. SVG uses NSH's bounded
/// parser/rasterizer, which also disables external resources.
fn acceptable_dimensions(bytes: &[u8]) -> bool {
    use crate::host::Extent;
    match crate::host::image_extent(bytes) {
        Extent::Pixels(width, height) => {
            // The browser build's probe reports an empty canvas as a size.
            width > 0
                && height > 0
                && width <= IMAGE_SIDE
                && height <= IMAGE_SIDE
                && u64::from(width) * u64::from(height) <= IMAGE_PIXELS
        }
        Extent::Vector => true,
        Extent::Unknown => false,
    }
}
type Reply = oneshot::Sender<String>;
#[derive(Default)]
struct Cache {
    entries: VecDeque<(String, String)>,
    bytes: usize,
    /// Addresses that gave no image and when, oldest first. Apart from the
    /// images, so a list of dead logos cannot push those out.
    failed: VecDeque<(String, Instant)>,
    /// The views waiting for each address that is queued or downloading.
    waiting: HashMap<String, Vec<Reply>>,
}
impl Cache {
    fn get(&mut self, url: &str) -> Option<String> {
        if let Some(at) = self.entries.iter().position(|(key, _)| key == url) {
            let (key, value) = self.entries.remove(at)?;
            self.entries.push_back((key, value.clone()));
            Some(value)
        } else {
            None
        }
    }
    /// Stores `value` for `url` as the newest entry. An address already
    /// held is replaced, not stored twice (two views asking for the same
    /// logo both miss, then both insert): a duplicate would be counted
    /// against the cache's bytes while `get` only ever finds the first.
    fn insert(&mut self, url: String, value: String) {
        if let Some(at) = self.entries.iter().position(|(key, _)| *key == url)
            && let Some((key, old)) = self.entries.remove(at)
        {
            self.bytes -= key.len() + old.len();
        }
        let size = url.len() + value.len();
        self.failed.retain(|(key, _)| *key != url);
        while self.bytes + size > CACHE_BYTES || self.entries.len() >= CACHE_ENTRIES {
            let Some((key, value)) = self.entries.pop_front() else {
                break;
            };
            self.bytes -= key.len() + value.len();
        }
        self.bytes += size;
        self.entries.push_back((url, value));
    }
    /// What to show for `url` without a download: its image, or no logo
    /// while a failure rests.
    fn known(&mut self, url: &str, now: Instant) -> Option<String> {
        self.get(url).or_else(|| {
            self.failed
                .iter()
                .any(|(key, at)| key == url && now.saturating_duration_since(*at) < FAILURE_REST)
                .then(no_logo)
        })
    }
    fn fail(&mut self, url: String, now: Instant) {
        self.failed.retain(|(key, _)| *key != url);
        if self.failed.len() >= CACHE_ENTRIES {
            self.failed.pop_front();
        }
        self.failed.push_back((url, now));
    }
}
fn cache() -> MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    // A poisoned lock is taken all the same: the UI thread reads this
    // cache while rendering and must not panic because a download thread
    // did. Nothing can panic between `Cache`'s own updates of `entries`
    // and `bytes` (queue operations and integer arithmetic on what the
    // queue holds), so a panic elsewhere under the lock leaves them
    // consistent.
    locked(CACHE.get_or_init(|| Mutex::new(Cache::default())))
}
fn locked(cache: &Mutex<Cache>) -> MutexGuard<'_, Cache> {
    cache.lock().unwrap_or_else(PoisonError::into_inner)
}
/// The one request for an address. Views that ask meanwhile join it. It ends
/// exactly once, also when its task is dropped: an address left behind in
/// [`Cache::waiting`] would never be asked for again.
struct Request(Option<String>);

impl Request {
    /// `None` when `wanted` joined a request already on its way.
    fn join(url: &str, wanted: Reply) -> Option<Self> {
        let mut cache = cache();
        if let Some(views) = cache.waiting.get_mut(url) {
            // A step in the guide replaces every view: keep no trail.
            views.retain(|view| !view.is_canceled());
            views.push(wanted);
            return None;
        }
        cache.waiting.insert(url.to_owned(), vec![wanted]);
        Some(Self(Some(url.to_owned())))
    }
    /// Ends the request if no view waits any more. Checked and ended under
    /// one lock, so no view can join in between.
    fn abandoned(&mut self) -> bool {
        let mut cache = cache();
        let wanted = self
            .0
            .as_ref()
            .and_then(|url| cache.waiting.get(url))
            .is_some_and(|views| views.iter().any(|view| !view.is_canceled()));
        if !wanted && let Some(url) = self.0.take() {
            cache.waiting.remove(&url);
        }
        !wanted
    }
    fn answer(mut self, value: &str) {
        let views = self.0.take().and_then(|url| cache().waiting.remove(&url));
        for view in views.into_iter().flatten() {
            let _ = view.send(value.to_owned());
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(url) = self.0.take() {
            cache().waiting.remove(&url);
        }
    }
}

/// Downloads at once at most; more wait their turn (cheaply: a pending
/// future each), and one whose view moved on gives up its turn.
const PARALLEL: usize = 4;

fn permits() -> &'static Semaphore {
    static PERMITS: Semaphore = Semaphore::const_new(PARALLEL);
    &PERMITS
}

/// The limits of an artwork download.
fn config() -> iptv_runtime::network::NetworkConfig {
    iptv_runtime::network::NetworkConfig {
        max_streamed_bytes: IMAGE_BYTES,
        max_buffered_bytes: IMAGE_BYTES as usize,
        request_timeout: Duration::from_secs(10),
        allow_files: false,
        #[cfg(debug_assertions)]
        allow_private_fixture: cfg!(feature = "test-support")
            || iptv_runtime::build_config::DEV_PLAYLIST.is_some(),
        ..Default::default()
    }
}

/// One client for every artwork download, made by the runtime's network
/// port on the network executor at the first download (building one sets
/// up TLS, which must not hold the UI thread).
fn client(network: &dyn Network) -> Option<Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| network.client(&config()).ok())
        .clone()
}

/// The artwork at `url` as a data URI (the no-logo image when it cannot
/// be had), from the cache or downloaded on the shared runtime. `None`
/// when another request for `url` answers `wanted`, or when no view waits
/// any more (theirs show something else) once its turn comes.
async fn fetch(network: Arc<dyn Network>, url: String, wanted: Reply) -> Option<String> {
    let address = url.clone();
    share(url, wanted, async move {
        let net = client(&*network)?;
        download(&net, &address).await
    })
    .await
}

/// `image` is polled only by the one request that downloads.
async fn share(
    url: String,
    wanted: Reply,
    image: impl Future<Output = Option<String>>,
) -> Option<String> {
    let mut request = Request::join(&url, wanted)?;
    let _turn = permits().acquire().await.ok()?;
    if request.abandoned() {
        return None;
    }
    let known = cache().known(&url, Instant::now());
    let value = if let Some(value) = known {
        value
    } else if let Some(value) = image.await {
        // Kept before the request ends: a view that asks in between finds
        // one or the other.
        cache().insert(url, value.clone());
        value
    } else {
        cache().fail(url, Instant::now());
        no_logo()
    };
    request.answer(&value);
    Some(value)
}

async fn download(net: &Client, url: &str) -> Option<String> {
    let mut request = iptv_providers::HttpRequest::get(url);
    request.public_only = true;
    let response = net.fetch(request).await.ok()?;
    response
        .is_success()
        .then(|| encode(&response.body))
        .flatten()
}

fn encode(bytes: &[u8]) -> Option<String> {
    if !acceptable_dimensions(bytes) {
        return None;
    }
    // All native SVG paths use nsh_core::svg: its resolver resolves neither
    // external URLs/files nor embedded image hrefs. Data URIs preserve SVG.
    Some(data_uri(bytes))
}

pub(crate) fn data_uri(bytes: &[u8]) -> String {
    format!(
        "data:image/octet-stream;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}
/// A recycled view changes its URL reactively; a late response must never
/// overwrite the new channel's artwork. Queueing and network work are bounded.
pub(crate) fn source(url: impl Fn() -> String + 'static) -> impl Fn() -> String {
    image_source(move || (None, url()))
}

/// Resolve provider artwork in the context of the title's source.
pub(crate) fn vod_source(
    artwork: impl Fn() -> Option<(Key, String)> + 'static,
) -> impl Fn() -> String {
    image_source(move || {
        artwork().map_or_else(
            || (None, String::new()),
            |(key, reference)| (Some(key), reference),
        )
    })
}

fn watch_request(
    input: impl Fn() -> (Option<Key>, String) + 'static,
    load: impl Fn((Option<Key>, String)) + 'static,
) {
    // NSH cancels tasks before rerunning their effect. Compare requests
    // upstream so a guide page refresh keeps the same URL's waiter alive.
    let request = computed(input);
    effect(move || load(request.get()));
}

fn image_source(input: impl Fn() -> (Option<Key>, String) + 'static) -> impl Fn() -> String {
    let shown = signal(no_logo());
    let generation = signal(0u64);
    watch_request(input, move |(key, url)| {
        let current = generation.get_untracked().wrapping_add(1);
        generation.set(current);
        let remote_artwork = key.filter(|_| url.starts_with("emby-artwork:"));
        let cached = if remote_artwork.is_none() {
            cache().known(&url, Instant::now())
        } else {
            None
        };
        if let Some(value) = cached {
            shown.set(value);
            return;
        }
        shown.set(no_logo());
        if url.len() > 16 * 1024 {
            return;
        }
        if let Some(key) = remote_artwork {
            drop(spawn(async move {
                let Ok(turn) = permits().acquire().await else {
                    return;
                };
                if generation.get_untracked() != current {
                    return;
                }
                let runtime = crate::wiring::runtime_owner::runtime();
                if let Some(bytes) = runtime.vod_emby_artwork(key, url, turn).await
                    && generation.get_untracked() == current
                    && let Some(value) = encode(&bytes)
                {
                    shown.set(value);
                }
            }));
            return;
        }
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        let (tx, rx) = oneshot::channel();
        // Detached: the download fills the cache even if this view moves
        // on meanwhile; dropping `rx` (the effect's next run ends this
        // task) only skips a download that has not started.
        let owner = crate::wiring::runtime_owner::runtime();
        drop(owner.spawn_network(fetch(owner.network(), url, tx)));
        drop(spawn(async move {
            if let Ok(value) = rx.await
                && generation.get_untracked() == current
            {
                shown.set(value);
            }
        }));
    });
    move || shown.get()
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A network port that makes no client (the queued-cache tests never
    /// download).
    fn refusing() -> Arc<dyn Network> {
        struct Refusing;
        impl Network for Refusing {
            fn client(
                &self,
                _: &iptv_runtime::network::NetworkConfig,
            ) -> Result<Client, iptv_import::FetchError> {
                Err(iptv_import::FetchError::new(
                    iptv_import::FetchErrorKind::Unsupported,
                    "synthetic",
                ))
            }
        }
        Arc::new(Refusing)
    }

    /// A native client for `config`, as the runtime's network port makes it.
    fn client_with(config: iptv_runtime::network::NetworkConfig) -> Client {
        let ports = iptv_runtime::Ports::new(std::env::temp_dir(), |_| {
            Err(iptv_runtime::model::StoreError::unavailable(
                "synthetic: no store",
            ))
        });
        ports.network.client(&config).unwrap()
    }

    #[test]
    fn guide_refresh_keeps_the_pending_logo_until_the_row_changes() {
        use nsh_core::element::{Runtime, create_root};
        use std::{cell::RefCell, rc::Rc};

        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let requests = Rc::new(RefCell::new(Vec::new()));
        let pending = Rc::clone(&requests);
        let (owner, (pages, channel)) = create_root(|| {
            let pages = signal(0);
            let channel = signal(1);
            watch_request(
                move || {
                    let _ = pages.get();
                    (None, format!("http://art.example.test/{}", channel.get()))
                },
                move |(_, url)| {
                    let (tx, rx) = oneshot::channel::<String>();
                    pending.borrow_mut().push((url, tx));
                    // The task awaiting the download lives under this effect.
                    cleanup(move || drop(rx));
                },
            );
            (pages, channel)
        });
        pages.set(1);
        assert_eq!(requests.borrow().len(), 1);
        assert!(!requests.borrow()[0].1.is_canceled());
        channel.set(2);
        assert!(requests.borrow()[0].1.is_canceled());
        assert_eq!(requests.borrow()[1].0, "http://art.example.test/2");
        assert!(!requests.borrow()[1].1.is_canceled());
        owner.dispose();
        assert!(requests.borrow()[1].1.is_canceled());
    }

    #[test]
    fn raster_headers_cannot_expand_beyond_the_decode_budget() {
        // Synthetic PNG IHDR: enough to inspect dimensions without allocating
        // pixels or accepting the header as a complete, decodable image.
        fn png(width: u32, height: u32) -> Vec<u8> {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend(width.to_be_bytes());
            bytes.extend(height.to_be_bytes());
            bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
            bytes
        }
        assert!(acceptable_dimensions(&png(4096, 4096)));
        for (width, height) in [
            (0, 1),
            (1, 0),
            (8193, 1),
            (4097, 4096),
            (u32::MAX, u32::MAX),
        ] {
            assert!(
                !acceptable_dimensions(&png(width, height)),
                "{width}x{height}"
            );
        }
        assert!(!acceptable_dimensions(b"synthetic invalid artwork"));
    }

    #[test]
    fn cache_has_byte_and_entry_bounds() {
        let mut c = Cache::default();
        // One image more than its bytes hold.
        let fits = CACHE_BYTES / 400_000;
        for n in 0..=fits {
            c.insert(n.to_string(), "x".repeat(400_000));
        }
        assert!(c.bytes <= CACHE_BYTES);
        assert!(c.entries.len() <= fits && c.entries.len() < CACHE_ENTRIES);
        assert!(c.get(&fits.to_string()).is_some());
        assert!(c.get("0").is_none());
        // Small ones: a list of 200 scrolled through and back stays held.
        let mut c = Cache::default();
        for n in 0..200 {
            c.insert(n.to_string(), "x".repeat(20_000));
        }
        assert!(c.get("0").is_some());
        let mut c = Cache::default();
        for n in 0..=CACHE_ENTRIES {
            c.insert(n.to_string(), "x".repeat(20_000));
        }
        assert!(c.bytes <= CACHE_BYTES);
        assert_eq!(c.entries.len(), CACHE_ENTRIES);
        assert!(c.get("1").is_some() && c.get("0").is_none());
    }
    #[test]
    fn a_failure_rests_a_while_is_bounded_and_pushes_no_image_out() {
        let mut c = Cache::default();
        let start = Instant::now();
        c.insert("logo".into(), "kept".into());
        c.fail("dead".into(), start);
        let rested = start + FAILURE_REST;
        let before = rested.checked_sub(Duration::from_millis(1)).unwrap();
        assert_eq!(c.known("dead", before), Some(no_logo()));
        assert_eq!(c.known("dead", rested), None, "asked again");
        // Failing again rests again. An image ends it.
        c.fail("dead".into(), rested);
        assert_eq!(c.known("dead", rested), Some(no_logo()));
        c.insert("dead".into(), "back".into());
        assert_eq!(c.known("dead", rested).as_deref(), Some("back"));
        assert!(c.failed.is_empty());

        for n in 0..=CACHE_ENTRIES {
            c.fail(format!("dead-{n}"), start);
        }
        assert_eq!(c.failed.len(), CACHE_ENTRIES);
        assert_eq!(c.known("dead-0", start), None);
        assert_eq!(c.known("logo", start).as_deref(), Some("kept"));
    }
    #[test]
    fn an_address_is_held_once_and_a_repeat_makes_it_the_newest() {
        let mut c = Cache::default();
        c.insert("a".into(), "first".into());
        c.insert("b".into(), "other".into());
        c.insert("a".into(), "second, longer".into());
        assert_eq!(c.entries.len(), 2);
        assert_eq!(c.get("a").as_deref(), Some("second, longer"));
        assert_eq!(
            c.bytes,
            "a".len() + "second, longer".len() + "b".len() + "other".len()
        );
        // "a" was refreshed, so "b" is now the oldest and goes first.
        for n in 0..CACHE_ENTRIES - 2 {
            c.insert(format!("more-{n}"), "x".into());
        }
        assert_eq!(c.entries.len(), CACHE_ENTRIES);
        c.insert("one-more".into(), "x".into());
        assert!(c.get("b").is_none());
        assert!(c.get("a").is_some());
        let held: usize = c.entries.iter().map(|(k, v)| k.len() + v.len()).sum();
        assert_eq!(c.bytes, held);
    }
    #[test]
    fn cache_eviction_is_least_recently_used() {
        let mut c = Cache::default();
        c.insert("a".into(), "1".into());
        c.insert("b".into(), "2".into());
        // Access "a" so it is promoted to most recently used.
        assert_eq!(c.get("a").as_deref(), Some("1"));
        // Fill up to the limit.
        for n in 0..CACHE_ENTRIES - 2 {
            c.insert(format!("more-{n}"), "x".into());
        }
        assert_eq!(c.entries.len(), CACHE_ENTRIES);
        // Next insertion must evict "b" (least recently used), not "a".
        c.insert("overflow".into(), "x".into());
        assert!(c.get("b").is_none(), "b should be evicted as LRU");
        assert!(c.get("a").is_some(), "a was accessed so it is kept");
    }
    #[test]
    fn a_poisoned_cache_lock_still_serves() {
        use std::sync::Arc;
        let cache = Arc::new(Mutex::new(Cache::default()));
        locked(&cache).insert("logo".into(), "kept".into());
        let held = cache.clone();
        let poisoner = std::thread::spawn(move || {
            let _guard = locked(&held);
            // Unwinds like a panic, without printing one.
            std::panic::resume_unwind(Box::new("synthetic"));
        });
        assert!(poisoner.join().is_err());
        assert!(cache.is_poisoned());
        assert_eq!(locked(&cache).get("logo").as_deref(), Some("kept"));
        locked(&cache).insert("next".into(), "stored".into());
        assert_eq!(locked(&cache).entries.len(), 2);
    }
    #[test]
    fn private_and_file_images_are_refused_before_connection() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let net = client_with(Default::default());
            for url in [
                "file:///etc/hosts",
                "http://127.0.0.1:9/logo",
                "http://[::1]:9/logo",
            ] {
                assert!(download(&net, url).await.is_none());
            }
        });
    }
    #[test]
    fn fetched_png_and_svg_reach_native_decoder_as_identical_bytes() {
        use std::io::{Read, Write};
        let png=base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jZfkAAAAASUVORK5CYII=").unwrap();
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="red"/></svg>"#.to_vec();
        let expected = [png, svg];
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let bodies = expected.clone();
        let server = std::thread::spawn(move || {
            for body in bodies {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = socket.read(&mut request).unwrap();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                socket.write_all(&body).unwrap();
            }
        });
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let net = client_with(iptv_runtime::network::NetworkConfig {
                allow_private_fixture: true,
                ..Default::default()
            });
            for (index, bytes) in expected.iter().enumerate() {
                let uri = download(&net, &format!("http://{address}/{index}"))
                    .await
                    .unwrap();
                assert!(uri.starts_with("data:"));
                let (_, decoded) = nsh_core::image::decode_data_uri(&uri).unwrap();
                assert_eq!(&decoded, bytes);
                if index == 1 {
                    assert!(nsh_core::svg::sniff(&decoded));
                    assert!(nsh_core::svg::rasterize(&decoded, 2).is_ok());
                } else {
                    assert!(decoded.starts_with(b"\x89PNG\r\n\x1a\n"));
                }
            }
        });
        server.join().unwrap();
    }
    #[test]
    fn a_queued_cache_hit_replies_to_the_waiting_view() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let url = "http://art.example.test/queued-cache-marker".to_owned();
            let value = "data:image/png;base64,synthetic".to_owned();
            let permits = permits().acquire_many(PARALLEL as u32).await.unwrap();
            let (sender, mut receiver) = oneshot::channel();
            let mut waiting = std::pin::pin!(fetch(refusing(), url.clone(), sender));
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(waiting.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
            cache().insert(url, value.clone());
            drop(permits);
            assert_eq!(waiting.await, Some(value.clone()));
            assert_eq!(receiver.try_recv().unwrap(), Some(value));
        });
    }

    #[test]
    fn a_canceled_queued_image_does_not_take_the_cached_reply() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let url = "http://art.example.test/cancelled-cache-marker".to_owned();
            let permits = permits().acquire_many(PARALLEL as u32).await.unwrap();
            let (sender, receiver) = oneshot::channel();
            let mut waiting = std::pin::pin!(fetch(refusing(), url.clone(), sender));
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(waiting.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
            cache().insert(url, "data:image/png;base64,synthetic".into());
            drop(receiver);
            drop(permits);
            assert_eq!(waiting.await, None);
        });
    }

    /// Every request runs to its end, so none can ask later.
    #[test]
    fn views_asking_for_the_same_image_share_one_download() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            for (url, image) in [
                ("http://art.example.test/shared-marker", Some("synthetic")),
                ("http://art.example.test/shared-dead-marker", None),
            ] {
                let asked = std::cell::Cell::new(false);
                let (host, request) = oneshot::channel();
                let download = async {
                    asked.set(true);
                    request.await.unwrap();
                    image.map(str::to_owned)
                };
                let again = async || panic!("{url} is asked for twice");
                let (first, first_reply) = oneshot::channel();
                let (second, second_reply) = oneshot::channel();
                let mut leading = std::pin::pin!(share(url.to_owned(), first, download));
                // Another test may hold every turn: wait for this one's.
                std::future::poll_fn(|cx| {
                    assert!(leading.as_mut().poll(cx).is_pending());
                    if asked.get() {
                        std::task::Poll::Ready(())
                    } else {
                        std::task::Poll::Pending
                    }
                })
                .await;
                assert_eq!(share(url.to_owned(), second, again()).await, None);
                host.send(()).unwrap();
                let shown = image.map_or_else(no_logo, str::to_owned);
                assert_eq!(leading.await, Some(shown.clone()));
                assert_eq!(first_reply.await.unwrap(), shown);
                assert_eq!(second_reply.await.unwrap(), shown);
                // A view that comes later is served without a download.
                let (third, third_reply) = oneshot::channel();
                assert_eq!(
                    share(url.to_owned(), third, again()).await,
                    Some(shown.clone())
                );
                assert_eq!(third_reply.await.unwrap(), shown);
                assert!(!cache().waiting.contains_key(url));
            }
        });
    }

    #[test]
    fn a_new_view_joins_the_queued_request_of_the_one_it_replaced() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let url = "http://art.example.test/replaced-view-marker".to_owned();
            let turns = permits().acquire_many(PARALLEL as u32).await.unwrap();
            let (old, gone) = oneshot::channel();
            let (new, mut reply) = oneshot::channel();
            let mut queued = std::pin::pin!(fetch(refusing(), url.clone(), old));
            assert!(
                std::future::poll_fn(|cx| std::task::Poll::Ready(queued.as_mut().poll(cx)))
                    .await
                    .is_pending()
            );
            drop(gone);
            assert_eq!(fetch(refusing(), url.clone(), new).await, None);
            assert_eq!(
                cache().waiting[&url].len(),
                1,
                "the replaced view is dropped"
            );
            cache().insert(url.clone(), "data:image/png;base64,synthetic".into());
            drop(turns);
            assert!(queued.await.is_some());
            assert!(reply.try_recv().unwrap().is_some());
            assert!(!cache().waiting.contains_key(&url));
        });
    }

    #[test]
    fn a_dropped_or_abandoned_request_leaves_the_address_free() {
        let url = "http://art.example.test/dropped-request-marker";
        let (view, mut reply) = oneshot::channel();
        drop(Request::join(url, view).unwrap());
        assert!(reply.try_recv().is_err(), "its view hears of it");

        let (view, reply) = oneshot::channel();
        let mut old = Request::join(url, view).unwrap();
        assert!(!old.abandoned());
        drop(reply);
        assert!(old.abandoned());
        // The next request is not ended by the old one going.
        let (view, mut reply) = oneshot::channel();
        let next = Request::join(url, view).unwrap();
        drop(old);
        next.answer("logo");
        assert_eq!(reply.try_recv().unwrap().as_deref(), Some("logo"));
    }
}
