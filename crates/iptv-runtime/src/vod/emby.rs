//! Emby requests that use a stored login and the ordinary VOD lifecycle.

use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

use iptv_core::playback::PlaySource;
use iptv_core::vod::{Key, Progress};
use iptv_import::{CancelToken, Fetch, ImportError};
use iptv_providers::emby::{
    self, CheckIn, Client, DeviceProfile, Item, PlaybackEvent, StreamPreference,
};
use iptv_providers::model::{EmbyAuth, EmbyCredentials, SourceConfig};
use iptv_providers::{HttpRequest, HttpResponse, Secret};
use tokio::sync::watch;

use crate::model::{EMBY_SIGN_IN, EMBY_UNREACHABLE};
use crate::network;
use crate::store_service::{ProgressSource, Services};
use crate::{Error, Runtime};

const PAGE_SIZE: u32 = 200;
const MAX_EPISODES: u32 = 20_000;
const CHECK_IN_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct Account<'a> {
    pub api: Client,
    pub user: &'a str,
    pub token: &'a Secret,
}

impl<'a> Account<'a> {
    pub fn new(credentials: &'a EmbyCredentials) -> Result<Self, Error> {
        let EmbyAuth::Session { user_id, token, .. } = &credentials.auth else {
            return Err(Error::unavailable(EMBY_SIGN_IN));
        };
        let api = Client::new(&credentials.server_url, &credentials.device_id)
            .map_err(|_| super::unavailable())?;
        Ok(Self {
            api,
            user: user_id,
            token,
        })
    }

    pub async fn item(
        &self,
        net: &network::Client,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<Item, Error> {
        let response = request(net, self.api.item(self.user, self.token, id), cancel).await?;
        emby::parse_item(&response).map_err(|_| super::unavailable())
    }

    pub async fn episodes(
        &self,
        net: &network::Client,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<Vec<Item>, Error> {
        let mut result = Vec::new();
        let mut start = 0;
        while start < MAX_EPISODES {
            let response = request(
                net,
                self.api
                    .episodes(self.user, self.token, id, start, PAGE_SIZE),
                cancel,
            )
            .await?;
            let page = emby::parse_page(&response).map_err(|_| super::unavailable())?;
            let count = u32::try_from(page.items.len()).unwrap_or(u32::MAX);
            result.extend(
                page.items
                    .into_iter()
                    .take(MAX_EPISODES.saturating_sub(start) as usize),
            );
            start = start.saturating_add(count);
            if count == 0
                || page
                    .total_record_count
                    .map_or(count < PAGE_SIZE, |total| start >= total)
            {
                break;
            }
        }
        Ok(result)
    }

    pub async fn playback(
        &self,
        net: &network::Client,
        id: &str,
        position_ms: u64,
        preference: StreamPreference,
    ) -> Result<(PlaySource, Reporter), Error> {
        let profile = if cfg!(target_family = "wasm") {
            DeviceProfile::Browser
        } else if cfg!(target_os = "android") {
            DeviceProfile::Android
        } else {
            DeviceProfile::Mpv
        };
        let response = request(
            net,
            self.api.playback_info(
                (self.user, self.token),
                id,
                profile,
                position_ms,
                preference,
            ),
            &CancelToken::new(),
        )
        .await?;
        let playback = self
            .api
            .playback(&response, self.token, id, position_ms, preference)
            .map_err(|_| super::unavailable())?;
        Ok((
            playback.source,
            Reporter {
                api: self.api.clone(),
                network: net.clone(),
                token: self.token.clone(),
                user: self.user.to_owned(),
                check_in: playback.check_in,
            },
        ))
    }
}

async fn request(
    net: &network::Client,
    request: HttpRequest,
    cancel: &CancelToken,
) -> Result<HttpResponse, Error> {
    let response = iptv_import::on_demand::detail(net, request, cancel)
        .await
        .map_err(|error| {
            if matches!(error, ImportError::Network { .. }) {
                Error::unavailable(EMBY_UNREACHABLE)
            } else {
                super::unavailable()
            }
        })?;
    match response.status {
        401 | 403 => Err(Error::unavailable(EMBY_SIGN_IN)),
        _ if response.is_success() => Ok(response),
        _ => Err(super::unavailable()),
    }
}

impl Runtime {
    /// Resolve catalog artwork through the saved account and the bounded image client.
    /// Dropping this future stops its download. `turn` (the caller's place among
    /// its parallel downloads) is given back only once the download has ended.
    pub async fn vod_emby_artwork(
        &self,
        key: Key,
        reference: String,
        turn: impl crate::MaybeSend + 'static,
    ) -> Option<Vec<u8>> {
        let services = self.services();
        let source = services
            .read(move |store| {
                let source = iptv_library::SourceId(key.source);
                if !store.source_policy(source)?.enabled {
                    return Ok(None);
                }
                store.source(source)
            })
            .await
            .ok()??;
        let SourceConfig::Emby(credentials) = source.source.config else {
            return None;
        };
        let account = Account::new(&credentials).ok()?;
        let request = account.api.artwork(&reference, account.token)?;
        let network = services.ports().network.clone();
        let settings = services.settings();
        // Dropping the join only detaches the task: this end closes with the caller.
        let (_viewer, mut gone) = futures_channel::oneshot::channel::<()>();
        let response = services
            .spawn(async move {
                let _turn = turn;
                let mut download = std::pin::pin!(async move {
                    let client = network
                        .client(&network::NetworkConfig {
                            max_streamed_bytes: 4 << 20,
                            max_buffered_bytes: 4 << 20,
                            request_timeout: CHECK_IN_TIMEOUT,
                            allow_files: false,
                            ..crate::settings::network_config(&settings)
                        })
                        .ok()?;
                    client.fetch(request).await.ok()
                });
                std::future::poll_fn(move |cx| {
                    if std::pin::Pin::new(&mut gone).poll(cx).is_ready() {
                        return std::task::Poll::Ready(None);
                    }
                    download.as_mut().poll(cx)
                })
                .await
            })
            .await
            .ok()??;
        response.is_success().then_some(response.body)
    }
}

pub(super) struct Reporter {
    api: Client,
    network: network::Client,
    token: Secret,
    user: String,
    check_in: CheckIn,
}

enum Delivery {
    Accepted,
    Rejected,
    Retry,
}

enum TerminalResult {
    Synced,
    Rejected,
    Retry(TerminalReport),
}

#[derive(PartialEq, Eq)]
enum PlayedReport {
    Pending,
    /// Accepted before the stop. Reassert it once the stop reaches Emby.
    AfterStop,
    Settled,
}

/// The unfinished portion of a stop and its independent played marker.
struct TerminalReport {
    check_in: CheckIn,
    stop: Option<u64>,
    played: PlayedReport,
    rejected: bool,
}

#[derive(Default)]
struct Completion {
    synced: AtomicBool,
    pending: Mutex<Option<TerminalReport>>,
}

impl Completion {
    fn pending(&self) -> std::sync::MutexGuard<'_, Option<TerminalReport>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn record(&self, result: TerminalResult) {
        match result {
            TerminalResult::Synced => self.synced.store(true, Ordering::Release),
            TerminalResult::Rejected => {}
            TerminalResult::Retry(report) => *self.pending() = Some(report),
        }
    }
}

impl Reporter {
    async fn report(&self, event: PlaybackEvent, position: u64) {
        Self::send(
            &self.network,
            self.api
                .check_in(&self.token, &self.check_in, event, position),
            &[0],
        )
        .await;
    }

    async fn send(net: &network::Client, mut request: HttpRequest, delays_ms: &[u64]) -> Delivery {
        request.timeout = Some(CHECK_IN_TIMEOUT);
        for &delay in delays_ms {
            if delay > 0 {
                net.sleep(Duration::from_millis(delay)).await;
            }
            match net.fetch(request.clone()).await {
                Ok(response) if response.is_success() => return Delivery::Accepted,
                Ok(response) if !matches!(response.status, 408 | 429 | 500..=599) => {
                    return Delivery::Rejected;
                }
                _ => {}
            }
        }
        Delivery::Retry
    }

    async fn finish(
        account: &Account<'_>,
        net: &network::Client,
        mut report: TerminalReport,
        delays_ms: &[u64],
    ) -> TerminalResult {
        let mut stopped = false;
        if let Some(position) = report.stop {
            let request = account.api.check_in(
                account.token,
                &report.check_in,
                PlaybackEvent::Stopped,
                position,
            );
            match Self::send(net, request, delays_ms).await {
                Delivery::Accepted => {
                    report.stop = None;
                    stopped = true;
                }
                Delivery::Rejected => {
                    report.stop = None;
                    report.rejected = true;
                }
                Delivery::Retry => {}
            }
        }
        if report.played == PlayedReport::Pending
            || (report.played == PlayedReport::AfterStop && stopped)
        {
            let request = account
                .api
                .mark_played(account.user, account.token, &report.check_in);
            report.played = match Self::send(net, request, delays_ms).await {
                Delivery::Accepted if report.stop.is_some() => PlayedReport::AfterStop,
                Delivery::Accepted => PlayedReport::Settled,
                Delivery::Rejected => {
                    report.rejected = true;
                    PlayedReport::Settled
                }
                Delivery::Retry => PlayedReport::Pending,
            };
        }
        if report.stop.is_some() || report.played == PlayedReport::Pending {
            return TerminalResult::Retry(report);
        }
        if report.rejected {
            TerminalResult::Rejected
        } else {
            TerminalResult::Synced
        }
    }

    async fn run(
        self,
        mut samples: watch::Receiver<Sample>,
        start: u64,
        completion: Arc<Completion>,
    ) {
        self.report(PlaybackEvent::Started, start).await;
        let (position, ended) = loop {
            if samples.changed().await.is_err() {
                break (samples.borrow().position, false);
            }
            let sample = *samples.borrow_and_update();
            if sample.stopped {
                break (sample.position, sample.ended);
            }
            self.report(PlaybackEvent::Progress, sample.position).await;
        };
        let account = Account {
            api: self.api.clone(),
            user: &self.user,
            token: &self.token,
        };
        let report = TerminalReport {
            check_in: self.check_in.clone(),
            stop: Some(position),
            played: if ended {
                PlayedReport::Pending
            } else {
                PlayedReport::Settled
            },
            rejected: false,
        };
        let pending = Self::finish(&account, &self.network, report, &[0, 250, 500]).await;
        completion.record(pending);
        self.stop_encoding().await;
    }

    async fn stop_encoding(&self) {
        if let Some(mut request) = self.api.stop_encoding(&self.token, &self.check_in) {
            request.timeout = Some(CHECK_IN_TIMEOUT);
            let _ = self.network.fetch(request).await;
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    position: u64,
    stopped: bool,
    ended: bool,
}

#[derive(Default)]
pub(super) struct Sessions(Mutex<SessionState>);

type Identity = (Key, String);

struct Pending {
    url: String,
    title: Identity,
    reporter: Reporter,
}

#[derive(Default)]
struct SessionState {
    pending: VecDeque<Pending>,
    stopping: VecDeque<Checkpoint>,
    replay_number: u64,
    active: Option<Active>,
    tail: Option<tokio::sync::oneshot::Receiver<()>>,
    drained: Option<mpsc::Receiver<()>>,
}

struct Checkpoint {
    title: Identity,
    progress: Progress,
    completion: Arc<Completion>,
    last_replay: u64,
    updated_at: crate::time::Instant,
}

impl Checkpoint {
    fn visible_since(&self, since: crate::time::Instant) -> bool {
        self.updated_at >= since || !self.completion.synced.load(Ordering::Acquire)
    }
}

struct Active {
    url: String,
    samples: watch::Sender<Sample>,
    checkpoint: Checkpoint,
}

impl SessionState {
    fn schedule(
        &mut self,
        services: &Services,
        task: impl std::future::Future<Output = ()> + crate::MaybeSend + 'static,
    ) {
        let (done, done_rx) = tokio::sync::oneshot::channel();
        let (drained, drained_rx) = mpsc::channel();
        let previous = self.tail.replace(done_rx);
        self.drained = Some(drained_rx);
        let _task = services.spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            task.await;
            let _ = done.send(());
            let _ = drained.send(());
        });
    }

    fn stop(&mut self, mut active: Active, progress: Progress, ended: bool) {
        active.checkpoint.progress = progress;
        active.checkpoint.updated_at = crate::time::Instant::now();
        active.samples.send_replace(Sample {
            position: progress.position_ms,
            stopped: true,
            ended,
        });
        self.stopping
            .retain(|item| item.title != active.checkpoint.title);
        self.stopping.push_back(active.checkpoint);
        if self.stopping.len() > 16 {
            self.stopping.pop_front();
        }
    }
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, SessionState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn reserve(
        &self,
        services: &Services,
        source: &PlaySource,
        key: Key,
        incarnation: String,
        reporter: Reporter,
    ) {
        let mut state = self.lock();
        // The same URL already carries the same server playback session.
        state.pending.retain(|item| item.url != source.url);
        state.pending.push_back(Pending {
            url: source.url.clone(),
            title: (key, incarnation),
            reporter,
        });
        if state.pending.len() > 16
            && let Some(item) = state.pending.pop_front()
        {
            state.schedule(services, async move { item.reporter.stop_encoding().await });
        }
    }

    /// A successful Emby read is a chance to replay one failed terminal
    /// report for this account. Serialize it with starts and stops so an
    /// older position cannot arrive after a newer session starts.
    pub(super) fn retry_terminal(
        &self,
        services: &Services,
        account: &Account<'_>,
        net: &network::Client,
        source: i64,
        incarnation: &str,
    ) {
        let mut state = self.lock();
        if state.active.is_some() {
            return;
        }
        // Give other failed titles their turn even if the first report
        // continues to receive a transient error.
        let Some(index) = state
            .stopping
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.title.0.source == source
                    && item.title.1 == incarnation
                    && item.completion.pending().is_some()
            })
            .min_by_key(|(_, item)| item.last_replay)
            .map(|(index, _)| index)
        else {
            return;
        };
        state.replay_number += 1;
        let replay_number = state.replay_number;
        let item = &mut state.stopping[index];
        item.last_replay = replay_number;
        let completion = item.completion.clone();
        let Some(report) = completion.pending().take() else {
            return;
        };
        let api = account.api.clone();
        let user = account.user.to_owned();
        let token = account.token.clone();
        let net = net.clone();
        let work = services.clone();
        let incarnation = incarnation.to_owned();
        state.schedule(services, async move {
            let source = iptv_library::SourceId(source);
            let pending = match work.vod().progress_source(source, incarnation).await {
                Ok(ProgressSource::Enabled) => {
                    let account = Account {
                        api,
                        user: &user,
                        token: &token,
                    };
                    Reporter::finish(&account, &net, report, &[0]).await
                }
                Ok(ProgressSource::Replaced) => TerminalResult::Rejected,
                Ok(ProgressSource::Disabled) | Err(_) => TerminalResult::Retry(report),
            };
            completion.record(pending);
        });
    }

    /// A server read can race a check-in. While the local sample is newer,
    /// prefer it for this exact title and account incarnation.
    pub fn recent(
        &self,
        key: &Key,
        incarnation: &str,
        since: crate::time::Instant,
    ) -> Option<Progress> {
        let state = self.lock();
        let matches = |item: &Checkpoint| item.title.0 == *key && item.title.1 == incarnation;
        state
            .active
            .as_ref()
            .map(|active| &active.checkpoint)
            .filter(|item| matches(item))
            .or_else(|| {
                state
                    .stopping
                    .iter()
                    .find(|item| matches(item) && item.visible_since(since))
            })
            .map(|item| item.progress)
    }

    pub fn recent_episodes(
        &self,
        source: i64,
        incarnation: &str,
        since: crate::time::Instant,
    ) -> Vec<(Key, Progress)> {
        let state = self.lock();
        state
            .active
            .iter()
            .map(|active| &active.checkpoint)
            .chain(state.stopping.iter().rev())
            .filter(|item| {
                item.title.0.source == source
                    && item.title.0.kind == iptv_core::vod::Kind::Episode
                    && item.title.1 == incarnation
                    && item.visible_since(since)
            })
            .map(|item| (item.title.0.clone(), item.progress))
            .collect()
    }

    pub fn observe(&self, services: &Services, source: &PlaySource, progress: Progress) {
        let position = progress.position_ms;
        let mut state = self.lock();
        if let Some(active) = &mut state.active
            && active.url == source.url
        {
            active.checkpoint.progress = progress;
            active.checkpoint.updated_at = crate::time::Instant::now();
            let previous = active.samples.borrow().position;
            if position.abs_diff(previous) >= 5_000 {
                active.samples.send_replace(Sample {
                    position,
                    stopped: false,
                    ended: false,
                });
            }
            return;
        }
        let Some(index) = state.pending.iter().position(|item| item.url == source.url) else {
            return;
        };
        let Some(Pending {
            url,
            title,
            reporter,
        }) = state.pending.remove(index)
        else {
            return;
        };
        if let Some(previous) = state.active.take() {
            let progress = previous.checkpoint.progress;
            state.stop(previous, progress, false);
        }
        let (samples, changes) = watch::channel(Sample {
            position,
            stopped: false,
            ended: false,
        });
        let completion = Arc::new(Completion::default());
        state.active = Some(Active {
            url,
            samples,
            checkpoint: Checkpoint {
                title,
                progress,
                completion: completion.clone(),
                last_replay: 0,
                updated_at: crate::time::Instant::now(),
            },
        });
        state.schedule(services, reporter.run(changes, position, completion));
    }

    pub fn stop(&self, services: &Services, source: &PlaySource, progress: Progress, ended: bool) {
        let mut state = self.lock();
        if let Some(index) = state.pending.iter().position(|item| item.url == source.url)
            && let Some(item) = state.pending.remove(index)
        {
            state.schedule(services, async move { item.reporter.stop_encoding().await });
        }
        if state
            .active
            .as_ref()
            .is_some_and(|active| active.url == source.url)
            && let Some(active) = state.active.take()
        {
            state.stop(active, progress, ended);
        }
    }

    pub fn drain(&self, services: &Services, deadline: crate::time::Instant) -> bool {
        let done = {
            let mut state = self.lock();
            if let Some(active) = state.active.take() {
                let progress = active.checkpoint.progress;
                state.stop(active, progress, false);
            }
            let pending = std::mem::take(&mut state.pending);
            if !pending.is_empty() {
                state.schedule(services, async move {
                    for item in pending {
                        item.reporter.stop_encoding().await;
                    }
                });
            }
            state.drained.take()
        };
        if let Some(done) = done
            && services.has_workers()
        {
            done.recv_timeout(deadline.saturating_duration_since(crate::time::Instant::now()))
                .is_ok()
        } else {
            true
        }
    }
}
