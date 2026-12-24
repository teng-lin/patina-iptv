//! Live runtime adapter for the read-only media service.

use std::rc::Rc;
use std::time::Duration;

use iptv_core::guide::Schedule;
use iptv_core::parental::{ContentKind, Target};
use iptv_core::vod::{Kind, Query};
use iptv_runtime::Runtime;
use iptv_runtime::model::VodListQuery;

use crate::shell::services::media_catalog::{MediaPort, Playlist, Titles};
use crate::stores::ports::BoxFuture;

pub(crate) struct LiveMediaPort {
    runtime: Rc<Runtime>,
}

impl LiveMediaPort {
    pub(crate) fn new(runtime: Rc<Runtime>) -> Self {
        Self { runtime }
    }
}

// A removed channel loses its group memberships. Absence of a current
// block alone cannot authorize publishing a recording from that channel.
fn recording_channel_present(schedule: &dyn Schedule, target: &Target) -> bool {
    let matches = |key: &str| {
        iptv_guide::combined::live_identity_for_key(schedule, key)
            .is_some_and(|id| id.source == target.source && id.channel == target.id)
    };
    matches(&target.id)
        || matches(&iptv_guide::combined::qualified_key(
            target.source,
            &target.id,
        ))
}

impl MediaPort for LiveMediaPort {
    fn listed(&self, target: &Target) -> bool {
        self.runtime.parental_allowed(target)
            && !self.runtime.parental_is_blocked(target)
            && (target.kind != ContentKind::Live
                || recording_channel_present(&*self.runtime.schedule(), target))
    }

    fn access_revision(&self) -> (u64, u64, u64) {
        self.runtime.parental_access_revision()
    }

    fn refresh(&self) -> BoxFuture<Result<(), ()>> {
        let runtime = Rc::clone(&self.runtime);
        Box::pin(async move { runtime.parental_refresh().await.map_err(|_| ()) })
    }

    fn playlists(&self) -> Vec<Playlist> {
        self.runtime
            .playlists()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.policy.enabled)
            .map(|p| (p.id.0, p.incarnation))
            .collect()
    }

    fn titles(&self, kind: Kind, at_least: u32) -> BoxFuture<Titles> {
        let runtime = Rc::clone(&self.runtime);
        Box::pin(async move {
            let query = VodListQuery::Catalog {
                query: Query {
                    kind,
                    ..Query::default()
                },
                offset: 0,
                at_least,
            };
            let list = runtime.vod_list(query, false).await.map_err(|_| ())?;
            Ok((list.page.cards, list.page.more))
        })
    }

    fn pause(&self) -> BoxFuture<()> {
        Box::pin(nsh_core::prelude::timer(Duration::from_secs(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_guide::combined::{CombinedSchedule, SourceSchedule};

    #[test]
    fn only_a_current_recording_channel_from_its_own_source_is_listable() {
        let single = crate::playback::browse_playback::tests::catalog(4, "first", false);
        let key = single.channel_key(0).unwrap();
        let combined = CombinedSchedule::new(
            vec![SourceSchedule {
                id: 4,
                name: "Generated".into(),
                schedule: Rc::new(crate::playback::browse_playback::tests::catalog(
                    4, "first", false,
                )),
            }],
            1_800_000_000,
        );
        for schedule in [&single as &dyn Schedule, &combined] {
            assert!(recording_channel_present(schedule, &Target::live(4, &key)));
            assert!(!recording_channel_present(schedule, &Target::live(5, &key)));
            assert!(!recording_channel_present(
                schedule,
                &Target::live(4, "removed")
            ));
        }
    }
}
