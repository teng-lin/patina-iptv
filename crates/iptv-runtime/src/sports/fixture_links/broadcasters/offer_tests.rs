use super::{BroadcastOffer, Channel, ChannelRef, Offer, SportsChannel, match_offer};
use iptv_library::SourceId;
use iptv_providers::ContentId;

fn broadcast(network: &str, region: &str) -> BroadcastOffer {
    BroadcastOffer {
        network: network.into(),
        affiliate: None,
        language: Some("en".into()),
        region: Some(region.into()),
    }
}

fn matches(offer: &BroadcastOffer, name: &str, epg: Option<&str>) -> bool {
    let row = SportsChannel {
        key: ChannelRef {
            source: SourceId(1),
            content: ContentId::from_stored("generated"),
        },
        source_incarnation: "generated".into(),
        source_name: "Generated lineup".into(),
        name: name.into(),
        station_name: Some(name.into()),
        group_name: None,
        occupied: Vec::new(),
        epg_id: None,
        epg_name: epg.map(str::to_owned),
        unlisted: true,
    };
    let channel = Channel::new(&row);
    let offer = Offer::new(offer);
    std::iter::once(&channel.label)
        .chain(&channel.aliases)
        .any(|alias| {
            offer.keys.contains(&alias.station.name)
                && match_offer(&channel, alias, &offer).is_some()
        })
}

#[test]
fn decorated_region_can_move_as_a_whole_but_cannot_disappear() {
    for network in [
        "Generated Arena",
        "Generated Arena North Bay",
        "North Bay Generated Arena",
        "[US] Generated Arena North Bay 1080i",
    ] {
        let offer = broadcast(network, "North Bay");
        for label in ["Generated Arena North Bay", "North Bay Generated Arena"] {
            assert!(matches(&offer, label, None), "{network}: {label}");
        }
        for label in [
            "Generated Arena",
            "Generated Arena North",
            "Generated Arena South Bay",
            "Generated Arena North Bay 2",
            "Generated Arena North Bay+",
            "Generated Arena North Bay News",
        ] {
            assert!(!matches(&offer, label, None), "{network}: {label}");
        }
    }
}

#[test]
fn country_and_quality_decorations_preserve_feed_identity() {
    let offer = broadcast("Generated Arena", "US");
    for label in [
        "[US] Generated Arena 1080i H265",
        "US - Generated Arena HD 60fps HDR",
        "US | Generated Arena UHD",
    ] {
        assert!(matches(&offer, label, None), "{label}");
    }
    for label in [
        "[CA] Generated Arena HD",
        "US - Generated Arena Spanish HDR",
        "US - Generated Arena +1 HD",
        "US - Generated Arena 2 HD",
    ] {
        assert!(!matches(&offer, label, None), "{label}");
    }
}

#[test]
fn a_conflicting_guide_alias_cannot_inherit_the_primary_market() {
    let offer = broadcast("Generated Arena", "US");
    assert!(matches(
        &offer,
        "US | Generated Local",
        Some("US | Generated Arena")
    ));
    assert!(!matches(
        &offer,
        "US | Generated Local",
        Some("CA | Generated Arena")
    ));
}

#[test]
fn non_station_metadata_never_expands_to_a_network() {
    assert!(!matches(
        &broadcast("Generated Arena", "DE"),
        "Generated Arena",
        None
    ));
    assert!(!matches(
        &broadcast("Generated Arena DE", "DE"),
        "Generated Arena",
        None
    ));
    let mut offer = broadcast("Generated Arena", "Home");
    offer.affiliate = Some("HD".into());
    assert!(!matches(&offer, "Generated Arena", None));
    offer.affiliate = Some("Generated Local".into());
    assert!(matches(&offer, "Generated Local Home HD", None));
    assert!(!matches(&offer, "Generated Local Away HD", None));
    assert!(!matches(&offer, "Generated Arena", None));
}

#[test]
fn affiliate_edition_must_agree_with_the_offer_and_channel() {
    let mut offer = broadcast("Generated Arena", "National");
    offer.affiliate = Some("[CA] Generated Local Home".into());
    assert!(matches(&offer, "CA | Generated Local Home", None));
    assert!(!matches(&offer, "US | Generated Local Home", None));
    assert!(!matches(&offer, "CA | Generated Local Away", None));
    offer.region = Some("US".into());
    assert!(!matches(&offer, "US | Generated Local Home", None));
}
