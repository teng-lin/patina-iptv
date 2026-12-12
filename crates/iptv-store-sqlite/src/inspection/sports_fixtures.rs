//! Durable approval provenance for fixture identities. Fixture schedules and scores stay disposable.
use crate::{Result, Store, StoreError};
use iptv_core::sports::{TeamKey, leagues::league};
use iptv_library::SourceId;
use iptv_library::inspection::{
    ChannelRef, SportsDismissal, SportsFixtureApproval, SportsFixtureRef,
};
use iptv_providers::ContentId;
use rusqlite::{OptionalExtension, named_params, params};

const MAX_APPROVALS: usize = 256;
const AUTOMATIC_REVIEW: &str = "auto-espn-v1";
const AUTOMATIC_LIFETIME: i64 = 7 * 86_400;

impl Store {
    /// Reads reviewed and current automatic mappings with their persisted local anchors.
    pub fn sports_fixture_approvals(&self) -> Result<Vec<SportsFixtureApproval>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT a.provider,a.sport,a.league,a.fixture_id,a.source_id,a.source_incarnation,
                    a.channel_id,a.event_key,a.airing_revision,a.fixture_team_a,a.fixture_team_b,
                    a.review_revision,MIN(a.approved_at,COALESCE(CAST(m.value AS INTEGER),a.approved_at))
             FROM sports_fixture_approvals a LEFT JOIN store_meta m ON m.key='sports.event.' || a.event_key
             WHERE a.review_revision<>?1 OR (a.approved_at>?2 AND a.approved_at<=?3)
             ORDER BY a.provider,a.sport,a.league,a.fixture_id,a.source_id,a.channel_id,a.event_key LIMIT ?4"
        )?;
        let now = self.now();
        let cutoff = now.saturating_sub(AUTOMATIC_LIFETIME);
        let rows = statement.query_map(
            params![AUTOMATIC_REVIEW, cutoff, now, MAX_APPROVALS as i64],
            |row| {
                Ok(SportsFixtureApproval {
                    fixture: SportsFixtureRef {
                        provider: row.get(0)?,
                        sport: row.get(1)?,
                        league: row.get(2)?,
                        event: row.get(3)?,
                    },
                    airing: SportsDismissal {
                        channel: ChannelRef {
                            source: SourceId(row.get(4)?),
                            content: ContentId::from_stored(row.get::<_, String>(6)?),
                        },
                        source_incarnation: row.get(5)?,
                        event: row.get(7)?,
                        revision: row.get(8)?,
                    },
                    fixture_teams: [TeamKey(row.get(9)?), TeamKey(row.get(10)?)]
                        .map(|key| key.into_canonical().0),
                    review_revision: row.get(11)?,
                    persisted_at: row.get(12)?,
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the owner's explicitly approved associations in one transaction.
    pub fn replace_sports_fixture_approvals(
        &mut self,
        approvals: &[SportsFixtureApproval],
    ) -> Result<()> {
        if approvals.len() > MAX_APPROVALS
            || approvals
                .iter()
                .any(|approval| !valid(approval) || approval.review_revision == AUTOMATIC_REVIEW)
        {
            return Err(StoreError::InvalidData(
                "invalid Sports fixture approval".into(),
            ));
        }
        let now = self.now();
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM sports_fixture_approvals", [])?;
        for approval in approvals {
            let authority: Option<String> = tx
                .query_row(
                    "SELECT incarnation FROM guide_revisions WHERE source_id=?1",
                    [approval.airing.channel.source.0],
                    |row| row.get(0),
                )
                .optional()?;
            if authority.as_deref() != Some(&approval.airing.source_incarnation) {
                return Err(StoreError::InvalidData(
                    "Sports approval source changed".into(),
                ));
            }
            tx.execute(
                "INSERT OR IGNORE INTO store_meta (key,value) VALUES (?1,?2)",
                params![format!("sports.event.{}", approval.airing.event), now],
            )?;
            tx.execute(
                "INSERT INTO sports_fixture_approvals VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![
                    approval.fixture.provider, approval.fixture.sport, approval.fixture.league, approval.fixture.event,
                    approval.airing.channel.source.0, approval.airing.source_incarnation,
                    approval.airing.channel.content.as_str(), approval.airing.event, approval.airing.revision,
                    approval.fixture_teams[0], approval.fixture_teams[1], approval.review_revision, now,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Persists authority-scoped associations produced by the runtime's exact match.
    /// A repeat observation leaves the row and its expiry alone. Reviewed rows win conflicts.
    pub fn upsert_automatic_sports_fixture_approvals(
        &mut self,
        approvals: &[SportsFixtureApproval],
    ) -> Result<()> {
        if approvals.len() > MAX_APPROVALS || approvals.iter().any(|approval| !automatic(approval))
        {
            return Err(StoreError::InvalidData(
                "invalid automatic Sports fixture approval".into(),
            ));
        }
        let now = self.now();
        let cutoff = now.saturating_sub(AUTOMATIC_LIFETIME);
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM sports_fixture_approvals WHERE review_revision=?1 AND approved_at<=?2",
            params![AUTOMATIC_REVIEW, cutoff],
        )?;
        let mut insert = tx.prepare_cached(
            "INSERT INTO sports_fixture_approvals
             SELECT :provider,:sport,:league,:fixture,:source,:incarnation,:channel,:event,
                    :airing,:team_a,:team_b,:review,:now
             WHERE EXISTS (
                 SELECT 1 FROM channels c JOIN guide_revisions r ON r.source_id=c.source_id
                 LEFT JOIN source_policy p ON p.source_id=c.source_id
                 LEFT JOIN channel_overlays o ON o.source_id=c.source_id AND o.channel_id=c.id
                 WHERE c.source_id=:source AND c.id=:channel AND r.incarnation=:incarnation
                   AND COALESCE(p.enabled,1)=1 AND COALESCE(o.hidden,0)=0 AND o.epg_mode IS NOT 'none'
             ) AND NOT EXISTS (
                 SELECT 1 FROM sports_dismissals d WHERE d.source_id=:source
                   AND d.source_incarnation=:incarnation AND d.channel_id=:channel
                   AND d.event_key=:event AND d.airing_revision=:airing
             ) AND NOT EXISTS (
                 SELECT 1 FROM sports_fixture_approvals reviewed WHERE reviewed.review_revision<>:review
                   AND (reviewed.event_key=:event OR (reviewed.provider=:provider AND reviewed.sport=:sport
                        AND reviewed.league=:league AND reviewed.fixture_id=:fixture))
             ) AND (
                 (SELECT COUNT(*) FROM sports_fixture_approvals)<:limit OR EXISTS (
                     SELECT 1 FROM sports_fixture_approvals a WHERE a.provider=:provider AND a.sport=:sport
                       AND a.league=:league AND a.fixture_id=:fixture AND a.source_id=:source
                       AND a.source_incarnation=:incarnation AND a.channel_id=:channel AND a.event_key=:event
                 )
             )
             ON CONFLICT (provider,sport,league,fixture_id,source_id,source_incarnation,channel_id,event_key)
             DO UPDATE SET airing_revision=excluded.airing_revision,
                           fixture_team_a=excluded.fixture_team_a,fixture_team_b=excluded.fixture_team_b
             WHERE sports_fixture_approvals.review_revision=:review
               AND (sports_fixture_approvals.airing_revision<>excluded.airing_revision
                 OR sports_fixture_approvals.fixture_team_a<>excluded.fixture_team_a
                 OR sports_fixture_approvals.fixture_team_b<>excluded.fixture_team_b)",
        )?;
        for approval in approvals {
            insert.execute(named_params! {
                ":provider": &approval.fixture.provider,
                ":sport": &approval.fixture.sport,
                ":league": &approval.fixture.league,
                ":fixture": &approval.fixture.event,
                ":source": approval.airing.channel.source.0,
                ":incarnation": &approval.airing.source_incarnation,
                ":channel": approval.airing.channel.content.as_str(),
                ":event": &approval.airing.event,
                ":airing": &approval.airing.revision,
                ":team_a": &approval.fixture_teams[0],
                ":team_b": &approval.fixture_teams[1],
                ":review": AUTOMATIC_REVIEW,
                ":now": now,
                ":limit": MAX_APPROVALS as i64,
            })?;
        }
        drop(insert);
        tx.commit()?;
        Ok(())
    }
}

fn automatic(approval: &SportsFixtureApproval) -> bool {
    approval.review_revision == AUTOMATIC_REVIEW
        && approval.fixture.provider == "espn"
        && league(&approval.fixture.league).is_some_and(|league| {
            league.supports_exact_team_identity()
                && league.espn.is_some_and(|espn| {
                    espn.discovery_enabled && approval.fixture.sport == espn.sport
                })
        })
        && valid(approval)
}

fn valid(link: &SportsFixtureApproval) -> bool {
    [
        &link.fixture.provider,
        &link.fixture.sport,
        &link.fixture.league,
        &link.fixture.event,
        &link.airing.source_incarnation,
        &link.airing.event,
        &link.airing.revision,
        &link.fixture_teams[0],
        &link.fixture_teams[1],
        &link.review_revision,
    ]
    .into_iter()
    .all(|field| !field.is_empty() && field.len() <= 160 && !field.chars().any(char::is_control))
        && link.fixture_teams[0] != link.fixture_teams[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_providers::{
        SecretUrl,
        model::{M3uSourceConfig, Source, SourceConfig},
    };

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn automatic_fixture_approval_requires_an_exact_enabled_espn_league_pair() {
        let (mut store, mut approval) = fixture_store();
        approval.fixture.league = "nfl".into();
        assert!(
            store
                .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
                .is_err()
        );
        approval.fixture.sport = "football".into();
        store
            .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
            .unwrap();
        approval.persisted_at = NOW;
        assert_eq!(
            store.sports_fixture_approvals().unwrap(),
            [approval.clone()]
        );

        approval.fixture.league = "nhl".into();
        approval.fixture.sport = "hockey".into();
        store
            .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
            .unwrap();

        approval.fixture.league = "ncaaf".into();
        approval.fixture.sport = "football".into();
        approval.fixture_teams = [
            "fixture:espn:football:college-football:990001",
            "fixture:espn:football:college-football:990002",
        ]
        .map(str::to_owned);
        store
            .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
            .unwrap();
        assert!(
            store
                .sports_fixture_approvals()
                .unwrap()
                .contains(&approval)
        );

        // Discovery without a canonical team directory cannot persist an
        // automatic link independently of the fixture's airing proof.
        approval.fixture.league = "ncaab".into();
        approval.fixture.sport = "basketball".into();
        approval.fixture_teams = [
            "fixture:espn:basketball:ncaab:990001",
            "fixture:espn:basketball:ncaab:990002",
        ]
        .map(str::to_owned);
        assert!(
            store
                .upsert_automatic_sports_fixture_approvals(&[approval])
                .is_err()
        );
    }

    #[test]
    fn saved_college_football_preferences_resolve_legacy_provider_keys() {
        use iptv_core::sports::BrowsePreferences;
        use iptv_library::inspection::SportsPreference;

        let (mut store, mut approval) = fixture_store();
        let current = TeamKey::fixture("espn", "football", "ncaaf", "990001");
        let legacy = TeamKey(current.legacy_college_football().unwrap());
        let follow = SportsPreference::Team(current.0.clone());
        store
            .conn
            .execute("INSERT INTO sports_follows VALUES ('team',?1)", [&legacy.0])
            .unwrap();
        assert_eq!(
            store.sports_follows().unwrap(),
            std::slice::from_ref(&follow)
        );
        assert!(store.set_sports_follow(&follow, false).unwrap().is_empty());

        store
            .save_sports_browse_preferences(&BrowsePreferences {
                team_order: vec![legacy.clone(), current.clone()],
                hidden_teams: [(legacy.clone(), "Generated Owls".into())].into(),
                ..BrowsePreferences::default()
            })
            .unwrap();
        let preferences = store.sports_browse_preferences().unwrap();
        assert_eq!(preferences.team_order, std::slice::from_ref(&current));
        assert_eq!(
            preferences.hidden_teams.get(&current).map(String::as_str),
            Some("Generated Owls")
        );

        approval.fixture.league = "ncaaf".into();
        approval.fixture.sport = "football".into();
        approval.fixture_teams[0] = legacy.0;
        approval.review_revision = "generated-review".into();
        store.replace_sports_fixture_approvals(&[approval]).unwrap();
        assert_eq!(
            store.sports_fixture_approvals().unwrap()[0].fixture_teams[0],
            current.0
        );
    }

    fn fixture_store() -> (Store, SportsFixtureApproval) {
        let mut store = Store::open_in_memory().unwrap();
        store.set_clock(|| NOW);
        let source = store
            .add_source(&Source {
                name: "Generated lineup".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("http://127.0.0.1/generated.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            })
            .unwrap();
        let parsed = iptv_providers::m3u::parse_m3u(
            "#EXTM3U\n#EXTINF:-1,Generated Station\nhttp://127.0.0.1/generated.ts\n",
        );
        store
            .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
            .unwrap();
        let approval = SportsFixtureApproval {
            fixture: SportsFixtureRef {
                provider: "espn".into(),
                sport: "basketball".into(),
                league: "nba".into(),
                event: "generated-fixture".into(),
            },
            airing: SportsDismissal {
                channel: ChannelRef {
                    source,
                    content: parsed.channels.items[0].id.clone(),
                },
                source_incarnation: store.source_incarnation(source).unwrap(),
                event: "generated-game".into(),
                revision: "generated-airing".into(),
            },
            fixture_teams: ["generated-away".into(), "generated-home".into()],
            review_revision: AUTOMATIC_REVIEW.into(),
            persisted_at: 0,
        };
        (store, approval)
    }

    #[test]
    fn automatic_fixture_approval_precedence_and_expiry() {
        let (mut store, mut automatic) = fixture_store();
        let mut manual = automatic.clone();
        manual.review_revision = "generated-review".into();
        manual.airing.revision = "generated-reviewed-airing".into();
        store
            .replace_sports_fixture_approvals(&[manual.clone()])
            .unwrap();
        manual.persisted_at = NOW;
        let changes = store.conn.total_changes();
        store
            .upsert_automatic_sports_fixture_approvals(&[automatic.clone()])
            .unwrap();
        assert_eq!(store.conn.total_changes(), changes);
        assert_eq!(store.sports_fixture_approvals().unwrap(), [manual.clone()]);

        automatic.fixture.event = "other-generated-fixture".into();
        store
            .upsert_automatic_sports_fixture_approvals(&[automatic.clone()])
            .unwrap();
        assert_eq!(store.conn.total_changes(), changes);
        automatic.airing.event = "other-generated-game".into();
        store
            .upsert_automatic_sports_fixture_approvals(&[automatic.clone()])
            .unwrap();
        automatic.persisted_at = NOW;
        let changes = store.conn.total_changes();
        store.set_clock(|| NOW + AUTOMATIC_LIFETIME - 1);
        store
            .upsert_automatic_sports_fixture_approvals(&[automatic.clone()])
            .unwrap();
        assert_eq!(store.conn.total_changes(), changes);

        automatic.airing.revision = "new-generated-airing".into();
        store
            .upsert_automatic_sports_fixture_approvals(&[automatic.clone()])
            .unwrap();
        assert_eq!(
            store.sports_fixture_approvals().unwrap(),
            [manual.clone(), automatic]
        );
        store.set_clock(|| NOW + AUTOMATIC_LIFETIME);
        assert_eq!(store.sports_fixture_approvals().unwrap(), [manual.clone()]);
        store
            .upsert_automatic_sports_fixture_approvals(&[])
            .unwrap();
        let count: u32 = store
            .conn
            .query_row("SELECT COUNT(*) FROM sports_fixture_approvals", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(store.sports_fixture_approvals().unwrap(), [manual]);
    }

    #[test]
    fn automatic_fixture_approval_requires_current_source_and_exact_undismissed_airing() {
        let (mut store, mut approval) = fixture_store();
        let mut replaced = approval.clone();
        replaced.airing.source_incarnation = "old-source".into();
        let mut removed = approval.clone();
        removed.airing.channel.content = ContentId::from_stored("removed-channel");
        let channel = approval.airing.channel.clone();
        store
            .set_hidden(channel.source, &channel.content, true)
            .unwrap();
        store
            .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
            .unwrap();
        assert!(store.sports_fixture_approvals().unwrap().is_empty());
        store
            .set_hidden(channel.source, &channel.content, false)
            .unwrap();
        assert!(store.dismiss_sports_airing(&approval.airing).unwrap());
        store
            .upsert_automatic_sports_fixture_approvals(&[replaced, removed, approval.clone()])
            .unwrap();
        assert!(store.sports_fixture_approvals().unwrap().is_empty());

        approval.airing.revision = "separate-airing".into();
        store
            .set_source_policy(
                channel.source,
                crate::SourcePolicy {
                    enabled: false,
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
            .unwrap();
        assert!(store.sports_fixture_approvals().unwrap().is_empty());
        store
            .set_source_policy(channel.source, crate::SourcePolicy::default())
            .unwrap();
        store
            .upsert_automatic_sports_fixture_approvals(&[approval.clone()])
            .unwrap();
        approval.persisted_at = NOW;
        assert_eq!(store.sports_fixture_approvals().unwrap(), [approval]);
    }

    #[test]
    fn automatic_fixture_approval_capacity_is_shared_without_displacing_reviewed_rows() {
        let (mut store, mut automatic) = fixture_store();
        let mut manual = automatic.clone();
        manual.review_revision = "generated-review".into();
        store
            .replace_sports_fixture_approvals(&[manual.clone()])
            .unwrap();
        let mut candidates: Vec<_> = (0..MAX_APPROVALS)
            .map(|index| {
                let mut candidate = automatic.clone();
                candidate.fixture.event = format!("generated-fixture-{index:03}");
                candidate.airing.event = format!("generated-game-{index:03}");
                candidate
            })
            .collect();
        store
            .upsert_automatic_sports_fixture_approvals(&candidates)
            .unwrap();
        manual.persisted_at = NOW;
        let approvals = store.sports_fixture_approvals().unwrap();
        assert_eq!(approvals.len(), MAX_APPROVALS);
        assert!(approvals.contains(&manual));
        assert!(
            !approvals
                .iter()
                .any(|approval| approval.fixture == candidates[MAX_APPROVALS - 1].fixture)
        );

        automatic.fixture.provider = "other-fixture-provider".into();
        candidates[0] = automatic;
        assert!(
            store
                .upsert_automatic_sports_fixture_approvals(&candidates)
                .is_err()
        );
        assert_eq!(store.sports_fixture_approvals().unwrap(), approvals);
    }
}
