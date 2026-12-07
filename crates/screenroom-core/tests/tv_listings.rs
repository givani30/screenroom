use screenroom_core::rows::ChannelKey;
use screenroom_core::tv_listings::{CatalogKind, ListingSource, ListingsSnapshot, WatchNextType};

#[test]
fn legacy_channel_snapshot_parses_all_browsable_channels_and_broadened_watch_next() {
    let source: ListingsSnapshot =
        serde_json::from_str(include_str!("fixtures/tv_listings.json")).unwrap();
    let parsed = source.into_parsed();

    assert_eq!(
        parsed
            .watch_next
            .iter()
            .map(|listing| listing.title.as_str())
            .collect::<Vec<_>>(),
        ["Excluded premiere", "Latest movie", "Earlier movie"],
    );

    assert_eq!(
        parsed
            .channel_listings
            .iter()
            .map(|listing| listing.title.as_str())
            .collect::<Vec<_>>(),
        [
            "Sample recommendation",
            "Sample series",
            "Excluded channel",
            "Excluded publisher",
        ],
    );

    let premiere = &parsed.watch_next[0];
    assert_eq!(
        premiere.source,
        ListingSource::WatchNext(WatchNextType::Next)
    );
    assert_eq!(premiere.progress, Some(0.2));

    let latest = &parsed.watch_next[1];
    assert_eq!(
        latest.source,
        ListingSource::WatchNext(WatchNextType::Continue)
    );
    assert_eq!(latest.progress, Some(0.25));
    assert_eq!(latest.catalog_kind, Some(CatalogKind::Movie));
    assert_eq!(latest.release_year, Some(2020));

    let smarttube = &parsed.channel_listings[0];
    assert_eq!(smarttube.id, "tv:org.smarttube.beta:preview_program:11");
    assert_eq!(
        smarttube.source,
        ListingSource::Channel(ChannelKey::from_metadata(
            "org.smarttube.beta",
            None,
            Some("Recommended"),
            Some("1")
        ))
    );
    assert_eq!(
        smarttube.intent.as_deref(),
        Some("https://example.test/video")
    );
    assert_eq!(
        smarttube.hero_artwork,
        [
            "https://i.ytimg.com/vi/abcdefghijk/maxresdefault.jpg",
            "https://i.ytimg.com/vi/abcdefghijk/hq720.jpg",
            "https://i.ytimg.com/vi/abcdefghijk/default.jpg",
        ]
    );

    let stremio = &parsed.channel_listings[1];
    assert_eq!(stremio.catalog_kind, Some(CatalogKind::Tv));
}
