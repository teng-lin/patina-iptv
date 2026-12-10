//! Native ESPN NBA discovery. The site responses establish individual observations only.
use super::cache::{DEADLINE, MAX_RETRY_AFTER};
use super::scoreboard::{
    LEAGUE, ProviderTeam, SITE_PATH, date_bounds, fetch, fixture_client, parse_scoreboard_for,
    parse_teams_for, successful,
};
use super::{
    FixtureBatch, FixtureCoverage, FixtureError, FixtureProvider, FixtureRecord, FixtureWindow,
    MAX_RECORDS, relevant,
};
use crate::network::{Client, NetFuture, Network};
use crate::time::Instant;
use chrono::{DateTime, Days, NaiveDate, Utc};
use iptv_core::sports::{EventStatus, FixtureRef, Interval, LeagueKey, TeamKey};
use iptv_import::CancelToken;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

const ESPN_ORIGIN: &str = "https://site.api.espn.com";
pub(super) const PROVIDER: &str = "espn";
const MAX_CONCURRENT: usize = 2;
const MAX_DAILY_RECORDS: usize = 64;
const MAX_DAYS: usize = 20;
const TEAMS_LIMIT: usize = 40;
const TEAMS_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const TEAMS_RETRY: Duration = Duration::from_secs(15 * 60);
const LIVE_TTL: Duration = Duration::from_secs(60);
const SCHEDULE_TTL: Duration = Duration::from_secs(15 * 60);

type TeamDirectory = BTreeMap<TeamKey, ProviderTeam>;
type DayRecords = Arc<[FixtureRecord]>;

pub(super) struct Espn {
    client: Client,
    requests: Semaphore,
    state: Mutex<State>,
    #[cfg(test)]
    loopback: Option<String>,
}

#[derive(Default)]
struct State {
    epoch: u64,
    blocked_until: Option<Instant>,
    cached: BTreeMap<NaiveDate, CachedDay>,
    loading: BTreeMap<NaiveDate, Arc<AsyncMutex<()>>>,
    teams: Arc<TeamDirectory>,
    next_team_fetch: Option<Instant>,
}

struct CachedDay {
    records: DayRecords,
    observed: Instant,
    ttl: Duration,
}

impl Espn {
    pub(super) fn new(network: &dyn Network) -> Result<Self, FixtureError> {
        let client = fixture_client(network, "Patina-Sports", false)?;
        Ok(Self::with_client(client))
    }

    fn with_client(client: Client) -> Self {
        Self {
            client,
            requests: Semaphore::new(MAX_CONCURRENT),
            state: Mutex::new(State::default()),
            #[cfg(test)]
            loopback: None,
        }
    }

    #[cfg(test)]
    pub(super) fn for_loopback(network: &dyn Network, address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        let client = fixture_client(network, "Patina-Fixture-Evaluation", true).unwrap();
        let mut source = Self::with_client(client);
        source.loopback = Some(format!("http://{address}"));
        source
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn origin(&self) -> &str {
        #[cfg(test)]
        if let Some(origin) = &self.loopback {
            return origin;
        }
        ESPN_ORIGIN
    }

    async fn json(
        &self,
        path: String,
        epoch: u64,
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, FixtureError> {
        let _permit = self
            .requests
            .acquire()
            .await
            .map_err(|_| FixtureError::Canceled)?;
        self.state().check(epoch, cancel)?;
        let response = fetch(
            &self.client,
            format!("{}{SITE_PATH}{path}", self.origin()),
            cancel,
        )
        .await
        .and_then(successful);
        let mut state = self.state();
        state.check_epoch(epoch, cancel)?;
        if let Err(FixtureError::RateLimited(delay)) = &response {
            let until = Instant::now() + (*delay).min(MAX_RETRY_AFTER);
            state.blocked_until = state.blocked_until.max(Some(until));
        }
        response.map(|response| response.body)
    }

    async fn day(
        &self,
        date: NaiveDate,
        epoch: u64,
        cancel: &CancelToken,
    ) -> Result<DayRecords, FixtureError> {
        let gate = {
            let mut state = self.state();
            state.check(epoch, cancel)?;
            state.loading.retain(|_, gate| Arc::strong_count(gate) > 1);
            Arc::clone(state.loading.entry(date).or_default())
        };
        let _loading = gate.lock().await;
        {
            let state = self.state();
            state.check(epoch, cancel)?;
            let now = Instant::now();
            if let Some(entry) = state.cached.get(&date)
                && now.duration_since(entry.observed) < entry.ttl
            {
                return Ok(entry.records.clone());
            }
        }
        let utc_day = date
            .and_hms_opt(0, 0, 0)
            .ok_or(FixtureError::InvalidResponse)?
            .and_utc()
            .timestamp();
        let day_span = 86_400;
        let window = Interval::new(utc_day - day_span, utc_day + 2 * day_span)
            .and_then(|interval| FixtureWindow::new(LeagueKey(LEAGUE.to_owned()), interval))
            .ok_or(FixtureError::InvalidResponse)?;
        let body = self
            .json(
                format!(
                    "/scoreboard?dates={}&limit={MAX_DAILY_RECORDS}",
                    date.format("%Y%m%d")
                ),
                epoch,
                cancel,
            )
            .await?;
        let batch = parse_scoreboard_for(&body, &window, PROVIDER, false)?;
        if batch.records.len() > MAX_DAILY_RECORDS {
            return Err(FixtureError::LimitExceeded);
        }
        let records: DayRecords = batch.records.into();
        let ttl = if records
            .iter()
            .any(|record| record.event.status == EventStatus::Live)
        {
            LIVE_TTL
        } else {
            SCHEDULE_TTL
        };
        let mut state = self.state();
        state.check_epoch(epoch, cancel)?;
        state.cache(
            date,
            CachedDay {
                records: records.clone(),
                observed: Instant::now(),
                ttl,
            },
        );
        Ok(records)
    }

    async fn teams(&self, epoch: u64, cancel: &CancelToken) -> Arc<TeamDirectory> {
        {
            let mut state = self.state();
            let now = Instant::now();
            if state.check(epoch, cancel).is_err()
                || state.next_team_fetch.is_some_and(|next| now < next)
            {
                return state.teams.clone();
            }
            state.next_team_fetch = Some(now + TEAMS_RETRY);
        }
        let directory = self
            .json(format!("/teams?limit={TEAMS_LIMIT}"), epoch, cancel)
            .await
            .and_then(|body| parse_teams_for(&body, PROVIDER));
        let mut state = self.state();
        if state.check_epoch(epoch, cancel).is_ok()
            && let Ok(directory) = directory
            && !directory.is_empty()
            && directory.len() <= TEAMS_LIMIT
        {
            state.teams = Arc::new(
                directory
                    .into_iter()
                    .map(|team| (team.team.key.clone(), team))
                    .collect(),
            );
            state.next_team_fetch = Some(Instant::now() + TEAMS_TTL);
        }
        state.teams.clone()
    }
}

impl State {
    fn check_epoch(&self, epoch: u64, cancel: &CancelToken) -> Result<(), FixtureError> {
        if self.epoch != epoch || cancel.is_canceled() {
            return Err(FixtureError::Canceled);
        }
        Ok(())
    }

    fn check(&self, epoch: u64, cancel: &CancelToken) -> Result<(), FixtureError> {
        self.check_epoch(epoch, cancel)?;
        let now = Instant::now();
        if let Some(until) = self.blocked_until.filter(|until| now < *until) {
            return Err(FixtureError::RateLimited(until.duration_since(now)));
        }
        Ok(())
    }

    fn cache(&mut self, date: NaiveDate, entry: CachedDay) {
        if self.cached.len() == MAX_DAYS
            && !self.cached.contains_key(&date)
            && let Some(oldest) = self
                .cached
                .iter()
                .min_by_key(|(_, day)| day.observed)
                .map(|(day, _)| *day)
        {
            self.cached.remove(&oldest);
        }
        self.cached.insert(date, entry);
    }
}

impl FixtureProvider for Espn {
    fn supports(&self, league: &LeagueKey) -> bool {
        league.0 == LEAGUE
    }

    fn clear_observations(&self) {
        let mut state = self.state();
        *state = State {
            epoch: state.epoch.wrapping_add(1),
            ..State::default()
        };
    }

    fn fixtures(
        &self,
        window: FixtureWindow,
        cancel: CancelToken,
    ) -> NetFuture<'_, Result<FixtureBatch, FixtureError>> {
        Box::pin(async move {
            if !self.supports(window.league()) {
                return Err(FixtureError::Unsupported);
            }
            let started = Instant::now();
            let epoch = self.state().epoch;
            let (from, to) = date_bounds(&window)?;
            let mut days: Vec<_> = (0..MAX_DAYS as u64)
                .map_while(|offset| {
                    from.checked_add_days(Days::new(offset))
                        .filter(|date| *date <= to)
                })
                .collect();
            let priority = DateTime::<Utc>::from_timestamp(crate::time::now_unix(), 0)
                .map_or(from, |now| now.date_naive().clamp(from, to));
            days.sort_by_key(|date| {
                (
                    date.signed_duration_since(priority)
                        .num_days()
                        .unsigned_abs(),
                    *date < priority,
                )
            });
            let mut records = BTreeMap::<FixtureRef, FixtureRecord>::new();
            let mut conflicts = BTreeSet::new();
            let mut any_day = false;
            let mut failure = FixtureError::InvalidResponse;
            let time_for_request = || {
                Instant::now().duration_since(started) + self.client.config().request_timeout
                    < DEADLINE
            };
            for pair in days.chunks(MAX_CONCURRENT) {
                if any_day && !time_for_request() {
                    // Publish the days already observed if the next pair
                    // could consume the rest of the owner lookup deadline.
                    break;
                }
                let first = self.day(pair[0], epoch, &cancel);
                let second = async {
                    let date = *pair.get(1)?;
                    Some(self.day(date, epoch, &cancel).await)
                };
                let (first, second) = tokio::join!(first, second);
                for result in [Some(first), second].into_iter().flatten() {
                    let observed = match result {
                        Ok(observed) => observed,
                        Err(
                            error @ (FixtureError::RateLimited(_)
                            | FixtureError::Unsupported
                            | FixtureError::Canceled),
                        ) => return Err(error),
                        Err(error) => {
                            failure = error;
                            continue;
                        }
                    };
                    any_day = true;
                    for record in observed.iter().filter(|record| relevant(record, &window)) {
                        let key = record.identity.clone();
                        if let Some(previous) = records.insert(key.clone(), record.clone())
                            && previous != *record
                        {
                            conflicts.insert(key);
                        }
                        if records.len() > MAX_RECORDS {
                            return Err(FixtureError::LimitExceeded);
                        }
                    }
                }
            }
            if !any_day {
                return Err(failure);
            }
            for key in conflicts {
                records.remove(&key);
            }
            let mut records: Vec<_> = records.into_values().collect();
            if !records.is_empty() {
                // Keep an optional directory lookup from consuming the time
                // left to publish successfully observed games.
                let teams = if time_for_request() {
                    self.teams(epoch, &cancel).await
                } else {
                    self.state().teams.clone()
                };
                for record in &mut records {
                    for participant in &mut record.event.participants {
                        if let Some(team) = teams.get(&participant.key) {
                            *participant = team.team.clone();
                            for logo in &team.logos {
                                if !record.logos.contains(logo) {
                                    record.logos.push(logo.clone());
                                }
                            }
                        }
                    }
                }
            }
            self.state().check_epoch(epoch, &cancel)?;
            Ok(FixtureBatch {
                records,
                coverage: FixtureCoverage::Partial,
            })
        })
    }
}
