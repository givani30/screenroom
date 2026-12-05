use screenroom_core::tv_listings::{CatalogKind, ListingsSnapshot, ShelfKind};

#[test]
fn legacy_publisher_rules_and_watch_order() {
    let source: ListingsSnapshot =
        serde_json::from_str(include_str!("fixtures/tv_listings.json")).unwrap();
    let listings = source.into_shelves();
    assert_eq!(
        listings
            .iter()
            .map(|listing| listing.title.as_str())
            .collect::<Vec<_>>(),
        [
            "Latest movie",
            "Earlier movie",
            "Sample recommendation",
            "Sample series"
        ],
    );
    let [latest, _, smarttube, stremio] = listings.as_slice() else {
        panic!("expected four listings")
    };
    assert_eq!(latest.shelf, ShelfKind::WatchNext);
    assert_eq!(latest.progress, Some(0.25));
    assert_eq!(latest.catalog_kind, Some(CatalogKind::Movie));
    assert_eq!(latest.release_year, Some(2020));
    assert_eq!(smarttube.id, "tv:org.smarttube.beta:preview_program:11");
    assert_eq!(smarttube.shelf, ShelfKind::Recommended);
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
    assert_eq!(stremio.shelf, ShelfKind::Stremio);
    assert_eq!(stremio.catalog_kind, Some(CatalogKind::Tv));
}
