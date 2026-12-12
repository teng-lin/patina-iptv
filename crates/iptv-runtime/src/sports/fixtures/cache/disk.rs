//! One bounded, owner-local schedule file per ESPN league.
use super::{Cache, CachedRecord, Entry, FixtureCoverage, FixtureWindow, RETENTION, Services};
use crate::sports::fixtures::{MAX_RECORDS, espn_discovery_league, relevant};
use iptv_core::sports::{
    Interval, LeagueKey,
    leagues::{LEAGUES, matchup_for},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const VERSION: u8 = 1;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub(super) struct State {
    pub(super) enabled: bool,
    generation: u64,
    purged: bool,
    attempted: BTreeMap<LeagueKey, Interval>,
    writing: BTreeMap<LeagueKey, u64>,
}

#[derive(Serialize, Deserialize)]
struct Schedule {
    version: u8,
    interval: Interval,
    fetched_at: i64,
    records: Vec<CachedRecord>,
}

fn path(services: &Services, league: &str) -> Option<PathBuf> {
    iptv_core::sports::leagues::league(league)?.espn?;
    services.ports().file_storage.then(|| {
        services
            .directory()
            .join(format!("sports-espn-{league}.json"))
    })
}

impl State {
    pub(super) fn revoke(&mut self, services: &Services) {
        self.generation = self.generation.wrapping_add(1);
        self.attempted.clear();
        self.writing.clear();
        if self.purged {
            return;
        }
        self.purged = true;
        for league in LEAGUES.iter().filter(|league| league.espn.is_some()) {
            if let Some(path) = path(services, league.key) {
                drop(services.files().remove(path));
            }
        }
    }
}

impl Cache {
    pub(in crate::sports) async fn restore(
        &self,
        windows: &[FixtureWindow],
        now: i64,
        services: &Services,
    ) {
        let (generation, reads) = {
            let mut state = self.0.borrow_mut();
            if !state.consent || !state.visible || !state.disk.enabled || !services.is_current() {
                return;
            }
            let reads = windows
                .iter()
                .filter_map(|window| {
                    if state.cache.contains_key(window)
                        || state.disk.attempted.get(window.league()) == Some(&window.interval())
                    {
                        return None;
                    }
                    espn_discovery_league(&window.league().0)?;
                    let path = path(services, &window.league().0)?;
                    state
                        .disk
                        .attempted
                        .insert(window.league().clone(), window.interval());
                    Some((window.clone(), path))
                })
                .collect::<Vec<_>>();
            (state.disk.generation, reads)
        };
        if reads.is_empty() {
            return;
        }
        let reader = services.clone();
        let Ok(entries) = services
            .spawn_blocking(move || {
                reads
                    .into_iter()
                    .filter_map(|(window, path)| {
                        let bytes = reader.files().read(&path)?;
                        let entry = Schedule::decode(&bytes, &window, now)?;
                        Some((window, entry))
                    })
                    .collect::<Vec<_>>()
            })
            .await
        else {
            return;
        };
        let mut state = self.0.borrow_mut();
        if !services.is_current() || !state.consent || state.disk.generation != generation {
            return;
        }
        for (window, entry) in entries {
            if !state.cache.contains_key(&window) {
                state.insert(window, entry);
            }
        }
    }
}

impl super::Lease {
    pub(super) async fn save(&self, services: &Services) {
        let Some(path) = path(services, &self.window.league().0) else {
            return;
        };
        let (generation, schedule) = {
            let mut state = self.cache.borrow_mut();
            if !state.disk.enabled || !state.consent {
                return;
            }
            let Some(entry) = state.cache.get(&self.window) else {
                return;
            };
            let schedule = Schedule {
                version: VERSION,
                interval: self.window.interval(),
                fetched_at: entry.fetched_at,
                records: entry.records.values().cloned().collect(),
            };
            state
                .disk
                .writing
                .insert(self.window.league().clone(), self.ticket);
            (state.disk.generation, schedule)
        };
        let Ok(Ok(bytes)) = services
            .spawn_blocking(move || serde_json::to_vec(&schedule))
            .await
        else {
            return;
        };
        let mut state = self.cache.borrow_mut();
        if bytes.len() <= MAX_BYTES
            && services.is_current()
            && state.consent
            && state.disk.generation == generation
            && state.disk.writing.get(self.window.league()) == Some(&self.ticket)
        {
            state.disk.purged = false;
            drop(services.files().write(path, bytes));
        }
    }
}

impl Schedule {
    fn decode(bytes: &[u8], window: &FixtureWindow, now: i64) -> Option<Entry> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let data: Self = serde_json::from_slice(bytes).ok()?;
        if data.version != VERSION
            || data.records.len() > MAX_RECORDS
            || !(0..RETENTION).contains(&now.saturating_sub(data.fetched_at))
            || !data.interval.overlaps(window.interval())
        {
            return None;
        }
        let mut records = BTreeMap::new();
        for mut cached in data.records {
            let identity = &cached.record.identity;
            if identity.provider == "espn"
                && cached.observed_at <= data.fetched_at
                && (0..RETENTION).contains(&now.saturating_sub(cached.observed_at))
                && relevant(&cached.record, window)
            {
                let key = identity.clone();
                let record = &mut cached.record;
                // Older schedules wrote known roles in away-first order for every league.
                let preferred = matchup_for(&key.league).display_order;
                if record
                    .matchup()
                    .venue_order()
                    .is_some_and(|order| order != preferred)
                {
                    record.event.participants.swap(0, 1);
                    record.roles.swap(0, 1);
                    if let Some(scores) = &mut record.event.scores {
                        scores.swap(0, 1);
                    }
                    if record.matchup_names.len() == 2 {
                        record.matchup_names.swap(0, 1);
                    }
                    if record.matchup_abbreviations.len() == 2 {
                        record.matchup_abbreviations.swap(0, 1);
                    }
                }
                records.insert(key, cached);
            }
        }
        Some(Entry {
            records,
            coverage: FixtureCoverage::Partial,
            fetched_at: data.fetched_at,
            degraded: data.interval != window.interval(),
            live_grace: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_legacy_home_first_scores_and_names_follow_their_teams() {
        let league = LeagueKey("premier-league".into());
        let interval = Interval::new(1_800_000_000, 1_800_007_200).unwrap();
        let start = interval.start();
        let window = FixtureWindow::new(league, interval).unwrap();
        let data = serde_json::json!({
            "version": 1,
            "interval": interval,
            "fetched_at": start,
            "records": [{
                "observed_at": start,
                "record": {
                    "identity": {
                        "provider": "espn", "sport": "soccer",
                        "league": "premier-league", "event": "generated-final"
                    },
                    "event": {
                        "key": "generated-final", "league": "premier-league",
                        "participants": [
                            {"key": "calderby", "name": "Calderby Rovers", "initials": "CAL"},
                            {"key": "thornwick", "name": "Thornwick United", "initials": "THU"}
                        ],
                        "interval": interval,
                        "status": "Final", "scores": [0, 3]
                    },
                    "roles": ["Away", "Home"],
                    "matchup_names": [["Calderby"], ["Thornwick"]],
                    "matchup_abbreviations": [["CAL"], ["THU"]],
                    "broadcasts": [], "logos": [], "directory_logos": []
                }
            }]
        });
        let bytes = serde_json::to_vec(&data).unwrap();
        let entry = Schedule::decode(&bytes, &window, start + 1).unwrap();
        let record = &entry.records.values().next().unwrap().record;
        assert_eq!(record.event.participants[0].key.0, "thornwick");
        assert_eq!(record.event.scores, Some([3, 0]));
        use iptv_core::sports::VenueRole::{Away, Home};
        assert_eq!(record.roles, [Home, Away]);
        assert_eq!(record.matchup_names[0], ["Thornwick"]);
        assert_eq!(record.matchup_abbreviations[0], ["THU"]);
    }
}
