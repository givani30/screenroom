//! Local fixtures for exercising the shared GPUI views on Linux.
//!
//! Generates lightweight in-memory multi-palette cinema artwork (uncompressed
//! 24-bit BMPs) and realistic Continue Watching + Trending fixtures so motion,
//! focus elevation, ambient color transitions, backdrop parallax, and hero copy
//! can all be developed and verified on desktop without network or Android.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use gpui::{Image, ImageFormat, ImageSource};
use screenroom_core::{
    color::{AmbientPalette, extract_ambient_bgra},
    library::{LibraryState, MediaKey, WatchlistItem},
    rows::{
        ChannelKey, RowSource, TmdbMediaType, TmdbPreset, TmdbRowSpec, TmdbSortOrder,
        tmdb_genres_for_media_type,
    },
    tv_listings::{CatalogKind, ChannelMeta, Listing, ListingSource, WatchNextType},
};
use screenroom_media::tmdb::{Details, Entry, Kind};

use crate::Home;

fn listing(
    id: &str,
    source: ListingSource,
    package: &str,
    publisher: &str,
    title: &str,
    played: Option<i64>,
    progress: Option<f32>,
    release_year: Option<u16>,
    season: Option<&str>,
    episode: Option<&str>,
    episode_title: Option<&str>,
    description: Option<&str>,
) -> Listing {
    let channel_name = match &source {
        ListingSource::Channel(key) => key.display_name.clone(),
        ListingSource::WatchNext(_) => None,
    };
    Listing {
        id: id.into(),
        package: package.into(),
        publisher: publisher.into(),
        source,
        channel_name,
        title: title.into(),
        artwork: None,
        description: description.map(str::to_owned),
        intent: None,
        played,
        progress,
        hero_artwork: Vec::new(),
        catalog_kind: Some(if season.is_some() {
            CatalogKind::Tv
        } else {
            CatalogKind::Movie
        }),
        release_year,
        season: season.map(str::to_owned),
        episode: episode.map(str::to_owned),
        episode_title: episode_title.map(str::to_owned),
        content_rating: None,
    }
}

fn demo_library_state(smarttube_snapshot: &Listing) -> LibraryState {
    let mut library = LibraryState::default();
    library.add_to_watchlist(WatchlistItem::Tmdb {
        kind: CatalogKind::Movie,
        tmdb_id: 693134,
        title: "Dune: Part Two".into(),
        year: Some(2024),
        backdrop_path: Some("/dune-part-two-demo.jpg".into()),
        card_backdrop_path: Some("/dune-part-two-demo.jpg".into()),
        poster_path: None,
        overview: Some("A cached demo entry for offline Watchlist testing.".into()),
        saved_at: 1_733_600_000,
    });
    library.add_to_watchlist(WatchlistItem::from_listing(
        smarttube_snapshot,
        1_733_600_001,
        None,
    ));
    library.hide_media(MediaKey::tmdb(CatalogKind::Movie, 335984));
    library
}

/// Builds a lightweight 160x90 scenic gradient BMP and extracts its real
/// `AmbientPalette` through `screenroom_core::color::extract_ambient_bgra`.
fn cinema_art(
    top_left: [u8; 3],
    mid: [u8; 3],
    bottom_right: [u8; 3],
) -> (ImageSource, AmbientPalette) {
    const W: u32 = 160;
    const H: u32 = 90;
    let mut bgra = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let fy = y as f32 / (H - 1) as f32;
        for x in 0..W {
            let fx = x as f32 / (W - 1) as f32;
            let diag = (fx * 0.62 + fy * 0.38).clamp(0.0, 1.0);
            // Soft cinematic spotlight glow toward the upper-right focal zone.
            let dx = fx - 0.68;
            let dy = fy - 0.34;
            let glow = (1.0 - ((dx * dx * 2.4 + dy * dy * 4.0).sqrt())).clamp(0.0, 1.0);
            let glow = glow * glow * 0.38;

            let blend = |c0: u8, c1: u8, c2: u8| -> u8 {
                let base = if diag < 0.5 {
                    let t = diag * 2.0;
                    f32::from(c0) + (f32::from(c1) - f32::from(c0)) * t
                } else {
                    let t = (diag - 0.5) * 2.0;
                    f32::from(c1) + (f32::from(c2) - f32::from(c1)) * t
                };
                (base + (255.0 - base) * glow).clamp(0.0, 255.0).round() as u8
            };
            let r = blend(top_left[0], mid[0], bottom_right[0]);
            let g = blend(top_left[1], mid[1], bottom_right[1]);
            let b = blend(top_left[2], mid[2], bottom_right[2]);
            let idx = ((y * W + x) * 4) as usize;
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;
        }
    }

    let palette = extract_ambient_bgra(&bgra, W, H);
    let bmp = encode_bmp_24(&bgra, W, H);
    let source = ImageSource::Image(Arc::new(Image::from_bytes(ImageFormat::Bmp, bmp)));
    (source, palette)
}

fn encode_bmp_24(bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_bytes = width * 3;
    let pad = (4 - (row_bytes % 4)) % 4;
    let stride = row_bytes + pad;
    let pixel_bytes = stride * height;
    let file_size = 54 + pixel_bytes;

    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pixel_bytes.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    // BMP rows are stored bottom-up in BGR order.
    for y in (0..height).rev() {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            out.push(bgra[idx]);
            out.push(bgra[idx + 1]);
            out.push(bgra[idx + 2]);
        }
        for _ in 0..pad {
            out.push(0);
        }
    }
    out
}

/// Installs deterministic media rows, multi-palette artwork, and sample catalog
/// metadata so motion, ambient lighting, parallax, and hero copy can be checked
/// locally on Linux without an Android host.
pub fn install(home: &mut Home) {
    home.launcher.restore_favorites(vec![
        "prime".into(),
        "music".into(),
        "videos".into(),
        "photos".into(),
    ]);

    let stremio_continue = ChannelKey::by_display_name("com.stremio.one", "Continue Watching");
    let stremio_board = ChannelKey::by_display_name("com.stremio.one", "Board");
    let smarttube_rec = ChannelKey::by_display_name("org.smarttube.stable", "Recommended");
    let smarttube_subs = ChannelKey::by_display_name("org.smarttube.stable", "Subscriptions");
    let plex_recent = ChannelKey::from_metadata(
        "com.plexapp.android",
        Some("plex_recent"),
        Some("Recently Added Movies"),
        Some("41"),
    );
    let plex_on_deck = ChannelKey::from_metadata(
        "com.plexapp.android",
        Some("plex_on_deck"),
        Some("On Deck"),
        Some("42"),
    );
    let jellyfin_next = ChannelKey::from_metadata(
        "org.jellyfin.androidtv",
        Some("jf_next"),
        Some("Next Up"),
        Some("51"),
    );

    home.discovered_channels = vec![
        ChannelMeta {
            key: stremio_continue.clone(),
            channel_id: "10".into(),
            package_name: "com.stremio.one".into(),
            publisher: "Stremio".into(),
            display_name: "Continue Watching".into(),
            internal_provider_id: None,
            browsable: true,
        },
        ChannelMeta {
            key: stremio_board.clone(),
            channel_id: "11".into(),
            package_name: "com.stremio.one".into(),
            publisher: "Stremio".into(),
            display_name: "Board".into(),
            internal_provider_id: None,
            browsable: true,
        },
        ChannelMeta {
            key: smarttube_rec.clone(),
            channel_id: "20".into(),
            package_name: "org.smarttube.stable".into(),
            publisher: "SmartTube".into(),
            display_name: "Recommended".into(),
            internal_provider_id: None,
            browsable: true,
        },
        ChannelMeta {
            key: smarttube_subs.clone(),
            channel_id: "21".into(),
            package_name: "org.smarttube.stable".into(),
            publisher: "SmartTube".into(),
            display_name: "Subscriptions".into(),
            internal_provider_id: None,
            browsable: true,
        },
        ChannelMeta {
            key: plex_recent.clone(),
            channel_id: "41".into(),
            package_name: "com.plexapp.android".into(),
            publisher: "Plex".into(),
            display_name: "Recently Added Movies".into(),
            internal_provider_id: Some("plex_recent".into()),
            browsable: true,
        },
        ChannelMeta {
            key: plex_on_deck.clone(),
            channel_id: "42".into(),
            package_name: "com.plexapp.android".into(),
            publisher: "Plex".into(),
            display_name: "On Deck".into(),
            internal_provider_id: Some("plex_on_deck".into()),
            browsable: true,
        },
        ChannelMeta {
            key: jellyfin_next.clone(),
            channel_id: "51".into(),
            package_name: "org.jellyfin.androidtv".into(),
            publisher: "Jellyfin".into(),
            display_name: "Next Up".into(),
            internal_provider_id: Some("jf_next".into()),
            browsable: true,
        },
    ];

    let listings = vec![
        listing(
            "tv:jellyfin:watch_next:1",
            ListingSource::WatchNext(WatchNextType::Continue),
            "org.jellyfin.androidtv",
            "Jellyfin",
            "Severance",
            Some(1_760_100_000_000),
            Some(0.63),
            Some(2022),
            Some("2"),
            Some("4"),
            Some("Woe's Hollow"),
            Some(
                "Mark leads an office team whose memories have been surgically divided between their work and personal lives.",
            ),
        ),
        listing(
            "tv:netflix:watch_next:1",
            ListingSource::WatchNext(WatchNextType::Continue),
            "com.netflix.ninja",
            "Netflix",
            "Arrival",
            Some(1_760_050_000_000),
            Some(0.42),
            Some(2016),
            None,
            None,
            None,
            Some(
                "A linguist works with the military to communicate with mysterious alien spacecraft after twelve vessels touch down across the globe.",
            ),
        ),
        listing(
            "tv:netflix:watch_next:2",
            ListingSource::WatchNext(WatchNextType::Continue),
            "com.netflix.ninja",
            "Netflix",
            "Andor",
            Some(1_759_900_000_000),
            Some(0.18),
            Some(2022),
            Some("1"),
            Some("10"),
            Some("One Way Out"),
            Some(
                "In an era filled with danger, deception and intrigue, Cassian Andor embarks on a path destined to turn him into a rebel hero.",
            ),
        ),
        // Duplicate normalized title with Watch Next above to verify deduplication.
        listing(
            "tv:stremio:preview:dup",
            ListingSource::Channel(stremio_continue.clone()),
            "com.stremio.one",
            "Stremio",
            "Severance",
            None,
            None,
            Some(2022),
            None,
            None,
            None,
            None,
        ),
        listing(
            "tv:stremio:preview:1",
            ListingSource::Channel(stremio_continue.clone()),
            "com.stremio.one",
            "Stremio",
            "The Devil's Plan",
            None,
            None,
            Some(2023),
            Some("1"),
            Some("7"),
            Some("Secret Number"),
            Some(
                "Twelve contestants face off in a week-long battle of wits, strategy, and shifting alliances for the ultimate prize.",
            ),
        ),
        listing(
            "tv:stremio:preview:2",
            ListingSource::Channel(stremio_continue),
            "com.stremio.one",
            "Stremio",
            "Silo",
            None,
            None,
            Some(2023),
            Some("2"),
            Some("3"),
            Some("Solo"),
            Some(
                "In a ruined and toxic future, thousands live in a giant silo deep underground with strict rules meant to protect them.",
            ),
        ),
        listing(
            "tv:smarttube:preview:1",
            ListingSource::Channel(smarttube_rec.clone()),
            "org.smarttube.stable",
            "SmartTube",
            "How 70mm IMAX Film Still Beats Digital Projection",
            None,
            None,
            None,
            None,
            None,
            None,
            Some(
                "An engineering deep dive into large-format celluloid optics, dynamic range, and theater calibration.",
            ),
        ),
        listing(
            "tv:smarttube:preview:2",
            ListingSource::Channel(smarttube_rec.clone()),
            "org.smarttube.stable",
            "SmartTube",
            "Designing Quiet Living-Room Interfaces",
            None,
            None,
            None,
            None,
            None,
            None,
            Some(
                "Why ten-foot typography, restrained motion, and dark atmospheric palettes age better than loud tiles.",
            ),
        ),
        listing(
            "tv:smarttube:preview:3",
            ListingSource::Channel(smarttube_rec),
            "org.smarttube.stable",
            "SmartTube",
            "Inside the Mali GPU Tile-Based Architecture",
            None,
            None,
            None,
            None,
            None,
            None,
            Some(
                "How tile memory, overdraw, and shader complexity govern 60 Hz frame pacing on embedded TV hardware.",
            ),
        ),
        listing(
            "tv:stremio:board:1",
            ListingSource::Channel(stremio_board.clone()),
            "com.stremio.one",
            "Stremio",
            "Slow Horses",
            None,
            None,
            Some(2022),
            Some("4"),
            Some("1"),
            Some("Identity Theft"),
            Some(
                "A dysfunctional team of MI5 agents and their obnoxious boss navigate espionage's smoke and mirrors.",
            ),
        ),
        listing(
            "tv:stremio:board:2",
            ListingSource::Channel(stremio_board),
            "com.stremio.one",
            "Stremio",
            "The Substance",
            None,
            None,
            Some(2024),
            None,
            None,
            None,
            Some(
                "A fading celebrity takes a black-market drug that temporarily creates a younger, better version of herself.",
            ),
        ),
        listing(
            "tv:smarttube:subs:1",
            ListingSource::Channel(smarttube_subs.clone()),
            "org.smarttube.stable",
            "SmartTube",
            "Why OLED Motion Looks Different at 24fps",
            None,
            None,
            None,
            None,
            None,
            None,
            Some(
                "Sample-and-hold persistence, judder, and cinematic cadence on modern living-room panels.",
            ),
        ),
        listing(
            "tv:smarttube:subs:2",
            ListingSource::Channel(smarttube_subs),
            "org.smarttube.stable",
            "SmartTube",
            "Restoring Classic 35mm Film Soundtracks",
            None,
            None,
            None,
            None,
            None,
            None,
            Some("Optical tracks, magnetic stems, and careful dynamic-range preservation."),
        ),
        listing(
            "tv:plex:recent:1",
            ListingSource::Channel(plex_recent.clone()),
            "com.plexapp.android",
            "Plex",
            "Lawrence of Arabia",
            None,
            None,
            Some(1962),
            None,
            None,
            None,
            Some(
                "The story of T.E. Lawrence, the English officer who successfully united and led the diverse Arab tribes.",
            ),
        ),
        listing(
            "tv:plex:recent:2",
            ListingSource::Channel(plex_recent),
            "com.plexapp.android",
            "Plex",
            "In the Mood for Love",
            None,
            None,
            Some(2000),
            None,
            None,
            None,
            Some(
                "Two neighbors form a bond after both suspect extramarital activities of their spouses.",
            ),
        ),
        listing(
            "tv:jellyfin:next:1",
            ListingSource::Channel(jellyfin_next),
            "org.jellyfin.androidtv",
            "Jellyfin",
            "Pachinko",
            None,
            None,
            Some(2022),
            Some("2"),
            Some("3"),
            Some("Chapter Eleven"),
            Some("The hopes and dreams of a Korean immigrant family across four generations."),
        ),
    ];

    home.watch_next_ids = listings
        .iter()
        .filter(|item| item.is_watch_next())
        .map(|item| item.id.clone())
        .collect();
    home.channel_listing_ids = listings
        .iter()
        .filter(|item| !item.is_watch_next() && item.id != "tv:stremio:preview:dup")
        .map(|item| item.id.clone())
        .collect();
    home.listings = listings
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();

    if let Some(video) = home.listings.get_mut("tv:smarttube:preview:1") {
        video.intent = Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ".into());
        video.artwork = Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".into());
        video.hero_artwork = vec!["https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg".into()];
    }
    if let Some(video) = home.listings.get("tv:smarttube:preview:1") {
        home.preferences.library = demo_library_state(video);
    }

    let movies_data = [
        (
            Entry {
                kind: Kind::Movie,
                id: 693134,
                title: "Dune: Part Two".into(),
                overview: Some("Paul Atreides unites with Chani and the Fremen while seeking revenge against the conspirators who destroyed his family.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(8.2),
                year: Some(2024),
                genres: vec!["Sci-Fi".into(), "Adventure".into(), "Drama".into()],
            },
            Details {
                runtime_minutes: Some(166),
                last_episode_runtime: false,
                seasons: None,
                tagline: Some("Long live the fighters.".into()),
                genres: vec!["Sci-Fi".into(), "Adventure".into(), "Drama".into()],
                imdb_id: Some("tt15239678".into()),
                watch_providers: vec!["Netflix".into(), "Amazon Prime Video".into()],
                trailer_key: Some("Way9Dexny3w".into()),
            },
            cinema_art([120, 62, 18], [208, 128, 42], [44, 24, 14]),
        ),
        (
            Entry {
                kind: Kind::Movie,
                id: 335984,
                title: "Blade Runner 2049".into(),
                overview: Some("A young blade runner's discovery of a long-buried secret leads him to track down former blade runner Rick Deckard.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(7.9),
                year: Some(2017),
                genres: vec!["Sci-Fi".into(), "Mystery".into(), "Drama".into()],
            },
            Details {
                runtime_minutes: Some(164),
                last_episode_runtime: false,
                seasons: None,
                tagline: Some("More human than human was our motto.".into()),
                genres: vec!["Sci-Fi".into(), "Mystery".into(), "Drama".into()],
                imdb_id: Some("tt1856101".into()),
                watch_providers: vec!["Netflix".into()],
                trailer_key: Some("gCcx85zbxz4".into()),
            },
            cinema_art([18, 76, 102], [40, 152, 178], [16, 26, 44]),
        ),
        (
            Entry {
                kind: Kind::Movie,
                id: 872585,
                title: "Oppenheimer".into(),
                overview: Some("The story of J. Robert Oppenheimer's role in the development of the atomic bomb during World War II.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(8.1),
                year: Some(2023),
                genres: vec!["Drama".into(), "History".into()],
            },
            Details {
                runtime_minutes: Some(181),
                last_episode_runtime: false,
                seasons: None,
                tagline: Some("The world forever changes.".into()),
                genres: vec!["Drama".into(), "History".into()],
                imdb_id: Some("tt15398776".into()),
                watch_providers: vec!["Amazon Prime Video".into()],
                trailer_key: Some("uYPbbksJxIg".into()),
            },
            cinema_art([136, 38, 22], [214, 98, 36], [34, 16, 18]),
        ),
        (
            Entry {
                kind: Kind::Movie,
                id: 157336,
                title: "Interstellar".into(),
                overview: Some("A team of explorers travels through a wormhole in space in an attempt to ensure humanity's survival.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(8.4),
                year: Some(2014),
                genres: vec!["Adventure".into(), "Drama".into(), "Sci-Fi".into()],
            },
            Details {
                runtime_minutes: Some(169),
                last_episode_runtime: false,
                seasons: None,
                tagline: Some("Mankind was born on Earth. It was never meant to die here.".into()),
                genres: vec!["Adventure".into(), "Drama".into(), "Sci-Fi".into()],
                imdb_id: Some("tt0816692".into()),
                watch_providers: vec!["Netflix".into(), "Amazon Prime Video".into()],
                trailer_key: Some("zSWdZVtXT7E".into()),
            },
            cinema_art([20, 44, 96], [68, 118, 186], [14, 22, 42]),
        ),
    ];

    let shows_data = [
        (
            Entry {
                kind: Kind::Tv,
                id: 126308,
                title: "Shōgun".into(),
                overview: Some("In Japan in the year 1600, Lord Yoshii Toranaga fights for his life as his enemies on the Council of Regents unite against him.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(8.5),
                year: Some(2024),
                genres: vec!["Drama".into(), "War & Politics".into()],
            },
            Details {
                runtime_minutes: Some(60),
                last_episode_runtime: false,
                seasons: Some(1),
                tagline: None,
                genres: vec!["Drama".into(), "War & Politics".into()],
                imdb_id: Some("tt2788316".into()),
                watch_providers: vec![],
                trailer_key: None,
            },
            cinema_art([112, 24, 34], [176, 56, 52], [26, 18, 24]),
        ),
        (
            Entry {
                kind: Kind::Tv,
                id: 94997,
                title: "Pluto".into(),
                overview: Some("When the world's seven most advanced robots and their human allies are murdered one by one, Inspector Gesicht discovers he is also in danger.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(8.1),
                year: Some(2023),
                genres: vec!["Animation".into(), "Sci-Fi & Fantasy".into(), "Mystery".into()],
            },
            Details {
                runtime_minutes: Some(58),
                last_episode_runtime: false,
                seasons: Some(1),
                tagline: None,
                genres: vec!["Animation".into(), "Sci-Fi & Fantasy".into(), "Mystery".into()],
                imdb_id: Some("tt26737616".into()),
                watch_providers: vec!["Netflix".into()],
                trailer_key: Some("6W1d_5N2p8w".into()),
            },
            cinema_art([22, 84, 72], [52, 162, 134], [14, 30, 34]),
        ),
        (
            Entry {
                kind: Kind::Tv,
                id: 95396,
                title: "Dark Matter".into(),
                overview: Some("A physicist is abducted into an alternate version of his life and must navigate a labyrinth of realities to return home.".into()),
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: Some(7.8),
                year: Some(2024),
                genres: vec!["Sci-Fi & Fantasy".into(), "Drama".into()],
            },
            Details {
                runtime_minutes: Some(52),
                last_episode_runtime: false,
                seasons: Some(1),
                tagline: Some("One life. Infinite possibilities.".into()),
                genres: vec!["Sci-Fi & Fantasy".into(), "Drama".into()],
                imdb_id: Some("tt19231492".into()),
                watch_providers: vec!["Amazon Prime Video".into()],
                trailer_key: None,
            },
            cinema_art([56, 32, 108], [116, 72, 188], [20, 16, 40]),
        ),
    ];

    // Assign distinct card and hero artwork & extracted palettes to listings too.
    let listing_art = [
        (
            "tv:jellyfin:watch_next:1",
            cinema_art([22, 82, 86], [56, 154, 148], [16, 30, 38]),
            cinema_art([46, 118, 122], [94, 192, 184], [22, 42, 52]).0,
        ),
        (
            "tv:netflix:watch_next:1",
            cinema_art([52, 74, 92], [118, 142, 160], [22, 28, 36]),
            cinema_art([88, 52, 74], [168, 92, 126], [30, 20, 32]).0,
        ),
        (
            "tv:netflix:watch_next:2",
            cinema_art([116, 54, 24], [192, 106, 44], [32, 20, 16]),
            cinema_art([76, 88, 34], [156, 174, 62], [26, 30, 16]).0,
        ),
        (
            "tv:stremio:preview:1",
            cinema_art([112, 28, 56], [184, 62, 92], [28, 16, 26]),
            cinema_art([56, 38, 108], [122, 88, 192], [20, 18, 42]).0,
        ),
        (
            "tv:stremio:preview:2",
            cinema_art([74, 68, 42], [148, 134, 78], [26, 24, 18]),
            cinema_art([42, 74, 68], [86, 152, 138], [18, 30, 28]).0,
        ),
        (
            "tv:smarttube:preview:1",
            cinema_art([126, 72, 24], [198, 134, 52], [32, 22, 14]),
            cinema_art([102, 42, 34], [184, 88, 66], [28, 18, 16]).0,
        ),
        (
            "tv:smarttube:preview:2",
            cinema_art([30, 56, 98], [76, 124, 186], [16, 24, 42]),
            cinema_art([46, 42, 112], [104, 94, 198], [20, 18, 44]).0,
        ),
        (
            "tv:smarttube:preview:3",
            cinema_art([28, 92, 64], [66, 166, 114], [16, 34, 26]),
            cinema_art([36, 78, 96], [82, 154, 182], [18, 30, 38]).0,
        ),
        (
            "tv:stremio:board:1",
            cinema_art([36, 48, 72], [82, 108, 152], [16, 22, 34]),
            cinema_art([52, 68, 96], [108, 134, 178], [20, 26, 38]).0,
        ),
        (
            "tv:stremio:board:2",
            cinema_art([124, 28, 62], [198, 62, 106], [30, 14, 24]),
            cinema_art([96, 36, 82], [174, 74, 146], [24, 16, 28]).0,
        ),
        (
            "tv:smarttube:subs:1",
            cinema_art([24, 64, 112], [58, 132, 204], [14, 24, 42]),
            cinema_art([44, 88, 128], [92, 164, 212], [18, 30, 44]).0,
        ),
        (
            "tv:smarttube:subs:2",
            cinema_art([98, 62, 28], [176, 118, 56], [28, 20, 14]),
            cinema_art([112, 48, 36], [192, 92, 72], [30, 18, 16]).0,
        ),
        (
            "tv:plex:recent:1",
            cinema_art([136, 82, 24], [218, 154, 62], [36, 24, 14]),
            cinema_art([108, 68, 28], [188, 132, 58], [30, 22, 14]).0,
        ),
        (
            "tv:plex:recent:2",
            cinema_art([104, 24, 32], [178, 52, 56], [28, 14, 16]),
            cinema_art([82, 42, 36], [156, 88, 72], [24, 16, 16]).0,
        ),
        (
            "tv:jellyfin:next:1",
            cinema_art([24, 72, 96], [56, 144, 178], [14, 26, 36]),
            cinema_art([48, 52, 108], [98, 106, 188], [18, 20, 38]).0,
        ),
    ];
    for (id, (source, palette), card_source) in listing_art {
        home.demo_tiles.insert(id.into(), card_source);
        home.demo_heroes.insert(id.into(), (source, palette));
    }

    let card_art_from_palette = |palette: &AmbientPalette| {
        let shift = |rgb: [f32; 3]| {
            [
                (rgb[2] * 255.0) as u8,
                (rgb[0] * 255.0) as u8,
                (rgb[1] * 255.0) as u8,
            ]
        };
        cinema_art(
            shift(palette.shadow),
            shift(palette.accent),
            shift(palette.glow_tint),
        )
        .0
    };

    let mut movies = Vec::with_capacity(movies_data.len());
    let mut shows = Vec::with_capacity(shows_data.len());
    let mut details = HashMap::new();
    for (entry, item_details, (source, palette)) in movies_data {
        let id = format!("tmdb:{}:{}", entry.kind.path(), entry.id);
        home.demo_tiles
            .insert(id.clone(), card_art_from_palette(&palette));
        home.demo_heroes.insert(id.clone(), (source, palette));
        details.insert(id, item_details);
        movies.push(entry);
    }
    for (entry, item_details, (source, palette)) in shows_data {
        let id = format!("tmdb:{}:{}", entry.kind.path(), entry.id);
        home.demo_tiles
            .insert(id.clone(), card_art_from_palette(&palette));
        home.demo_heroes.insert(id.clone(), (source, palette));
        details.insert(id, item_details);
        shows.push(entry);
    }

    let mut rows = BTreeMap::new();
    rows.insert("trending-movies".into(), movies);
    rows.insert("trending-tv".into(), shows);
    home.catalog.install_demo_rows(rows, details);
    sync_demo_tmdb_rows(home);
}

fn demo_catalog_pool() -> Vec<Entry> {
    vec![
        Entry {
            kind: Kind::Movie,
            id: 693134,
            title: "Dune: Part Two".into(),
            overview: Some("Paul Atreides unites with Chani and the Fremen while seeking revenge against the conspirators who destroyed his family.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(8.2),
            year: Some(2024),
            genres: vec!["Sci-Fi".into(), "Adventure".into(), "Drama".into()],
        },
        Entry {
            kind: Kind::Movie,
            id: 335984,
            title: "Blade Runner 2049".into(),
            overview: Some("A young blade runner's discovery of a long-buried secret leads him to track down former blade runner Rick Deckard.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(7.9),
            year: Some(2017),
            genres: vec!["Sci-Fi".into(), "Mystery".into(), "Drama".into()],
        },
        Entry {
            kind: Kind::Movie,
            id: 872585,
            title: "Oppenheimer".into(),
            overview: Some("The story of J. Robert Oppenheimer's role in the development of the atomic bomb during World War II.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(8.1),
            year: Some(2023),
            genres: vec!["Drama".into(), "History".into()],
        },
        Entry {
            kind: Kind::Movie,
            id: 157336,
            title: "Interstellar".into(),
            overview: Some("A team of explorers travels through a wormhole in space in an attempt to ensure humanity's survival.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(8.4),
            year: Some(2014),
            genres: vec!["Adventure".into(), "Drama".into(), "Sci-Fi".into()],
        },
        Entry {
            kind: Kind::Tv,
            id: 126308,
            title: "Shōgun".into(),
            overview: Some("In Japan in the year 1600, Lord Yoshii Toranaga fights for his life as his enemies on the Council of Regents unite against him.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(8.5),
            year: Some(2024),
            genres: vec!["Drama".into(), "War & Politics".into()],
        },
        Entry {
            kind: Kind::Tv,
            id: 94997,
            title: "Pluto".into(),
            overview: Some("When the world's seven most advanced robots and their human allies are murdered one by one, Inspector Gesicht discovers he is also in danger.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(8.1),
            year: Some(2023),
            genres: vec!["Animation".into(), "Sci-Fi & Fantasy".into(), "Mystery".into()],
        },
        Entry {
            kind: Kind::Tv,
            id: 95396,
            title: "Dark Matter".into(),
            overview: Some("A physicist is abducted into an alternate version of his life and must navigate a labyrinth of realities to return home.".into()),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(7.8),
            year: Some(2024),
            genres: vec!["Sci-Fi & Fantasy".into(), "Drama".into()],
        },
    ]
}

/// Builds deterministic demo entries matching `spec` for Linux row editor testing.
pub fn entries_for_tmdb_spec(spec: &TmdbRowSpec) -> Vec<Entry> {
    let clean = spec.sanitized();
    let pool = demo_catalog_pool();
    let mut entries: Vec<Entry> = pool
        .into_iter()
        .filter(|entry| match clean.media_type {
            TmdbMediaType::Movie => entry.kind == Kind::Movie,
            TmdbMediaType::Tv => entry.kind == Kind::Tv,
            TmdbMediaType::Mixed => true,
        })
        .collect();

    if clean.preset == TmdbPreset::Discover {
        if !clean.genres.is_empty() {
            let valid = tmdb_genres_for_media_type(clean.media_type);
            let wanted: Vec<&str> = clean
                .genres
                .iter()
                .filter_map(|id| valid.iter().find(|opt| opt.id == *id).map(|opt| opt.label))
                .collect();
            if !wanted.is_empty() {
                entries.retain(|entry| {
                    wanted.iter().any(|label| {
                        entry
                            .genres
                            .iter()
                            .any(|g| g.eq_ignore_ascii_case(label) || g.contains(label))
                    })
                });
            }
        }
        if let Some(min_year) = clean.year_min {
            entries.retain(|entry| entry.year.is_some_and(|y| y >= min_year));
        }
        if let Some(max_year) = clean.year_max {
            entries.retain(|entry| entry.year.is_some_and(|y| y <= max_year));
        }
        if let Some(min_rating) = clean.min_rating {
            entries.retain(|entry| entry.rating.is_some_and(|r| r >= f64::from(min_rating)));
        }
        match clean.sort_order {
            TmdbSortOrder::VoteAverageDesc => {
                entries.sort_by(|a, b| b.rating.unwrap_or(0.0).total_cmp(&a.rating.unwrap_or(0.0)))
            }
            TmdbSortOrder::ReleaseDateDesc => {
                entries.sort_by(|a, b| b.year.unwrap_or(0).cmp(&a.year.unwrap_or(0)))
            }
            TmdbSortOrder::PopularityDesc | TmdbSortOrder::RevenueDesc => {}
        }
    }

    entries.truncate(usize::from(clean.limit));
    entries
}

pub fn sync_demo_tmdb_rows(home: &mut Home) {
    let specs: Vec<(String, TmdbRowSpec)> = home
        .preferences
        .rows
        .iter()
        .filter_map(|row| match &row.source {
            RowSource::Tmdb(spec) => Some((row.id.clone(), spec.clone())),
            _ => None,
        })
        .collect();
    for (row_id, spec) in specs {
        home.catalog
            .set_demo_row(row_id, entries_for_tmdb_spec(&spec));
    }
}

#[cfg(test)]
mod tests {
    use super::{demo_library_state, listing};
    use screenroom_core::{
        library::{MediaKey, WatchlistItem},
        rows::ChannelKey,
        tv_listings::{CatalogKind, Listing, ListingSource},
    };

    #[test]
    fn linux_library_fixture_covers_tmdb_smarttube_and_hidden_media() {
        let channel = listing(
            "tv:smarttube:fixture",
            ListingSource::Channel(ChannelKey::by_display_name(
                "org.smarttube.stable",
                "Recommended",
            )),
            "org.smarttube.stable",
            "SmartTube",
            "Fixture video",
            None,
            None,
            None,
            None,
            None,
            None,
            Some("Saved channel snapshot"),
        );
        let channel = Listing {
            intent: Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ".into()),
            artwork: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".into()),
            ..channel
        };
        let library = demo_library_state(&channel);
        assert_eq!(library.watchlist.len(), 2);
        assert!(matches!(
            library.watchlist[0],
            WatchlistItem::Channel { .. }
        ));
        assert!(matches!(
            library.watchlist[1],
            WatchlistItem::Tmdb {
                tmdb_id: 693134,
                ..
            }
        ));
        assert!(library.is_in_watchlist(&MediaKey::youtube("dQw4w9WgXcQ").unwrap()));
        assert!(library.is_media_hidden(&MediaKey::tmdb(CatalogKind::Movie, 335984)));
    }
}
