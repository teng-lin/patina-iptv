//! Owner-bound Sports discovery and playback evidence over the published IPTV guide.
#![warn(missing_docs)]

mod directory;
pub(crate) mod fence;
mod fixture_links;
pub mod fixtures;
mod local;
pub(crate) mod reminders;

use crate::inspection::{
    ChannelRef, InspectionControl, InspectionError, InspectionResult, Query, SourceScope,
    SportsDismissal, SportsPreference, TimeWindow, authorized_query, recheck_sports_airing,
};
use crate::{Error, Runtime};
use fixture_links::broadcasters;
use iptv_core::guide::{Schedule, unix_of};
use iptv_core::sports::{
    Event, EventKey, Interval, LeagueKey, TeamKey, WatchOption, WatchStatus, identity::EventLinks,
};
use iptv_library::SourceId;
use iptv_search::ChannelId;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;

/// The catalog owner's Sports fixtures, exact-airing decisions and reminder timers.
#[derive(Default)]
pub(super) struct State {
    fixtures: fixtures::Cache,
    dismissals: fence::State,
    reminders: reminders::State,
}

impl State {
    pub(super) fn quiesce(&self) {
        self.fixtures.visible(false);
        self.reminders.retire();
    }
}

/// Whether eligible local-channel listings establish coverage in the viewed interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GuideCoverage {
    /// No complete authority for this window, including partial coverage or no guide.
    #[default]
    Unknown,
    /// The guide retained evidence past its freshness window or through an input failure.
    Stale,
    /// A fresh, coherent set of usable listings spans each eligible channel's window.
    Complete,
}

/// Durable league and team follows for the profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SportsFollows {
    /// Canonical leagues the viewer follows.
    pub leagues: BTreeSet<LeagueKey>,
    /// Canonical teams the viewer follows.
    pub teams: BTreeSet<TeamKey>,
}

impl From<Vec<SportsPreference>> for SportsFollows {
    fn from(preferences: Vec<SportsPreference>) -> Self {
        let mut follows = Self::default();
        for preference in preferences {
            match preference {
                SportsPreference::League(key) => {
                    follows.leagues.insert(LeagueKey(key));
                }
                SportsPreference::Team(key) => {
                    follows.teams.insert(TeamKey(key));
                }
            }
        }
        follows
    }
}

/// One profile preference keyed by locally canonical sports identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SportsFollow {
    /// Follow a league.
    League(LeagueKey),
    /// Follow a team.
    Team(TeamKey),
}

/// The desired follow state for a league or team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowState {
    /// Add this identity to Following.
    Following,
    /// Remove this identity from Following.
    Unfollowed,
}

/// Discovery, matching and preferences from one accepted owner query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SportsSnapshot {
    /// Event identities shared by group rows, Search and event details.
    pub events: Vec<Event>,
    /// Candidate airings scoped to source, incarnation, event and evidence.
    pub options: Vec<SportsOption>,
    /// Local guide coverage for the queried window.
    pub coverage: GuideCoverage,
    /// Independent fixture coverage for this exact window.
    pub fixture_coverage: fixtures::FixtureCoverage,
    /// Current authorized redirects from original fixture and airing identities.
    pub links: EventLinks,
    /// Profile follows at the time of this snapshot.
    pub follows: SportsFollows,
    search: HashMap<iptv_core::sports::EventKey, Vec<String>>,
    window: Option<Interval>,
    guide_read_error: Option<InspectionError>,
    fixture_events: BTreeSet<EventKey>,
    complete_fixture_leagues: BTreeSet<LeagueKey>,
    fixture_event_labels: HashMap<EventKey, String>,
    fixture_approvals: Vec<iptv_library::inspection::SportsFixtureApproval>,
    team_logos: HashMap<TeamKey, Vec<fixtures::TeamLogo>>,
}

impl SportsSnapshot {
    /// Canonical event keys with an observed fixture record in the accepted window.
    pub fn fixture_event_keys(&self) -> &BTreeSet<EventKey> {
        &self.fixture_events
    }

    /// Leagues with complete, current fixture coverage for their exact queried windows.
    pub fn complete_fixture_leagues(&self) -> &BTreeSet<LeagueKey> {
        &self.complete_fixture_leagues
    }

    /// A provider's bounded display title for a non-team event.
    pub fn fixture_event_label(&self, event: &EventKey) -> Option<&str> {
        let key = self.links.canonical(event).unwrap_or(event);
        self.fixture_event_labels.get(key).map(String::as_str)
    }

    /// Whether the local guide read failed while independent fixtures remained available.
    pub fn guide_read_failed(&self) -> bool {
        self.guide_read_error.is_some()
    }

    /// Logo candidates for a displayed team. Scoreboard candidates precede
    /// directory fallbacks, with variants suited to the supplied background.
    pub fn team_logos<'a>(
        &'a self,
        team: &TeamKey,
        dark_background: bool,
    ) -> impl Iterator<Item = &'a fixtures::TeamLogo> + use<'a> {
        let logos = self.team_logos.get(team).map_or(&[][..], Vec::as_slice);
        let mut seen = HashSet::new();
        (0..4)
            .flat_map(move |priority| {
                logos
                    .iter()
                    .filter(move |logo| logo.priority(dark_background) == Some(priority))
            })
            .filter(move |logo| seen.insert(logo.location()))
    }

    /// Finds canonical participant and league terms without matching score or guide detail strings.
    pub fn search(&self, text: &str) -> Vec<&Event> {
        let query = iptv_search::Query::parse(text);
        if query.is_empty() {
            return Vec::new();
        }
        self.events
            .iter()
            .filter(|event| {
                self.search
                    .get(&event.key)
                    .is_some_and(|words| query.match_tokens(words).is_some())
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LocalProof {
    dismissal: SportsDismissal,
    title: String,
    airing: Interval,
    event: Event,
    fresh_until: Option<i64>,
    initially_confirmed: bool,
}

/// A source-specific local option with its original evidence envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SportsOption {
    /// Current classification for display. Admission checks the sealed authority independently.
    pub option: WatchOption,
    source_name: String,
    canonical: Option<EventKey>,
    proof: Option<LocalProof>,
}

impl SportsOption {
    /// Whether the choice has scoped local evidence that can be dismissed.
    pub fn can_dismiss(&self) -> bool {
        self.proof.is_some()
    }

    /// The lineup carrying the proposed airing.
    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    fn display_under(&mut self, event: &EventKey) {
        self.canonical = Some(event.clone());
        self.option.event = event.clone();
    }

    fn proof(&self) -> InspectionResult<&LocalProof> {
        let proof = self.proof.as_ref().ok_or(InspectionError::StaleEvidence)?;
        if self.option.event.0.as_str()
            != self
                .canonical
                .as_ref()
                .map_or(proof.dismissal.event.as_str(), |key| key.0.as_str())
            || self.option.channel.source != proof.dismissal.channel.source.0
            || self.option.channel.incarnation != proof.dismissal.source_incarnation
            || self.option.channel.channel != proof.dismissal.channel.content.as_str()
            || self.option.revision != proof.dismissal.revision
            || self.option.airing != proof.airing
        {
            return Err(InspectionError::StaleEvidence);
        }
        Ok(proof)
    }
}

/// A successful evidence recheck for the accepting publication and runtime owner.
/// Ordinary playback still needs its atomic PIN and capacity admission.
#[derive(Clone)]
pub struct SportsAdmission {
    choice: SportsOption,
    owner: std::sync::Weak<crate::store_service::Service>,
    owner_epoch: u64,
    schedule: std::rc::Weak<dyn Schedule>,
    publication: u64,
    guide_edit: u64,
    import: crate::library::ImportRevision,
    dismissal: fence::Admission,
}

impl std::fmt::Debug for SportsAdmission {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SportsAdmission")
            .field("event", &self.choice.option.event)
            .field("publication", &self.publication)
            .finish_non_exhaustive()
    }
}

impl SportsAdmission {
    /// The verified choice with its latest display status.
    pub fn option(&self) -> &WatchOption {
        &self.choice.option
    }
}

fn source_query() -> Query {
    Query {
        scope: SourceScope::AllEnabled,
        text: String::new(),
        include_hidden: false,
        limit: iptv_library::inspection::MAX_PAGE,
        cursor: None,
    }
}

impl Runtime {
    /// Queries enabled sources without changing the shown lineup or opening a connection.
    pub fn query_sports(
        &self,
        window: Interval,
        now: i64,
        control: InspectionControl,
    ) -> impl Future<Output = InspectionResult<SportsSnapshot>> + use<> {
        let authorization = self.parental_snapshot();
        let ledger_authorization = authorization.clone();
        let include_fixtures = self.sports_fixtures_enabled();
        let ledger_control = control.clone();
        let deadline =
            crate::time::Instant::now() + control.timeout.min(crate::inspection::QUERY_DEADLINE);
        let fixtures = self.sports_state().fixtures.clone();
        let fixture_data = move || {
            fixtures::Observations::collect(fixtures.windows(window).into_iter().map(|scope| {
                let snapshot = fixtures.get(&scope, now);
                (scope.league().clone(), snapshot)
            }))
        };
        let broadcasts = if include_fixtures {
            broadcasters::games(&fixture_data(), now)
        } else {
            Vec::new()
        };
        let guide = authorized_query(
            self,
            control,
            authorization,
            move |store| {
                let window_bounds = TimeWindow {
                    from: window.start(),
                    to: window.end(),
                };
                let evidence = match store.sports_evidence(
                    &source_query(),
                    window_bounds,
                    now,
                    None,
                    directory::is_sports_listing,
                )? {
                    Ok(evidence) => evidence,
                    Err(error) => return Ok(Err(error)),
                };
                let (mut snapshot, channels) =
                    local::project(evidence, window, now, |dismissal| {
                        store.sports_dismissed(dismissal)
                    })?;
                let hints = broadcasters::collect(broadcasts, &channels, &snapshot.options);
                if include_fixtures {
                    snapshot.fixture_approvals = store.sports_fixture_approvals()?;
                }
                Ok(Ok((snapshot, hints)))
            },
            |(snapshot, hints)| {
                let mut channels: Vec<ChannelRef> = snapshot
                    .options
                    .iter()
                    .chain(
                        hints
                            .iter()
                            .flat_map(|group| &group.options)
                            .map(|option| &option.choice),
                    )
                    .map(|choice| ChannelRef {
                        source: SourceId(choice.option.channel.source),
                        content: iptv_providers::ContentId::from_stored(
                            &choice.option.channel.channel,
                        ),
                    })
                    .collect();
                channels.sort();
                channels.dedup();
                channels
            },
        );
        let services = self.services();
        async move {
            let guide = guide.await;
            if !services.is_current() {
                return Err(InspectionError::OwnerClosed);
            }
            let mut observed = fixture_data();
            let (mut snapshot, hints) = match guide {
                Ok(value) => value,
                Err(
                    error @ (InspectionError::Storage
                    | InspectionError::Deadline
                    | InspectionError::Busy),
                ) if observed.summary() != fixtures::FixtureCoverage::Unsupported => {
                    // Public fixtures can still be shown without any local airing proof.
                    (
                        SportsSnapshot {
                            guide_read_error: Some(error),
                            ..SportsSnapshot::default()
                        },
                        Vec::new(),
                    )
                }
                Err(error) => return Err(error),
            };
            snapshot.window = Some(window);
            let approvals = fixture_links::pending_automatic_approvals(&snapshot, &observed, now);
            if !approvals.is_empty() && crate::time::Instant::now() < deadline {
                let canceled = ledger_control.cancel.clone();
                let persisted = services.call(move |store| {
                    if canceled.is_canceled() {
                        return Ok(Vec::new());
                    }
                    store.upsert_automatic_sports_fixture_approvals(&approvals)?;
                    store.sports_fixture_approvals()
                });
                match crate::inspection::guarded(&services, &ledger_control, deadline, async {
                    persisted.await.map_err(|_| InspectionError::Storage)
                })
                .await
                {
                    Ok(saved) => snapshot.fixture_approvals = saved,
                    Err(error @ (InspectionError::Canceled | InspectionError::OwnerClosed)) => {
                        return Err(error);
                    }
                    Err(_) => {}
                }
                // Consent or observations can change during the owner write.
                observed = fixture_data();
                if !ledger_authorization.policy_current()
                    || ledger_authorization
                        .epoch
                        .load(std::sync::atomic::Ordering::SeqCst)
                        != ledger_authorization.at
                {
                    return Err(InspectionError::PermissionDenied);
                }
            }
            let broadcast_hints = broadcasters::current(hints, &observed, now);
            fixture_links::project(&mut snapshot, observed, now);
            broadcasters::attach(&mut snapshot, broadcast_hints);
            snapshot.events.sort_by(|a, b| {
                (a.interval.is_none(), a.interval, &a.key).cmp(&(
                    b.interval.is_none(),
                    b.interval,
                    &b.key,
                ))
            });
            Ok(snapshot)
        }
    }

    /// Reads saved Sports follows independently of the guide and fixture window.
    pub fn list_sports_follows(
        &self,
    ) -> impl Future<Output = Result<SportsFollows, Error>> + use<> {
        let read = self.services().call(|store| store.sports_follows());
        async move { Ok(read.await?.into()) }
    }

    /// Saves one follow in the profile store and returns the updated preferences.
    pub fn set_sports_follow(
        &self,
        follow: SportsFollow,
        state: FollowState,
    ) -> impl Future<Output = Result<SportsFollows, Error>> + use<> {
        let follow = match follow {
            SportsFollow::League(league) => SportsPreference::League(league.0),
            SportsFollow::Team(team) => SportsPreference::Team(team.0),
        };
        let save = self
            .services()
            .call(move |store| store.set_sports_follow(&follow, state == FollowState::Following));
        async move { Ok(save.await?.into()) }
    }

    /// Dismisses a particular mapped airing without changing the station's global guide assignment.
    pub fn dismiss_sports_option(
        &self,
        choice: &SportsOption,
    ) -> impl Future<Output = InspectionResult<()>> + use<> {
        let services = self.services();
        let queued = choice.proof().and_then(|proof| {
            if !services.is_current() {
                return Err(InspectionError::OwnerClosed);
            }
            let dismissal = proof.dismissal.clone();
            let write = self.sports_state().dismissals.begin_write(&dismissal);
            Ok(services.call(move |store| {
                let _write = write;
                store.dismiss_sports_airing(&dismissal)
            }))
        });
        async move {
            let outcome = queued?.await;
            if !services.is_current() {
                return Err(InspectionError::OwnerClosed);
            }
            if !outcome.map_err(|_| InspectionError::Storage)? {
                return Err(InspectionError::StaleEvidence);
            }
            Ok(())
        }
    }

    /// Whether the chosen source and channel are represented in the current schedule.
    /// Availability here does not grant viewing access or prove an airing.
    pub fn sports_option_in_current_schedule(&self, choice: &SportsOption) -> bool {
        self.sports_option_current_row(choice).is_some()
    }

    /// Current schedule row for an affordance, without affirming its airing.
    pub fn sports_option_current_row(&self, choice: &SportsOption) -> Option<usize> {
        self.sports_schedule_row(&*self.schedule(), choice).ok()
    }

    fn sports_schedule_row(
        &self,
        schedule: &dyn Schedule,
        choice: &SportsOption,
    ) -> InspectionResult<usize> {
        let combined = schedule
            .as_any()
            .is_some_and(|value| value.is::<iptv_guide::combined::CombinedSchedule>());
        if combined != self.catalog.combined() {
            return Err(InspectionError::ChannelMissing);
        }
        let channel = &choice.option.channel;
        let identity = ChannelId::in_source(channel.source, &channel.incarnation, &channel.channel);
        let row = self
            .resolve_search_channel(&identity, schedule)
            .ok_or(InspectionError::ChannelMissing)?;
        if schedule.channel_hidden(row)
            || schedule.channel_block(row) != iptv_core::organization::Block::None
        {
            return Err(InspectionError::PermissionDenied);
        }
        Ok(row)
    }

    /// Checks the original exact option on the analysis lane, without switching playlists
    /// or consuming a parental grant. Use it again after delayed or interactive admission.
    /// Whether to play live or from the archive is checked at final row admission.
    pub fn revalidate_sports(
        &self,
        choice: SportsOption,
        now: i64,
        control: InspectionControl,
    ) -> impl Future<Output = InspectionResult<SportsAdmission>> + use<> {
        let services = self.services();
        let source = SourceId(choice.option.channel.source);
        let active = self.schedule();
        let row = self.sports_schedule_row(&*active, &choice);
        let owner = Arc::downgrade(&self.store);
        let publication = self.catalog.schedule_revision();
        let guide_edit = crate::stored::guide_edit_revision(self, source);
        let import = crate::library::import_revision(self, source);
        let request = choice.proof().and_then(|proof| {
            if !services.is_current() {
                return Err(InspectionError::OwnerClosed);
            }
            row?;
            if !proof.initially_confirmed || choice.option.status != WatchStatus::Confirmed {
                return Err(InspectionError::StaleEvidence);
            }
            let fence = self
                .sports_state()
                .dismissals
                .admit(&proof.dismissal)
                .ok_or(InspectionError::StaleEvidence)?;
            Ok((proof.clone(), fence))
        });
        let pending = request.map(|(proof, fence)| {
            let window = TimeWindow {
                from: proof.airing.start(),
                to: proof.airing.end(),
            };
            let read = recheck_sports_airing(
                self,
                control,
                proof.dismissal.clone(),
                window,
                now,
                move |evidence, dismissed| local::recheck(evidence, &proof, now, dismissed),
            );
            (read, fence)
        });
        async move {
            let (read, dismissal) = pending?;
            let fresh_until = read.await?;
            if !services.is_current() {
                return Err(InspectionError::OwnerClosed);
            }
            if !dismissal.current() {
                return Err(InspectionError::StaleEvidence);
            }
            let mut choice = choice;
            if let Some(proof) = &mut choice.proof {
                proof.fresh_until = Some(fresh_until);
            }
            Ok(SportsAdmission {
                choice,
                owner,
                owner_epoch: services.epoch(),
                schedule: Rc::downgrade(&active),
                publication,
                guide_edit,
                import,
                dismissal,
            })
        }
    }

    /// Resolves a verified live airing to its current guide row at the final handoff.
    pub fn sports_live_row(&self, approval: &SportsAdmission, now: i64) -> InspectionResult<usize> {
        if !approval.option().airing.contains(now) {
            return Err(InspectionError::StaleEvidence);
        }
        self.sports_approved_row(approval, now).map(|(_, row)| row)
    }

    /// Resolves the verified archive occurrence and its current guide start minute.
    pub fn sports_archive_row(
        &self,
        approval: &SportsAdmission,
        now: i64,
    ) -> InspectionResult<(usize, i32)> {
        let (schedule, row) = self.sports_approved_row(approval, now)?;
        let start = Self::sports_archive_start(&*schedule, row, approval.option().airing, now)
            .ok_or(InspectionError::StaleEvidence)?;
        Ok((row, start))
    }

    /// Whether the shown lineup advertises a valid archive start for the verified choice.
    /// This is an affordance only and is checked against current evidence at admission.
    pub fn sports_can_start_over(&self, choice: &SportsOption, now: i64) -> bool {
        let Ok(proof) = choice.proof() else {
            return false;
        };
        let schedule = self.schedule();
        proof.initially_confirmed
            && choice.option.status == WatchStatus::Confirmed
            && proof.fresh_until.is_some_and(|until| now < until)
            && self
                .sports_schedule_row(&*schedule, choice)
                .is_ok_and(|row| {
                    Self::sports_exact_listing(&*schedule, row, proof)
                        && Self::sports_archive_start(&*schedule, row, proof.airing, now).is_some()
                })
    }

    fn sports_approved_row(
        &self,
        approval: &SportsAdmission,
        now: i64,
    ) -> InspectionResult<(Rc<dyn Schedule>, usize)> {
        let services = self.services();
        if !services.is_current()
            || services.epoch() != approval.owner_epoch
            || !std::sync::Weak::ptr_eq(&Arc::downgrade(&self.store), &approval.owner)
        {
            return Err(InspectionError::OwnerClosed);
        }
        let schedule = self.schedule();
        let proof = approval.choice.proof()?;
        let source = proof.dismissal.channel.source;
        if self.catalog.schedule_revision() != approval.publication
            || !std::rc::Weak::ptr_eq(&Rc::downgrade(&schedule), &approval.schedule)
            || crate::stored::guide_edit_revision(self, source) != approval.guide_edit
            || !crate::library::import_revision_is_current(self, source, &approval.import)
            || !approval.dismissal.current()
            || proof.fresh_until.is_none_or(|until| now >= until)
        {
            return Err(InspectionError::StaleEvidence);
        }
        let row = self.sports_schedule_row(&*schedule, &approval.choice)?;
        if !Self::sports_exact_listing(&*schedule, row, proof) {
            return Err(InspectionError::StaleEvidence);
        }
        Ok((schedule, row))
    }

    fn sports_exact_listing(schedule: &dyn Schedule, row: usize, proof: &LocalProof) -> bool {
        iptv_guide::combined::epg_channel(schedule, row).is_some_and(|(epg, local)| {
            epg.has_airing(
                local,
                proof.airing.start(),
                proof.airing.end(),
                &proof.title,
            )
        })
    }

    fn sports_archive_start(
        schedule: &dyn Schedule,
        row: usize,
        airing: Interval,
        now: i64,
    ) -> Option<i32> {
        let days = i64::from(schedule.catchup_days(row));
        if days == 0 || now < airing.start() || now.saturating_sub(airing.start()) > days * 86_400 {
            return None;
        }
        // The existing resolver computes archive windows in whole guide
        // minutes. Do not offer a rounded substitute for a subminute airing.
        let start = i32::try_from(
            airing
                .start()
                .checked_sub(schedule.epoch_unix())?
                .div_euclid(60),
        )
        .ok()?;
        let program = schedule.program_at(row, start);
        if program.start != start
            || unix_of(schedule, program.start) != airing.start()
            || unix_of(schedule, program.end) != airing.end()
        {
            return None;
        }
        let (epg, local) = iptv_guide::combined::epg_channel(schedule, row)?;
        let offset = epg.minute(airing.start()).checked_sub(start)?;
        let local_program = iptv_core::guide::Program {
            start: program.start.checked_add(offset)?,
            end: program.end.checked_add(offset)?,
        };
        matches!(
            epg.resolve(
                local,
                Some(local_program),
                crate::time::playback_clock(now, Some(airing.start()))
            ),
            iptv_guide::playback::Resolution::Play(_)
        )
        .then_some(start)
    }
}
