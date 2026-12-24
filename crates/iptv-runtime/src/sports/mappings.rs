//! Resolve provider identities once per authorized read, before EPG truncation.
use super::*;
use iptv_core::live::Identity;
use iptv_core::sports::mappings::{Binding, Entry, Item, Priority, Subject, Target};
use iptv_providers::model::ContentKind;

#[derive(Default)]
pub(super) struct FeedPlan {
    pub preferred: BTreeMap<TeamKey, Identity>,
    pub channels: BTreeMap<ChannelRef, Vec<Binding>>,
    /// Live plays of recently watched channels. They order hints only.
    pub plays: BTreeMap<ChannelRef, u32>,
}

/// How many recently watched channels can order a game's hints.
const RECENT_CHANNELS: u32 = 64;

/// Play counts of the channels watched most recently, across sources.
pub(super) fn recent_plays(
    store: &iptv_store_sqlite::Store,
) -> iptv_store_sqlite::Result<BTreeMap<ChannelRef, u32>> {
    store
        .recent(None, Some(ContentKind::Live), RECENT_CHANNELS)?
        .into_iter()
        .map(|entry| {
            let count = store.live_play_count(entry.source_id, &entry.item_id)?;
            Ok((
                ChannelRef {
                    source: entry.source_id,
                    content: entry.item_id,
                },
                count,
            ))
        })
        .collect()
}

pub(super) fn scan_rank(bindings: &[Binding], active: &HashSet<Target>) -> Option<u8> {
    bindings
        .iter()
        .filter(|r| r.priority != Priority::Ignore && active.contains(&r.target))
        .filter(|r| {
            matches!(r.subject.item, Item::Channel(_))
                || !bindings.iter().any(|other| {
                    matches!(other.subject.item, Item::Channel(_)) && other.target == r.target
                })
        })
        .map(|r| {
            let broad =
                matches!(r.subject.item, Item::Group(_)) && !matches!(r.target, Target::Team(_));
            1 + 2 * u8::from(broad) + u8::from(r.priority == Priority::Fallback)
        })
        .min()
}

impl Runtime {
    /// Visible lineup for Settings. No programme scan or Sports subscription required.
    pub async fn sports_mapping_catalog(&self) -> InspectionResult<Vec<Entry>> {
        let snapshot = self.parental_snapshot();
        let access = crate::inspection::inspection_access(&snapshot);
        let services = self.services();
        let reading = access.clone();
        let entries = services
            .read(move |store| {
                store.inspection_with_access(reading, |store| {
                    let rules = store.sports_mappings()?;
                    let index = Index::new(&rules);
                    store.sports_mapping_catalog(|group, station, id, channel| {
                        if let Some((key, incarnation, groups)) = channel {
                            let bindings = index.resolve(key, incarnation, groups);
                            broadcasters::mapped_team_hint(group, station, id, &bindings)
                                .filter(team_enabled)
                                .map(Target::Team)
                        } else {
                            group
                                .and_then(broadcasters::group_league)
                                .filter(|key| league_enabled(key))
                                .map(|key| Target::League(LeagueKey(key.into())))
                        }
                    })
                })
            })
            .await
            .map_err(|_| InspectionError::Storage)?;
        if !services.is_current() {
            return Err(InspectionError::OwnerClosed);
        }
        let current = crate::inspection::inspection_access(&snapshot);
        if !snapshot.policy_current()
            || (access.unrestricted && !current.unrestricted)
            || !snapshot.inspection_current(&access.grants)
        {
            return Err(InspectionError::PermissionDenied);
        }
        Ok(entries)
    }

    /// Save one assignment without replacing unrelated preference edits.
    pub async fn set_sports_mapping(
        &self,
        subject: Subject,
        target: Target,
        priority: Option<Priority>,
    ) -> Result<bool, Error> {
        let snapshot = self.parental_snapshot();
        Ok(self
            .services()
            .call(move |store| {
                if !snapshot.policy_current() {
                    return Ok(false);
                }
                store.set_sports_mapping(
                    subject,
                    target,
                    priority,
                    crate::inspection::inspection_access(&snapshot),
                )
            })
            .await?)
    }
}

pub(super) struct Index<'a> {
    groups: HashMap<(i64, &'a str, &'a str), Vec<&'a Binding>>,
    channels: HashMap<(i64, &'a str, &'a str), Vec<&'a Binding>>,
}

impl<'a> Index<'a> {
    pub fn new(rules: &'a [Binding]) -> Self {
        let mut index = Self {
            groups: HashMap::new(),
            channels: HashMap::new(),
        };
        for rule in rules {
            let subject = &rule.subject;
            let (map, id) = match &subject.item {
                Item::Channel(id) => (&mut index.channels, id),
                Item::Group(id) => (&mut index.groups, id),
            };
            map.entry((subject.source, &subject.incarnation, id))
                .or_default()
                .push(rule);
        }
        index
    }

    pub fn resolve(&self, key: &ChannelRef, incarnation: &str, groups: &[String]) -> Vec<Binding> {
        let source = key.source.0;
        self.channels
            .get(&(source, incarnation, key.content.as_str()))
            .into_iter()
            .chain(
                groups
                    .iter()
                    .filter_map(|id| self.groups.get(&(source, incarnation, id.as_str()))),
            )
            .flatten()
            .map(|rule| (*rule).clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_providers::ContentId;
    use iptv_providers::{
        SecretUrl,
        model::{M3uSourceConfig, Source, SourceConfig},
    };
    use iptv_store_sqlite::Store;

    fn playlist(name: &str) -> Source {
        Source {
            name: name.into(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new("https://example.invalid/generated.m3u"),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        }
    }

    #[test]
    fn recent_plays_count_live_channels_per_source() {
        let mut store = Store::open_in_memory().unwrap();
        let one = store.add_source(&playlist("Generated one")).unwrap();
        let two = store.add_source(&playlist("Generated two")).unwrap();
        let id = ContentId::from_stored("generated");
        for (source, at) in [(one, 1), (one, 2), (two, 3)] {
            store
                .record_watch(source, &id, ContentKind::Live, at, None)
                .unwrap();
        }
        let movie = ContentId::from_stored("generated-movie");
        store
            .record_watch(two, &movie, ContentKind::Movie, 4, None)
            .unwrap();
        let key = |source| ChannelRef {
            source,
            content: id.clone(),
        };
        assert_eq!(
            recent_plays(&store).unwrap(),
            [(key(one), 2), (key(two), 1)].into()
        );
    }
}
