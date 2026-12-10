//! Durable review provenance for fixture identities. Disposable fixture data never enters SQLite.
use crate::{Result, Store, StoreError};
use iptv_library::SourceId;
use iptv_library::inspection::{
    ChannelRef, SportsDismissal, SportsFixtureApproval, SportsFixtureRef,
};
use iptv_providers::ContentId;
use rusqlite::{OptionalExtension, params};

const MAX_APPROVALS: usize = 256;

impl Store {
    /// Reads reviewed mappings and the earliest persisted local anchor as of this publication.
    pub fn sports_fixture_approvals(&self) -> Result<Vec<SportsFixtureApproval>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT a.provider,a.sport,a.league,a.fixture_id,a.source_id,a.source_incarnation,
                    a.channel_id,a.event_key,a.airing_revision,a.fixture_team_a,a.fixture_team_b,
                    a.review_revision,MIN(a.approved_at,COALESCE(CAST(m.value AS INTEGER),a.approved_at))
             FROM sports_fixture_approvals a LEFT JOIN store_meta m ON m.key='sports.event.' || a.event_key
             ORDER BY a.provider,a.sport,a.league,a.fixture_id,a.source_id,a.channel_id,a.event_key LIMIT ?1"
        )?;
        let rows = statement.query_map([MAX_APPROVALS as i64], |row| {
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
                fixture_teams: [row.get(9)?, row.get(10)?],
                review_revision: row.get(11)?,
                persisted_at: row.get(12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the owner's explicitly approved associations in one transaction.
    pub fn replace_sports_fixture_approvals(
        &mut self,
        approvals: &[SportsFixtureApproval],
    ) -> Result<()> {
        if approvals.len() > MAX_APPROVALS || approvals.iter().any(|approval| !valid(approval)) {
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
