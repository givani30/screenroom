//! Local fixtures for exercising the shared GPUI views on Linux.

use screenroom_core::{
    navigation::Shelf,
    tv_listings::{Listing, ShelfKind},
};

use crate::{Home, ResumeCard};

fn listing(
    id: &str,
    shelf: ShelfKind,
    title: &str,
    played: Option<i64>,
    progress: Option<f32>,
) -> Listing {
    Listing {
        id: id.into(),
        package: match shelf {
            ShelfKind::Stremio => "com.stremio.one",
            ShelfKind::WatchNext => "com.netflix.ninja",
            ShelfKind::Recommended => "org.smarttube.stable",
        }
        .into(),
        publisher: match shelf {
            ShelfKind::Stremio => "Stremio",
            ShelfKind::WatchNext => "Netflix",
            ShelfKind::Recommended => "SmartTube",
        },
        shelf,
        title: title.into(),
        artwork: None,
        description: None,
        intent: None,
        played,
        progress,
        hero_artwork: Vec::new(),
        catalog_kind: None,
        release_year: None,
    }
}

/// Installs deterministic media rows so navigation, focus memory and shelf
/// layout can be checked without an Android host.
pub fn install(home: &mut Home) {
    home.launcher
        .restore_favorites(vec!["music".into(), "videos".into()]);
    home.jellyfin_items = vec![ResumeCard {
        id: "jellyfin:fixture".into(),
        title: "Jellyfin fixture · In progress".into(),
        played_at_ms: 1_760_100_000_000,
        progress: 0.63,
    }];
    let stremio = [
        ("tv:stremio:preview:1", "Stremio fixture · The Devil's Plan"),
        ("tv:stremio:preview:2", "Stremio fixture · Overgeared"),
    ];
    let watch = [
        (
            "tv:netflix:watch_next:1",
            "Example Movie",
            1_760_000_000_000,
            0.42,
        ),
        (
            "tv:netflix:watch_next:2",
            "Example Series · S01E04",
            1_759_900_000_000,
            0.18,
        ),
    ];
    let recommended = [
        (
            "tv:smarttube:preview:1",
            "SmartTube fixture · Recommended 1",
        ),
        (
            "tv:smarttube:preview:2",
            "SmartTube fixture · Recommended 2",
        ),
        (
            "tv:smarttube:preview:3",
            "SmartTube fixture · Recommended 3",
        ),
    ];

    home.listing_shelves = vec![
        Shelf {
            id: "stremio".into(),
            items: stremio.iter().map(|(id, _)| (*id).into()).collect(),
            visible: true,
            show_empty_target: false,
        },
        Shelf {
            id: "watch-next".into(),
            items: watch.iter().map(|(id, _, _, _)| (*id).into()).collect(),
            visible: true,
            show_empty_target: false,
        },
        Shelf {
            id: "recommended".into(),
            items: recommended.iter().map(|(id, _)| (*id).into()).collect(),
            visible: true,
            show_empty_target: false,
        },
    ];

    home.listings = stremio
        .iter()
        .map(|(id, title)| listing(id, ShelfKind::Stremio, title, None, None))
        .chain(watch.iter().map(|(id, title, played, progress)| {
            listing(
                id,
                ShelfKind::WatchNext,
                title,
                Some(*played),
                Some(*progress),
            )
        }))
        .chain(
            recommended
                .iter()
                .map(|(id, title)| listing(id, ShelfKind::Recommended, title, None, None)),
        )
        .map(|listing| (listing.id.clone(), listing))
        .collect();
}
