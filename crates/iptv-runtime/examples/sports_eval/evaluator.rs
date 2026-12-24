//! Imports a scrubbed copy of a playlist into a disposable profile, then reads
//! Sports through the runtime's public entry points: the ones the app uses.
//!
//! Every value that leaves this module is a number, a bool or a fixed word.
//! Problems are fixed sentences, so a name, link or listing cannot reach them.

use iptv_core::sports::{EventKey, Interval, LeagueKey, WatchStatus};
use iptv_providers::{
    SecretUrl,
    m3u::{M3uPlaylist, parse_m3u},
    model::{M3uSourceConfig, Source, SourceConfig},
};
use iptv_runtime::inspection::InspectionControl;
use iptv_runtime::sports::fixtures::{
    FixtureConsent, FixtureCoverage, FixtureRecord, FixtureWindow, SyntheticProvider,
    parse_scoreboard,
};
use iptv_runtime::sports::{SportsOption, SportsSnapshot, league_enabled, roster_team_key};
use iptv_runtime::{Ports, Runtime, data, model::DatabaseKey};
use iptv_settings::{Settings, Value};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DAY: i64 = 86_400;
const MAX_FILE: u64 = 512 << 20;
const IMPORT_LIMIT: Duration = Duration::from_secs(600);
const USAGE: &str = "usage: sports_eval --playlist FILE --guide FILE \
(--schedule FILE | --public-schedule) [--labels FILE] [--resolver FILE] [--samples N]";

type Problem = &'static str;
/// One suggestion: the game, the playlist row, and whether the guide confirmed it.
type Pick = (EventKey, usize, bool);

#[derive(Default)]
struct Options {
    playlist: Option<PathBuf>,
    guide: Option<PathBuf>,
    schedule: Option<PathBuf>,
    public_schedule: bool,
    labels: Option<PathBuf>,
    resolver: Option<PathBuf>,
    samples: usize,
}

impl Options {
    fn parse(args: &[OsString]) -> Result<Self, Problem> {
        let mut options = Self {
            samples: 21,
            ..Self::default()
        };
        let mut args = args.iter();
        while let Some(flag) = args.next() {
            if flag == "--public-schedule" {
                options.public_schedule = true;
                continue;
            }
            let value = args.next().ok_or(USAGE)?;
            let slot = match flag.to_str() {
                Some("--playlist") => &mut options.playlist,
                Some("--guide") => &mut options.guide,
                Some("--schedule") => &mut options.schedule,
                Some("--labels") => &mut options.labels,
                Some("--resolver") => &mut options.resolver,
                Some("--samples") => {
                    options.samples = value
                        .to_str()
                        .and_then(|text| text.parse().ok())
                        .filter(|count| (1..=1_000).contains(count))
                        .ok_or(USAGE)?;
                    continue;
                }
                _ => return Err(USAGE),
            };
            *slot = Some(value.into());
        }
        if options.schedule.is_some() == options.public_schedule {
            return Err(USAGE);
        }
        Ok(options)
    }
}

/// The answer key. Rows are playlist positions, so the file needs no names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Labels {
    rows: Vec<RowLabel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowLabel {
    shape: Shape,
    /// Copies of one feed share a number. Finding any copy finds the feed.
    feed: u32,
    /// Schedule event ids this row really carries and its evidence supports.
    games: BTreeSet<String>,
}

/// Fixed words, so a private answer key cannot put a label in the report.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
enum Shape {
    TeamFeed,
    InformalTeam,
    RegionalFeed,
    NumberedSlot,
    GuideListing,
    Duplicate,
    Trap,
    Unrelated,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Self::TeamFeed => "team-feed",
            Self::InformalTeam => "informal-team",
            Self::RegionalFeed => "regional-feed",
            Self::NumberedSlot => "numbered-slot",
            Self::GuideListing => "guide-listing",
            Self::Duplicate => "duplicate",
            Self::Trap => "trap",
            Self::Unrelated => "unrelated",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Score {
    feeds: usize,
    correct: usize,
    wrong: usize,
    missed: usize,
    abstained_right: usize,
    abstained_wrong: usize,
    needs_correction: usize,
}

struct Reading {
    picks: BTreeSet<Pick>,
    unmapped: usize,
    /// Reads that hit a budget, so the guide was only partly searched.
    truncated: usize,
    /// The scored read was one of them.
    partial: bool,
    /// Possible options that the playback check admitted. Always zero.
    possible_admitted: usize,
    confirmed_admitted: usize,
    latency: Vec<Duration>,
    games: usize,
    schedule_failed: usize,
    ids: BTreeMap<String, EventKey>,
}

/// Evaluates `args` and returns the report.
pub(crate) fn run(args: &[OsString]) -> Result<String, Problem> {
    let options = Options::parse(args)?;
    let playlist = read(options.playlist.as_deref())?;
    let guide = options.guide.as_deref().ok_or(USAGE)?;
    let guide = std::fs::canonicalize(guide).map_err(|_| "cannot read an input file")?;
    let guide = guide.to_str().ok_or("cannot use the guide's file name")?;
    let schedule = options
        .schedule
        .as_deref()
        .map(|path| read(Some(path)))
        .transpose()?;
    let labels = options
        .labels
        .as_deref()
        .map(|path| -> Result<Labels, Problem> {
            serde_json::from_slice(&read(Some(path))?).map_err(|_| "the answer key is invalid")
        })
        .transpose()?;
    let resolver = options
        .resolver
        .as_deref()
        .map(|path| read(Some(path)))
        .transpose()?;
    if let Some(bytes) = &resolver
        && iptv_core::resolver::Resolver::parse(bytes).is_none()
    {
        // The app ignores an invalid package. Scoring that would look like "no effect".
        return Err("the resolver package is invalid");
    }

    let parsed = parse_m3u(&String::from_utf8_lossy(&playlist));
    if parsed.error.is_some() || parsed.channels.items.is_empty() {
        return Err("the playlist has no usable channels");
    }
    let scrubbed = scrub(&parsed);
    let rows: BTreeMap<String, usize> = parse_m3u(&scrubbed)
        .channels
        .items
        .iter()
        .enumerate()
        .map(|(row, channel)| (channel.id.as_str().to_owned(), row))
        .collect();
    if let Some(labels) = &labels
        && labels.rows.len() != parsed.channels.items.len()
    {
        return Err("the answer key and playlist have different lengths");
    }

    let input = Input {
        scrubbed: &scrubbed,
        rows: &rows,
        guide,
        schedule: schedule.as_deref(),
        samples: options.samples,
    };
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "cannot start the evaluator")?;
    let read = |resolver: Option<&[u8]>| {
        tokio::task::LocalSet::new().block_on(&executor, observe(&input, resolver))
    };
    let rules = read(None)?;
    let hinted = resolver
        .as_deref()
        .map(|bytes| read(Some(bytes)))
        .transpose()?;

    if let Some(labels) = &labels
        && labels
            .rows
            .iter()
            .flat_map(|row| &row.games)
            .any(|id| !rules.ids.contains_key(id))
    {
        return Err("the answer key names a game outside the schedule");
    }

    let mut out = Lines::default();
    out.count("channels", parsed.channels.items.len());
    out.count("games", rules.games);
    out.count("schedule_windows_failed", rules.schedule_failed);
    section(&mut out, "rules", &rules, labels.as_ref());
    if let Some(hinted) = &hinted {
        section(&mut out, "hinted", hinted, labels.as_ref());
        let confirmed = |reading: &Reading| -> BTreeSet<Pick> {
            reading
                .picks
                .iter()
                .filter(|pick| pick.2)
                .cloned()
                .collect()
        };
        out.count("hints.added", hinted.picks.difference(&rules.picks).count());
        out.count(
            "hints.removed",
            rules.picks.difference(&hinted.picks).count(),
        );
        let changed = confirmed(&rules)
            .symmetric_difference(&confirmed(hinted))
            .count();
        out.count("hints.confirmed_changed", changed);
        // Two partial reads can differ without any help from a hint.
        if changed != 0 && !rules.partial && !hinted.partial {
            return Err("a suggestion changed a confirmed airing");
        }
    }
    if [Some(&rules), hinted.as_ref()]
        .into_iter()
        .flatten()
        .any(|reading| reading.possible_admitted != 0)
    {
        return Err("a suggestion passed the playback check");
    }
    Ok(out.0)
}

fn read(path: Option<&Path>) -> Result<Vec<u8>, Problem> {
    use std::io::Read as _;
    let file = std::fs::File::open(path.ok_or(USAGE)?).map_err(|_| "cannot read an input file")?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read an input file")?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("an input file is too large");
    }
    Ok(bytes)
}

/// Keeps what matching reads: names, groups, guide ids and shifts. Drops every
/// link, including the header's guide address, which an import would download.
fn scrub(playlist: &M3uPlaylist) -> String {
    let groups: BTreeMap<_, _> = playlist
        .groups
        .iter()
        .map(|group| (&group.id, group.name.as_str()))
        .collect();
    let quoted = |text: &str| text.replace('"', "'").replace(['\r', '\n'], " ");
    let mut out = String::from("#EXTM3U\n");
    for (row, channel) in playlist.channels.items.iter().enumerate() {
        out.push_str("#EXTINF:-1");
        let mut attribute = |name: &str, value: &str| {
            let _ = write!(out, " {name}=\"{}\"", quoted(value));
        };
        if let Some(id) = &channel.epg_id {
            attribute("tvg-id", id);
        }
        if let Some(name) = &channel.epg_name {
            attribute("tvg-name", name);
        }
        if let Some(minutes) = channel.epg_shift_minutes {
            attribute("tvg-shift", &(f64::from(minutes) / 60.0).to_string());
        }
        if channel.radio {
            attribute("radio", "true");
        }
        let names: Vec<_> = channel
            .groups
            .iter()
            .filter_map(|id| groups.get(id).copied())
            .collect();
        if !names.is_empty() {
            attribute("group-title", &names.join(";"));
        }
        // `.invalid` never resolves (RFC 2606).
        let _ = writeln!(
            out,
            ",{}\nhttps://stream.invalid/{row}.ts",
            channel.name.replace(['\r', '\n'], " ")
        );
    }
    out
}

struct Input<'a> {
    scrubbed: &'a str,
    rows: &'a BTreeMap<String, usize>,
    guide: &'a str,
    schedule: Option<&'a [u8]>,
    samples: usize,
}

/// A profile that exists for one reading, encrypted with a key nothing keeps.
struct Profile {
    owner: Rc<Runtime>,
    _directory: tempfile::TempDir,
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.owner.drain_services();
    }
}

impl Profile {
    async fn open(input: &Input<'_>, resolver: Option<&[u8]>) -> Result<Self, Problem> {
        const FAILED: Problem = "cannot create the temporary profile";
        let directory = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = directory.path();
        if let Some(bytes) = resolver {
            std::fs::write(path.join("resolvers.json"), bytes).map_err(|_| FAILED)?;
        }
        let playlist = path.join("evaluated.m3u");
        std::fs::write(&playlist, input.scrubbed).map_err(|_| FAILED)?;
        let mut settings = Settings::new();
        settings
            .set("epg.update", Value::choice("on_request"))
            .map_err(|_| FAILED)?;
        std::fs::write(path.join("settings.json"), settings.to_json_string())
            .map_err(|_| FAILED)?;

        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|_| FAILED)?;
        let owner = Rc::new(Runtime::new(Ports::new(path.into(), move |_| {
            Ok(DatabaseKey::from_bytes(key))
        })));
        owner.bind_tasks(
            |task| drop(tokio::task::spawn_local(task)),
            |duration| Box::pin(tokio::time::sleep(duration)),
        );
        owner.bind(|_| ());
        owner.load_settings();
        owner.start_services();
        let profile = Self {
            owner,
            _directory: directory,
        };
        let location = playlist.to_str().ok_or(FAILED)?;
        profile.import(location, input.guide).await?;
        Ok(profile)
    }

    async fn import(&self, playlist: &str, guide: &str) -> Result<(), Problem> {
        const FAILED: Problem = "cannot import the playlist and guide";
        let (send, receive) = futures_channel::oneshot::channel();
        let send = std::cell::RefCell::new(Some(send));
        data::start_import(
            &self.owner,
            data::Job {
                source: Source {
                    name: "Evaluated".into(),
                    config: SourceConfig::M3u(M3uSourceConfig {
                        location: SecretUrl::new(playlist),
                        user_agent: None,
                        referrer: None,
                        origin: None,
                    }),
                },
                epg_url: Some(data::ImportGuide::Required(SecretUrl::new(guide))),
                stored: None,
                purpose: data::Purpose::Add,
                edit: false,
            },
            move |update| {
                if let data::Update::Done(result) = update
                    && let Some(send) = send.borrow_mut().take()
                {
                    let _ = send.send(result.is_ok());
                }
            },
        );
        let finished = tokio::time::timeout(IMPORT_LIMIT, receive).await;
        if !matches!(finished, Ok(Ok(true))) {
            return Err(FAILED);
        }
        let sources = self.owner.shown_source();
        if let Some(guide) = sources.and_then(|id| self.owner.pending_import_completion(id)) {
            tokio::time::timeout(IMPORT_LIMIT, guide)
                .await
                .map_err(|_| FAILED)?;
        }
        Ok(())
    }
}

async fn observe(input: &Input<'_>, resolver: Option<&[u8]>) -> Result<Reading, Problem> {
    let profile = Profile::open(input, resolver).await?;
    let owner = &profile.owner;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|age| i64::try_from(age.as_secs()).ok())
        .ok_or("invalid clock")?;
    let window = Interval::new(now - DAY, now + 4 * DAY).ok_or("invalid clock")?;
    let mut ids = BTreeMap::new();
    if let Some(bytes) = input.schedule {
        let (records, found) = parse_schedule(bytes, window)?;
        ids = found;
        owner.set_synthetic_sports_provider(Some(Arc::new(SyntheticProvider::new(
            records,
            FixtureCoverage::Partial,
        ))));
    } else if !owner.configure_espn_sports() {
        return Err("the public schedule is unavailable");
    }
    owner.set_sports_fixtures_visible(true);
    owner.set_sports_fixture_consent(FixtureConsent::OptedIn);
    let mut schedule_failed = 0;
    for scope in owner.sports_fixture_windows(window) {
        let refreshed = owner.refresh_sports_fixtures(scope, now).await;
        schedule_failed += usize::from(refreshed.is_err());
    }

    let query = async || {
        let answer = owner.query_sports(window, now, InspectionControl::default());
        let snapshot = answer.await.map_err(|_| "cannot read Sports")?;
        if snapshot.guide_read_failed() {
            return Err("cannot read the imported guide");
        }
        Ok::<_, Problem>(snapshot)
    };
    // The first read also saves automatic matches. Later reads reuse them.
    query().await?;
    let mut latency = Vec::with_capacity(input.samples);
    let mut snapshot = None::<SportsSnapshot>;
    let mut truncated = 0;
    for _ in 0..input.samples {
        let started = Instant::now();
        let read = query().await?;
        latency.push(started.elapsed());
        let partial = read.guide_read_truncated();
        truncated += usize::from(partial);
        // Score a complete read when there is one.
        if !partial
            || snapshot
                .as_ref()
                .is_none_or(SportsSnapshot::guide_read_truncated)
        {
            snapshot = Some(read);
        }
    }
    latency.sort_unstable();
    let snapshot = snapshot.ok_or(USAGE)?;

    let mut reading = Reading {
        picks: BTreeSet::new(),
        unmapped: 0,
        truncated,
        partial: snapshot.guide_read_truncated(),
        possible_admitted: 0,
        confirmed_admitted: 0,
        latency,
        games: snapshot.fresh_fixture_event_keys().len(),
        schedule_failed,
        ids,
    };
    for choice in &snapshot.options {
        let confirmed = match choice.option.status {
            WatchStatus::Confirmed => true,
            WatchStatus::Possible => false,
            _ => continue,
        };
        let admitted = admitted(owner, choice, now).await;
        if confirmed {
            reading.confirmed_admitted += usize::from(admitted);
        } else {
            reading.possible_admitted += usize::from(admitted);
        }
        match pick(&snapshot, choice, input.rows, confirmed) {
            Some(pick) => drop(reading.picks.insert(pick)),
            None => reading.unmapped += 1,
        }
    }
    Ok(reading)
}

/// Whether the check before tuning a live channel accepts this choice.
async fn admitted(owner: &Runtime, choice: &SportsOption, now: i64) -> bool {
    owner
        .revalidate_sports(choice.clone(), now, InspectionControl::default())
        .await
        .is_ok()
}

fn pick(
    snapshot: &SportsSnapshot,
    choice: &SportsOption,
    rows: &BTreeMap<String, usize>,
    confirmed: bool,
) -> Option<Pick> {
    let option = &choice.option;
    let row = *rows.get(&option.channel.channel)?;
    let game = snapshot.links.game_of(&option.event);
    snapshot
        .fixture_event_keys()
        .contains(game)
        .then(|| (game.clone(), row, confirmed))
}

/// Reads `{"league": scoreboard}`, each in the public scoreboard's shape, and
/// identifies teams as the public adapter does.
fn parse_schedule(
    bytes: &[u8],
    window: Interval,
) -> Result<(Vec<FixtureRecord>, BTreeMap<String, EventKey>), Problem> {
    const INVALID: Problem = "the schedule is invalid";
    let leagues: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let mut records = Vec::new();
    let mut ids = BTreeMap::new();
    for (league, scoreboard) in leagues {
        if !league_enabled(&league) {
            return Err("the schedule has an unsupported league");
        }
        let league = LeagueKey(league);
        let scope = FixtureWindow::new(league.clone(), window).ok_or(INVALID)?;
        let batch =
            parse_scoreboard(scoreboard.to_string().as_bytes(), &scope).map_err(|_| INVALID)?;
        for mut record in batch.records {
            let provider = std::mem::replace(&mut record.identity.provider, "espn".into());
            for team in &mut record.event.participants {
                team.key.0 = team.key.0.replacen(&provider, "espn", 1);
                if let Some(key) = roster_team_key(&league, team) {
                    team.key = key;
                }
            }
            let (event, _) = record.identity.event.split_once(':').ok_or(INVALID)?;
            if ids
                .insert(event.to_owned(), record.event.key.clone())
                .is_some()
            {
                return Err("the schedule repeats a game");
            }
            records.push(record);
        }
    }
    Ok((records, ids))
}

#[derive(Default)]
struct Lines(String);

impl Lines {
    fn count(&mut self, name: &str, value: usize) {
        self.fact(name, &value.to_string());
    }

    fn fact(&mut self, name: &str, value: &str) {
        if !self.0.is_empty() {
            self.0.push('\n');
        }
        let _ = write!(self.0, "{name} {value}");
    }
}

fn section(out: &mut Lines, name: &str, reading: &Reading, labels: Option<&Labels>) {
    let games = |confirmed: bool| -> BTreeSet<_> {
        let picks = reading.picks.iter().filter(|pick| pick.2 == confirmed);
        picks.map(|pick| &pick.0).collect()
    };
    let (confirmed, possible) = (games(true), games(false));
    let suggested: BTreeSet<_> = reading.picks.iter().map(|pick| pick.1).collect();
    let mut count = |field: &str, value| out.count(&format!("{name}.{field}"), value);
    count("games_confirmed", confirmed.len());
    count(
        "games_possible_only",
        possible.difference(&confirmed).count(),
    );
    count(
        "games_without_channel",
        reading.games - confirmed.union(&possible).count(),
    );
    count("channels_suggested", suggested.len());
    count("options", reading.picks.len());
    count("options_unmapped", reading.unmapped);
    count("confirmed_admitted", reading.confirmed_admitted);
    count("possible_admitted", reading.possible_admitted);
    let micros = |rank: usize| {
        let index = (reading.latency.len() * rank).div_ceil(100).max(1) - 1;
        usize::try_from(reading.latency[index].as_micros()).unwrap_or(usize::MAX)
    };
    // The fastest read is the least disturbed by other work on the machine.
    count("latency_us_min", micros(0));
    count("latency_us_median", micros(50));
    count("latency_us_p95", micros(95));
    count("latency_samples", reading.latency.len());
    count("reads_truncated", reading.truncated);
    count("scored_partial_read", usize::from(reading.partial));
    let Some(labels) = labels else { return };
    let by_shape = score(labels, reading);
    let mut total = Score::default();
    for score in by_shape.values() {
        total.add(*score);
    }
    total.print(out, &format!("{name}.score"));
    for (shape, score) in by_shape {
        score.print(out, &format!("{name}.{}", shape.name()));
    }
}

impl Score {
    fn fields(&mut self) -> [(&'static str, &mut usize); 7] {
        [
            ("feeds", &mut self.feeds),
            ("correct", &mut self.correct),
            ("wrong", &mut self.wrong),
            ("missed", &mut self.missed),
            ("abstained_right", &mut self.abstained_right),
            ("abstained_wrong", &mut self.abstained_wrong),
            ("needs_correction", &mut self.needs_correction),
        ]
    }

    fn add(&mut self, mut other: Self) {
        for ((_, total), (_, part)) in self.fields().into_iter().zip(other.fields()) {
            *total += *part;
        }
    }

    fn print(mut self, out: &mut Lines, name: &str) {
        for (field, value) in self.fields() {
            out.count(&format!("{name}.{field}"), *value);
        }
    }
}

/// Scores game and feed pairs. A feed's copies count once.
fn score(labels: &Labels, reading: &Reading) -> BTreeMap<Shape, Score> {
    type Games<'a> = BTreeSet<&'a EventKey>;
    let mut feeds = BTreeMap::<(Shape, u32), (Games<'_>, Games<'_>)>::new();
    for label in &labels.rows {
        let truth = label.games.iter().filter_map(|id| reading.ids.get(id));
        let feed = feeds.entry((label.shape, label.feed)).or_default();
        feed.0.extend(truth);
    }
    for (game, row, _) in &reading.picks {
        let label = &labels.rows[*row];
        if let Some(feed) = feeds.get_mut(&(label.shape, label.feed)) {
            feed.1.insert(game);
        }
    }
    let mut scores = BTreeMap::<Shape, Score>::new();
    for ((shape, _), (truth, found)) in feeds {
        let score = scores.entry(shape).or_default();
        let wrong = found.difference(&truth).count();
        let missed = truth.difference(&found).count();
        score.feeds += 1;
        score.correct += truth.intersection(&found).count();
        score.wrong += wrong;
        score.missed += missed;
        score.abstained_right += usize::from(found.is_empty() && truth.is_empty());
        score.abstained_wrong += usize::from(found.is_empty() && !truth.is_empty());
        score.needs_correction += usize::from(wrong + missed > 0);
    }
    scores
}
