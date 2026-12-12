//! Native ESPN discovery. The site responses establish individual observations only.
use super::cache::{DEADLINE, MAX_RETRY_AFTER};
use super::scoreboard::{
    COLLEGE_SCOREBOARD_BYTES, ProviderTeam, date_bounds, fetch, fixture_client,
    parse_scoreboard_for, parse_teams_for, successful,
};
use super::{
    FixtureBatch, FixtureCoverage, FixtureError, FixtureProvider, FixtureRecord, FixtureWindow,
    MAX_BODY, MAX_RECORDS, espn_discovery_league, relevant,
};
use crate::network::{Client, NetFuture, Network};
use crate::store_service::Services;
use crate::time::Instant;
use chrono::{DateTime, Days, NaiveDate, Utc};
use iptv_core::sports::leagues::{EspnLeague, EventShape, LEAGUES, League};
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
const MAX_DAILY_COLLEGE_BASKETBALL_RECORDS: usize = 128;
const MAX_DAYS: usize = 20;
// An eight-day browsing window spans at most eleven UTC dates after padding.
const EXPANDED_LEAGUE_CACHED_DAYS: usize = 12;
const TEAMS_LIMIT: usize = 40;
const TEAMS_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const TEAMS_RETRY: Duration = Duration::from_secs(15 * 60);
const LIVE_TTL: Duration = Duration::from_secs(60);
const SCHEDULE_TTL: Duration = Duration::from_secs(15 * 60);

type TeamDirectory = BTreeMap<TeamKey, ProviderTeam>;
type DayRecords = Arc<[FixtureRecord]>;
type ScoreboardDay = (&'static str, NaiveDate);

pub(in crate::sports) struct Espn {
    sample_paused: bool,
    client: Client,
    college_client: Client,
    services: Services,
    requests: Semaphore,
    state: Mutex<State>,
    #[cfg(test)]
    loopback: Option<String>,
}

#[derive(Default)]
struct State {
    epoch: u64,
    blocked_until: Option<Instant>,
    cached: BTreeMap<&'static str, BTreeMap<NaiveDate, CachedDay>>,
    loading: BTreeMap<ScoreboardDay, Arc<AsyncMutex<()>>>,
    teams: BTreeMap<&'static str, DirectoryEntry>,
}

#[derive(Default)]
struct DirectoryEntry {
    teams: Arc<TeamDirectory>,
    next_fetch: Option<Instant>,
}

struct CachedDay {
    records: DayRecords,
    observed: Instant,
    ttl: Duration,
}

impl Espn {
    pub(in crate::sports) fn new(
        network: &dyn Network,
        services: Services,
    ) -> Result<Self, FixtureError> {
        Self::with_clients(network, services, "Patina-Sports", false)
    }

    fn with_clients(
        network: &dyn Network,
        services: Services,
        agent: &str,
        local: bool,
    ) -> Result<Self, FixtureError> {
        let client = fixture_client(network, agent, local, MAX_BODY)?;
        let college_client = fixture_client(network, agent, local, COLLEGE_SCOREBOARD_BYTES)?;
        Ok(Self {
            sample_paused: false,
            client,
            college_client,
            services,
            requests: Semaphore::new(MAX_CONCURRENT),
            state: Mutex::new(State::default()),
            #[cfg(test)]
            loopback: None,
        })
    }

    /// Use the same normalized observations for a standalone diagnostic.
    pub(in crate::sports) fn for_coverage(mut self) -> Self {
        self.sample_paused = true;
        self
    }

    fn league(&self, key: &str) -> Option<&'static League> {
        if self.sample_paused {
            super::espn_league(key)
        } else {
            espn_discovery_league(key)
        }
    }

    #[cfg(test)]
    pub(super) fn for_loopback(
        network: &dyn Network,
        services: Services,
        address: std::net::SocketAddr,
    ) -> Self {
        assert!(address.ip().is_loopback());
        let mut source =
            Self::with_clients(network, services, "Patina-Fixture-Evaluation", true).unwrap();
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
        endpoint: &EspnLeague,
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
        let client = if college_basketball(endpoint) && path.starts_with("/scoreboard?") {
            &self.college_client
        } else {
            &self.client
        };
        let response = fetch(
            client,
            format!(
                "{}/apis/site/v2/sports/{}/{}{path}",
                self.origin(),
                endpoint.sport,
                endpoint.league
            ),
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
        league: &'static League,
        endpoint: &EspnLeague,
        date: NaiveDate,
        epoch: u64,
        cancel: &CancelToken,
    ) -> Result<DayRecords, FixtureError> {
        let key = (league.key, date);
        let gate = {
            let mut state = self.state();
            state.check(epoch, cancel)?;
            state.loading.retain(|_, gate| Arc::strong_count(gate) > 1);
            Arc::clone(state.loading.entry(key).or_default())
        };
        let _loading = gate.lock().await;
        {
            let state = self.state();
            state.check(epoch, cancel)?;
            let now = Instant::now();
            if let Some(entry) = state
                .cached
                .get(league.key)
                .and_then(|days| days.get(&date))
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
            .and_then(|interval| FixtureWindow::new(LeagueKey(league.key.to_owned()), interval))
            .ok_or(FixtureError::InvalidResponse)?;
        let body = self
            .json(endpoint, scoreboard_path(endpoint, date), epoch, cancel)
            .await?;
        let batch = parse_scoreboard_for(&body, &window, PROVIDER, false)?;
        if batch.records.len() > daily_limit(endpoint) {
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
            league,
            date,
            CachedDay {
                records: records.clone(),
                observed: Instant::now(),
                ttl,
            },
        );
        Ok(records)
    }

    async fn teams(
        &self,
        league: &'static League,
        endpoint: &EspnLeague,
        epoch: u64,
        cancel: &CancelToken,
    ) -> Arc<TeamDirectory> {
        {
            let mut state = self.state();
            let now = Instant::now();
            if state.check(epoch, cancel).is_err() {
                return state.team_directory(league.key);
            }
            let directory = state.teams.entry(league.key).or_default();
            if directory.next_fetch.is_some_and(|next| now < next) {
                return directory.teams.clone();
            }
            directory.next_fetch = Some(now + TEAMS_RETRY);
        }
        let directory = self
            .json(
                endpoint,
                format!("/teams?limit={TEAMS_LIMIT}"),
                epoch,
                cancel,
            )
            .await
            .and_then(|body| parse_teams_for(&body, PROVIDER, league));
        let mut state = self.state();
        if state.check_epoch(epoch, cancel).is_ok()
            && let Ok(directory) = directory
            && !directory.is_empty()
            && directory.len() <= TEAMS_LIMIT
        {
            let cached = state.teams.entry(league.key).or_default();
            cached.teams = Arc::new(
                directory
                    .into_iter()
                    .map(|team| (team.team.key.clone(), team))
                    .collect(),
            );
            cached.next_fetch = Some(Instant::now() + TEAMS_TTL);
        }
        state.team_directory(league.key)
    }
}

fn college_basketball(endpoint: &EspnLeague) -> bool {
    matches!(
        endpoint.league,
        "mens-college-basketball" | "womens-college-basketball"
    )
}

fn daily_limit(endpoint: &EspnLeague) -> usize {
    if college_basketball(endpoint) {
        MAX_DAILY_COLLEGE_BASKETBALL_RECORDS
    } else {
        MAX_DAILY_RECORDS
    }
}

fn scoreboard_path(endpoint: &EspnLeague, date: NaiveDate) -> String {
    let mut path = format!(
        "/scoreboard?dates={}&limit={}",
        date.format("%Y%m%d"),
        daily_limit(endpoint)
    );
    if let Some(group) = endpoint.scoreboard_group {
        use std::fmt::Write as _;
        write!(path, "&groups={group}").expect("writing to a String");
    }
    path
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

    fn team_directory(&self, league: &str) -> Arc<TeamDirectory> {
        self.teams
            .get(league)
            .map(|entry| entry.teams.clone())
            .unwrap_or_default()
    }

    fn cache(&mut self, league: &'static League, date: NaiveDate, entry: CachedDay) {
        let days = self.cached.entry(league.key).or_default();
        let limit = if matches!(league.key, "nba" | "nfl") {
            MAX_DAYS
        } else {
            EXPANDED_LEAGUE_CACHED_DAYS
        };
        if days.len() == limit
            && !days.contains_key(&date)
            && let Some((&oldest, _)) = days.iter().min_by_key(|(_, day)| day.observed)
        {
            days.remove(&oldest);
        }
        days.insert(date, entry);
    }
}

impl FixtureProvider for Espn {
    fn leagues(&self) -> Vec<LeagueKey> {
        LEAGUES
            .iter()
            .filter(|league| self.league(league.key).is_some())
            .map(|league| LeagueKey(league.key.to_owned()))
            .collect()
    }

    fn supports(&self, key: &LeagueKey) -> bool {
        self.league(&key.0).is_some()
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
            let configured = self
                .league(&window.league().0)
                .ok_or(FixtureError::Unsupported)?;
            let endpoint = configured.espn.as_ref().ok_or(FixtureError::Unsupported)?;
            // Leave time for the owner to accept observed records before its
            // hard deadline, even if another league holds the HTTP permits.
            let cutoff = Instant::now() + DEADLINE - Duration::from_millis(250);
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
            let time_for_request =
                || Instant::now() + self.client.config().request_timeout < cutoff;
            for pair in days.chunks(MAX_CONCURRENT) {
                if any_day && !time_for_request() {
                    // Publish the days already observed if the next pair
                    // could consume the rest of the owner lookup deadline.
                    break;
                }
                let day = |date| {
                    self.services
                        .timeout_at(cutoff, self.day(configured, endpoint, date, epoch, &cancel))
                };
                let first = day(pair[0]);
                let second = async {
                    let date = *pair.get(1)?;
                    Some(day(date).await)
                };
                let (first, second) = tokio::join!(first, second);
                for result in [Some(first), second].into_iter().flatten() {
                    let observed = match result.unwrap_or(Err(FixtureError::Transport)) {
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
                        if records.len() == MAX_RECORDS && !records.contains_key(&key) {
                            // Dates arrive in priority order. A dense window
                            // remains a bounded partial observation.
                            continue;
                        }
                        if let Some(previous) = records.insert(key.clone(), record.clone())
                            && previous != *record
                        {
                            conflicts.insert(key);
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
            if !records.is_empty() && configured.shape == EventShape::TeamMatch {
                // Keep an optional directory lookup from consuming the time
                // left to publish successfully observed games.
                let teams = if time_for_request() {
                    self.services
                        .timeout_at(cutoff, self.teams(configured, endpoint, epoch, &cancel))
                        .await
                        .unwrap_or_else(|_| self.state().team_directory(configured.key))
                } else {
                    self.state().team_directory(configured.key)
                };
                for record in &mut records {
                    for (index, participant) in record.event.participants.iter_mut().enumerate() {
                        if let Some(team) = teams.get(&participant.key) {
                            *participant = team.team.clone();
                            if let Some(names) = record.matchup_names.get_mut(index) {
                                names.extend(team.names.iter().cloned());
                                names.sort_unstable();
                                names.dedup();
                            }
                            if let Some((abbreviations, abbreviation)) = record
                                .matchup_abbreviations
                                .get_mut(index)
                                .zip(team.abbreviation.as_ref())
                                && !abbreviations.contains(abbreviation)
                            {
                                abbreviations.push(abbreviation.clone());
                            }
                            record.directory_logos.extend(team.logos.iter().cloned());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_league_retains_its_own_bounded_day_history() {
        let mut state = State::default();
        let first = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let now = Instant::now();
        for league in LEAGUES
            .iter()
            .filter(|league| league.espn.is_some_and(|espn| espn.discovery_enabled))
        {
            for offset in 0..MAX_DAYS as u64 {
                let date = first.checked_add_days(Days::new(offset)).unwrap();
                state.cache(
                    league,
                    date,
                    CachedDay {
                        records: Arc::from([]),
                        observed: now + Duration::from_secs(offset),
                        ttl: SCHEDULE_TTL,
                    },
                );
            }
        }
        for league in ["nba", "nfl"] {
            assert!(state.cached[league].contains_key(&first));
            assert_eq!(state.cached[league].len(), MAX_DAYS);
        }
        for league in [
            "mlb",
            "ncaaf",
            "nhl",
            "premier-league",
            "champions-league",
            "ncaab",
            "ncaawb",
            "europa-league",
            "conference-league",
            "ncaah",
            "championship",
            "la-liga",
            "ligue-1",
            "bundesliga",
            "serie-a",
        ] {
            assert!(!state.cached[league].contains_key(&first));
            assert_eq!(state.cached[league].len(), EXPANDED_LEAGUE_CACHED_DAYS);
        }
    }
}
