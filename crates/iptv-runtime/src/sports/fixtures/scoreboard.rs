//! Development-only evaluator for generated scoreboard and team-directory responses.
use super::{
    FixtureBatch, FixtureCoverage, FixtureError, FixtureProvider, FixtureRecord, FixtureWindow,
    LogoCandidate, MAX_BODY, MAX_RECORDS, Role, relevant,
};
use crate::network::{Client, NetFuture, Network, NetworkConfig};
use chrono::{DateTime, Days, Utc};
use iptv_core::sports::{
    BroadcastOffer, Event, EventKey, EventStatus, FixtureRef, Interval, Team, TeamKey,
};
use iptv_import::{CancelToken, Fetch};
use iptv_providers::{HttpRequest, content_url};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const PROVIDER: &str = "generated-scoreboard";
const SPORT: &str = "basketball";
const LEAGUE: &str = "nba";
const NOMINAL_GAME_SECONDS: i64 = 135 * 60;

/// A generated scoreboard reader. It cannot address a real fixture endpoint.
pub struct ScoreboardMock {
    origin: String,
    client: Client,
}

impl std::fmt::Debug for ScoreboardMock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ScoreboardMock")
            .finish_non_exhaustive()
    }
}

impl ScoreboardMock {
    /// Opens a dedicated, uncredentialed client to an explicitly local test server.
    pub fn new(network: &dyn Network, origin: &str) -> Result<Self, FixtureError> {
        let origin = origin.trim_end_matches('/');
        let authority = origin
            .strip_prefix("http://")
            .ok_or(FixtureError::Unsupported)?;
        if authority.contains(['/', '#', '?', '@'])
            || content_url::LoopbackOrigin::picked_playlist(origin).is_none()
        {
            return Err(FixtureError::Unsupported);
        }
        let config = NetworkConfig {
            user_agent: "Patina-Fixture-Evaluation".into(),
            request_timeout: Duration::from_secs(5),
            read_timeout: Duration::from_secs(3),
            max_redirects: 0,
            max_streamed_bytes: MAX_BODY as u64,
            max_buffered_bytes: MAX_BODY,
            allow_files: false,
            #[cfg(debug_assertions)]
            allow_private_fixture: true,
        };
        let client = network
            .client(&config)
            .map_err(|_| FixtureError::Transport)?;
        Ok(Self {
            origin: origin.to_owned(),
            client,
        })
    }
}

impl FixtureProvider for ScoreboardMock {
    fn supports(&self, league: &iptv_core::sports::LeagueKey) -> bool {
        league.0 == LEAGUE
    }

    fn fixtures(
        &self,
        window: FixtureWindow,
        cancel: CancelToken,
    ) -> NetFuture<'_, Result<FixtureBatch, FixtureError>> {
        Box::pin(async move {
            if cancel.is_canceled() {
                return Err(FixtureError::Canceled);
            }
            if window.league().0 != LEAGUE {
                return Err(FixtureError::Unsupported);
            }
            let from = DateTime::<Utc>::from_timestamp(window.interval().start(), 0)
                .and_then(|time| time.date_naive().checked_sub_days(Days::new(1)))
                .ok_or(FixtureError::InvalidResponse)?;
            let to = DateTime::<Utc>::from_timestamp(window.interval().end().saturating_sub(1), 0)
                .and_then(|time| time.date_naive().checked_add_days(Days::new(1)))
                .ok_or(FixtureError::InvalidResponse)?;
            let from = from.format("%Y%m%d");
            let to = to.format("%Y%m%d");
            let request = HttpRequest::get(format!(
                "{}/apis/site/v2/sports/{SPORT}/{LEAGUE}/scoreboard?dates={from}-{to}&limit={MAX_RECORDS}",
                self.origin
            )).with_header("Accept", "application/json");
            let response = self.client.fetch(request).await.map_err(|error| {
                if error.kind == iptv_import::FetchErrorKind::TooLarge {
                    FixtureError::LimitExceeded
                } else {
                    FixtureError::Transport
                }
            })?;
            if cancel.is_canceled() {
                return Err(FixtureError::Canceled);
            }
            match response.status {
                200..=299 => parse_scoreboard(&response.body, &window),
                401 | 403 => Err(FixtureError::Unsupported),
                429 | 503 if response.retry_after().is_some() || response.status == 429 => {
                    let seconds = retry_after(response.retry_after(), crate::time::now_unix());
                    Err(FixtureError::RateLimited(Duration::from_secs(seconds)))
                }
                _ => Err(FixtureError::Transport),
            }
        })
    }
}

fn retry_after(value: Option<&str>, now: i64) -> u64 {
    value
        .and_then(|value| {
            value.trim().parse::<u64>().ok().or_else(|| {
                let deadline = DateTime::parse_from_rfc2822(value.trim()).ok()?.timestamp();
                Some(deadline.saturating_sub(now).max(0) as u64)
            })
        })
        .unwrap_or(60)
}

fn document(bytes: &[u8]) -> Result<Value, FixtureError> {
    if bytes.len() > MAX_BODY {
        return Err(FixtureError::LimitExceeded);
    }
    serde_json::from_slice(bytes).map_err(|_| FixtureError::InvalidResponse)
}

/// Normalizes one generated NBA scoreboard without trusting envelope success or an empty list.
/// Completeness requires an explicit test-server coverage witness; an undocumented upstream
/// has no authority to assert that this response includes all schedule pages.
pub fn parse_scoreboard(
    bytes: &[u8],
    window: &FixtureWindow,
) -> Result<FixtureBatch, FixtureError> {
    if window.league().0 != LEAGUE {
        return Err(FixtureError::Unsupported);
    }
    let json = document(bytes)?;
    let rows = json["events"]
        .as_array()
        .ok_or(FixtureError::InvalidResponse)?;
    if rows.len() > MAX_RECORDS {
        return Err(FixtureError::LimitExceeded);
    }
    let mut unique = BTreeMap::new();
    let mut complete = certified(&json["coverage"], window, rows.len());
    let mut conflicts = BTreeSet::new();
    for row in rows {
        let Some(event_id) = identifier(&row["id"]) else {
            complete = false;
            continue;
        };
        let Some(competitions) = row["competitions"].as_array() else {
            complete = false;
            continue;
        };
        if competitions.is_empty() || competitions.len() > 8 {
            complete = false;
            continue;
        }
        for value in competitions {
            let Some(record) = normalize(event_id, row, value, window) else {
                complete = false;
                continue;
            };
            let identity = record.identity.clone();
            if let Some(old) = unique.insert(identity.clone(), record.clone())
                && old != record
            {
                conflicts.insert(identity);
                complete = false;
            }
            if unique.len() > MAX_RECORDS {
                return Err(FixtureError::LimitExceeded);
            }
        }
    }
    for key in conflicts {
        unique.remove(&key);
    }
    Ok(FixtureBatch {
        records: unique
            .into_values()
            .filter(|record| relevant(record, window))
            .collect(),
        coverage: if complete {
            FixtureCoverage::Complete
        } else {
            FixtureCoverage::Partial
        },
    })
}

fn certified(value: &Value, scope: &FixtureWindow, count: usize) -> bool {
    value["complete"].as_bool() == Some(true)
        && value.get("nextPage").is_some_and(Value::is_null)
        && value["totalEvents"].as_u64() == Some(count as u64)
        && count < MAX_RECORDS
        && timestamp(&value["from"]).is_some_and(|from| from <= scope.interval().start())
        && timestamp(&value["to"]).is_some_and(|to| to >= scope.interval().end())
}

fn normalize(
    id: &str,
    row: &Value,
    competition: &Value,
    scope: &FixtureWindow,
) -> Option<FixtureRecord> {
    let competition_id = identifier(&competition["id"])?;
    let competitors = competition["competitors"].as_array()?;
    if competitors.len() != 2 {
        return None;
    }
    let kind = &competition.get("status").unwrap_or(&row["status"])["type"];
    let status = status(kind);
    let explicit_tbd = competition["dateValid"].as_bool() == Some(false)
        || kind["name"].as_str() == Some("STATUS_TBD");
    let interval = if explicit_tbd {
        None
    } else {
        let start = timestamp(&competition["date"]).or_else(|| timestamp(&row["date"]))?;
        let end = start.checked_add(NOMINAL_GAME_SECONDS)?;
        Some(Interval::new(start, end)?)
    };
    let participants: Option<Vec<_>> = competitors.iter().map(participant).collect();
    let mut participants = participants?;
    if participants[0].team.key == participants[1].team.key {
        return None;
    }
    participants.sort_by(|first, second| {
        role_order(first.role)
            .cmp(&role_order(second.role))
            .then_with(|| first.team.key.cmp(&second.team.key))
    });
    let scores = if matches!(status, EventStatus::Live | EventStatus::Final) {
        participants[0]
            .score
            .zip(participants[1].score)
            .map(|(first, second)| [first, second])
    } else {
        None
    };
    let reference = FixtureRef {
        provider: PROVIDER.into(),
        sport: SPORT.into(),
        league: scope.league().0.clone(),
        event: format!("{id}:{competition_id}"),
    };
    let key = EventKey(iptv_store_sqlite::inspection_digest([
        reference.provider.as_str(),
        reference.sport.as_str(),
        reference.league.as_str(),
        reference.event.as_str(),
    ]));
    let season = row["season"]["year"]
        .as_u64()
        .filter(|year| (1900..=2200).contains(year))
        .map(|year| year.to_string());
    let roles = participants
        .iter()
        .map(|participant| participant.role)
        .collect();
    let logos = participants
        .iter()
        .flat_map(|participant| participant.logos.iter().cloned())
        .collect();
    let participants = participants
        .into_iter()
        .map(|participant| participant.team)
        .collect();
    Some(FixtureRecord {
        identity: reference,
        event: Event {
            key,
            league: scope.league().clone(),
            participants,
            interval,
            status,
            scores,
        },
        roles,
        season,
        edition: label(&row["season"]["slug"]).map(str::to_owned),
        broadcasts: broadcasts(competition),
        logos,
    })
}

fn broadcasts(competition: &Value) -> Vec<BroadcastOffer> {
    let mut offers = Vec::new();
    if let Some(rows) = competition["geoBroadcasts"].as_array() {
        for broadcast in rows.iter().take(12) {
            let Some(network) = label(&broadcast["media"]["shortName"]) else {
                continue;
            };
            offers.push(BroadcastOffer {
                network: network.to_owned(),
                affiliate: label(&broadcast["media"]["affiliate"]).map(str::to_owned),
                language: label(&broadcast["lang"]).map(str::to_owned),
                region: label(&broadcast["market"]["type"]).map(str::to_owned),
            });
        }
    }
    if let Some(rows) = competition["broadcasts"].as_array() {
        for names in rows
            .iter()
            .take(8)
            .filter_map(|row| row["names"].as_array())
        {
            for network in names.iter().take(8).filter_map(label) {
                if !offers.iter().any(|offer| offer.network == network) && offers.len() < 16 {
                    offers.push(BroadcastOffer {
                        network: network.to_owned(),
                        affiliate: None,
                        language: None,
                        region: None,
                    });
                }
            }
        }
    }
    offers
}

/// A provider-scoped directory entry. Names alone never rewrite a canonical local follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderTeam {
    /// Provider-scoped discovery identity and safe display text.
    pub team: Team,
    /// Candidate marks needing their own rights and network policy.
    pub logos: Vec<LogoCandidate>,
}

/// Normalizes a generated team directory, rejecting overlong and contradictory entries.
pub fn parse_teams(bytes: &[u8]) -> Result<Vec<ProviderTeam>, FixtureError> {
    let json = document(bytes)?;
    let rows = json["sports"][0]["leagues"][0]["teams"]
        .as_array()
        .ok_or(FixtureError::InvalidResponse)?;
    if rows.len() > MAX_RECORDS {
        return Err(FixtureError::LimitExceeded);
    }
    let mut teams = BTreeMap::new();
    for row in rows {
        let team = provider_team(&row["team"]).ok_or(FixtureError::InvalidResponse)?;
        if let Some(previous) = teams.insert(team.team.key.clone(), team.clone())
            && previous != team
        {
            return Err(FixtureError::InvalidResponse);
        }
    }
    Ok(teams.into_values().collect())
}

struct Participant {
    team: Team,
    logos: Vec<LogoCandidate>,
    role: Role,
    score: Option<u16>,
}

fn participant(value: &Value) -> Option<Participant> {
    let provider = provider_team(&value["team"])?;
    let score = value["score"]
        .as_u64()
        .and_then(|score| u16::try_from(score).ok())
        .or_else(|| value["score"].as_str()?.parse().ok());
    let role = match value["homeAway"].as_str() {
        Some("home") => Role::Home,
        Some("away") => Role::Away,
        _ => Role::Unspecified,
    };
    Some(Participant {
        team: provider.team,
        logos: provider.logos,
        role,
        score,
    })
}

fn provider_team(value: &Value) -> Option<ProviderTeam> {
    let id = identifier(&value["id"])?;
    let name = label(&value["displayName"]).or_else(|| label(&value["shortDisplayName"]))?;
    let key = TeamKey(format!("fixture:{PROVIDER}:{SPORT}:{LEAGUE}:{id}"));
    let marks = value["logos"]
        .as_array()
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|logo| {
            artwork(
                &key,
                &logo["href"],
                logo["rel"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .find(|rel| matches!(*rel, "dark" | "light")),
            )
        });
    let logos = artwork(&key, &value["logo"], None)
        .into_iter()
        .chain(marks)
        .collect();
    let initials = label(&value["abbreviation"])
        .filter(|s| s.chars().count() <= 5)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            name.split_whitespace()
                .filter_map(|part| part.chars().next())
                .take(3)
                .flat_map(char::to_uppercase)
                .collect()
        });
    Some(ProviderTeam {
        team: Team {
            key,
            name: name.to_owned(),
            initials,
        },
        logos,
    })
}

fn artwork(team: &TeamKey, value: &Value, variant: Option<&str>) -> Option<LogoCandidate> {
    let href = value.as_str()?;
    if href.len() > 512
        || !href.starts_with("https://")
        || href.contains(['#', '?'])
        || content_url::validate_uncredentialed_http(href).is_err()
        || content_url::validate(href).is_err()
    {
        return None;
    }
    Some(LogoCandidate {
        team: team.clone(),
        href: href.to_owned(),
        variant: variant.map(str::to_owned),
    })
}

fn status(kind: &Value) -> EventStatus {
    match kind["name"].as_str() {
        Some("STATUS_POSTPONED") => EventStatus::Postponed,
        Some("STATUS_CANCELED") => EventStatus::Canceled,
        Some("STATUS_TBD") => EventStatus::Unknown,
        _ => match kind["state"].as_str() {
            Some("pre") => EventStatus::Scheduled,
            Some("in") => EventStatus::Live,
            Some("post") if kind["completed"].as_bool() == Some(true) => EventStatus::Final,
            _ => EventStatus::Unknown,
        },
    }
}

fn role_order(role: Role) -> u8 {
    match role {
        Role::Away => 0,
        Role::Home => 1,
        Role::Unspecified => 2,
    }
}

fn label(value: &Value) -> Option<&str> {
    let text = value.as_str()?.trim();
    (!text.is_empty() && text.len() <= 120 && !text.chars().any(char::is_control)).then_some(text)
}

fn identifier(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    (!text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)))
    .then_some(text)
}

fn timestamp(value: &Value) -> Option<i64> {
    Some(
        DateTime::parse_from_rfc3339(value.as_str()?)
            .ok()?
            .timestamp(),
    )
}
