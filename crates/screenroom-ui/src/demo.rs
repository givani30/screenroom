//! Local fixtures for exercising the shared GPUI views on Linux.
//!
//! Generates lightweight in-memory multi-palette cinema artwork (uncompressed
//! 24-bit BMPs) and realistic Continue Watching + Trending fixtures so motion,
//! focus elevation, ambient color transitions, backdrop parallax, and hero copy
//! can all be developed and verified on desktop without network or Android.

use std::sync::Arc;

use gpui::{Image, ImageFormat, ImageSource};
use screenroom_core::{
    color::{AmbientPalette, extract_ambient_bgra},
    navigation::Shelf,
    tv_listings::{CatalogKind, Listing, ShelfKind},
};

use crate::Home;

#[derive(Clone, Debug)]
pub(crate) struct DemoCatalogItem {
    pub title: String,
    pub is_tv: bool,
    pub year: Option<u16>,
    pub genres: Vec<String>,
    pub rating: Option<f64>,
    pub overview: Option<String>,
}

fn listing(
    id: &str,
    shelf: ShelfKind,
    package: &str,
    publisher: &'static str,
    title: &str,
    played: Option<i64>,
    progress: Option<f32>,
    release_year: Option<u16>,
    season: Option<&str>,
    episode: Option<&str>,
    episode_title: Option<&str>,
    description: Option<&str>,
) -> Listing {
    Listing {
        id: id.into(),
        package: package.into(),
        publisher,
        shelf,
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

/// Builds a lightweight 160x90 scenic gradient BMP and extracts its real
/// `AmbientPalette` through `screenroom_core::color::extract_ambient_bgra`.
fn cinema_art(top_left: [u8; 3], mid: [u8; 3], bottom_right: [u8; 3]) -> (ImageSource, AmbientPalette) {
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

    let listings = vec![
        listing(
            "tv:jellyfin:watch_next:1",
            ShelfKind::WatchNext,
            "org.jellyfin.androidtv",
            "Jellyfin",
            "Severance",
            Some(1_760_100_000_000),
            Some(0.63),
            Some(2022),
            Some("2"),
            Some("4"),
            Some("Woe's Hollow"),
            Some("Mark leads an office team whose memories have been surgically divided between their work and personal lives."),
        ),
        listing(
            "tv:netflix:watch_next:1",
            ShelfKind::WatchNext,
            "com.netflix.ninja",
            "Netflix",
            "Arrival",
            Some(1_760_050_000_000),
            Some(0.42),
            Some(2016),
            None,
            None,
            None,
            Some("A linguist works with the military to communicate with mysterious alien spacecraft after twelve vessels touch down across the globe."),
        ),
        listing(
            "tv:netflix:watch_next:2",
            ShelfKind::WatchNext,
            "com.netflix.ninja",
            "Netflix",
            "Andor",
            Some(1_759_900_000_000),
            Some(0.18),
            Some(2022),
            Some("1"),
            Some("10"),
            Some("One Way Out"),
            Some("In an era filled with danger, deception and intrigue, Cassian Andor embarks on a path destined to turn him into a rebel hero."),
        ),
        // Duplicate normalized title with Watch Next above to verify deduplication.
        listing(
            "tv:stremio:preview:dup",
            ShelfKind::Stremio,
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
            ShelfKind::Stremio,
            "com.stremio.one",
            "Stremio",
            "The Devil's Plan",
            None,
            None,
            Some(2023),
            Some("1"),
            Some("7"),
            Some("Secret Number"),
            Some("Twelve contestants face off in a week-long battle of wits, strategy, and shifting alliances for the ultimate prize."),
        ),
        listing(
            "tv:stremio:preview:2",
            ShelfKind::Stremio,
            "com.stremio.one",
            "Stremio",
            "Silo",
            None,
            None,
            Some(2023),
            Some("2"),
            Some("3"),
            Some("Solo"),
            Some("In a ruined and toxic future, thousands live in a giant silo deep underground with strict rules meant to protect them."),
        ),
        listing(
            "tv:smarttube:preview:1",
            ShelfKind::Recommended,
            "org.smarttube.stable",
            "SmartTube",
            "How 70mm IMAX Film Still Beats Digital Projection",
            None,
            None,
            None,
            None,
            None,
            None,
            Some("An engineering deep dive into large-format celluloid optics, dynamic range, and theater calibration."),
        ),
        listing(
            "tv:smarttube:preview:2",
            ShelfKind::Recommended,
            "org.smarttube.stable",
            "SmartTube",
            "Designing Quiet Living-Room Interfaces",
            None,
            None,
            None,
            None,
            None,
            None,
            Some("Why ten-foot typography, restrained motion, and dark atmospheric palettes age better than loud tiles."),
        ),
        listing(
            "tv:smarttube:preview:3",
            ShelfKind::Recommended,
            "org.smarttube.stable",
            "SmartTube",
            "Inside the Mali GPU Tile-Based Architecture",
            None,
            None,
            None,
            None,
            None,
            None,
            Some("How tile memory, overdraw, and shader complexity govern 60 Hz frame pacing on embedded TV hardware."),
        ),
    ];

    let stremio_ids: Vec<String> = listings
        .iter()
        .filter(|item| item.shelf == ShelfKind::Stremio)
        .map(|item| item.id.clone())
        .collect();
    let watch_next_ids: Vec<String> = listings
        .iter()
        .filter(|item| item.shelf == ShelfKind::WatchNext)
        .map(|item| item.id.clone())
        .collect();
    let recommended_ids: Vec<String> = listings
        .iter()
        .filter(|item| item.shelf == ShelfKind::Recommended)
        .map(|item| item.id.clone())
        .collect();
    home.listing_shelves = vec![
        Shelf {
            id: "stremio".into(),
            items: stremio_ids,
            visible: true,
            show_empty_target: false,
        },
        Shelf {
            id: "watch-next".into(),
            items: watch_next_ids,
            visible: true,
            show_empty_target: false,
        },
        Shelf {
            id: "recommended".into(),
            items: recommended_ids,
            visible: true,
            show_empty_target: false,
        },
    ];
    home.listings = listings
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();

    let movies = [
        (
            "tmdb:movie:693134",
            DemoCatalogItem {
                title: "Dune: Part Two".into(),
                is_tv: false,
                year: Some(2024),
                genres: vec!["Sci-Fi".into(), "Adventure".into(), "Drama".into()],
                rating: Some(8.2),
                overview: Some("Paul Atreides unites with Chani and the Fremen while seeking revenge against the conspirators who destroyed his family.".into()),
            },
            cinema_art([120, 62, 18], [208, 128, 42], [44, 24, 14]),
        ),
        (
            "tmdb:movie:335984",
            DemoCatalogItem {
                title: "Blade Runner 2049".into(),
                is_tv: false,
                year: Some(2017),
                genres: vec!["Sci-Fi".into(), "Mystery".into(), "Drama".into()],
                rating: Some(7.9),
                overview: Some("A young blade runner's discovery of a long-buried secret leads him to track down former blade runner Rick Deckard.".into()),
            },
            cinema_art([18, 76, 102], [40, 152, 178], [16, 26, 44]),
        ),
        (
            "tmdb:movie:872585",
            DemoCatalogItem {
                title: "Oppenheimer".into(),
                is_tv: false,
                year: Some(2023),
                genres: vec!["Drama".into(), "History".into()],
                rating: Some(8.1),
                overview: Some("The story of J. Robert Oppenheimer's role in the development of the atomic bomb during World War II.".into()),
            },
            cinema_art([136, 38, 22], [214, 98, 36], [34, 16, 18]),
        ),
        (
            "tmdb:movie:157336",
            DemoCatalogItem {
                title: "Interstellar".into(),
                is_tv: false,
                year: Some(2014),
                genres: vec!["Adventure".into(), "Drama".into(), "Sci-Fi".into()],
                rating: Some(8.4),
                overview: Some("A team of explorers travels through a wormhole in space in an attempt to ensure humanity's survival.".into()),
            },
            cinema_art([20, 44, 96], [68, 118, 186], [14, 22, 42]),
        ),
    ];

    let shows = [
        (
            "tmdb:tv:126308",
            DemoCatalogItem {
                title: "Shōgun".into(),
                is_tv: true,
                year: Some(2024),
                genres: vec!["Drama".into(), "War & Politics".into()],
                rating: Some(8.5),
                overview: Some("In Japan in the year 1600, Lord Yoshii Toranaga fights for his life as his enemies on the Council of Regents unite against him.".into()),
            },
            cinema_art([112, 24, 34], [176, 56, 52], [26, 18, 24]),
        ),
        (
            "tmdb:tv:94997",
            DemoCatalogItem {
                title: "Pluto".into(),
                is_tv: true,
                year: Some(2023),
                genres: vec!["Animation".into(), "Sci-Fi & Fantasy".into(), "Mystery".into()],
                rating: Some(8.1),
                overview: Some("When the world's seven most advanced robots and their human allies are murdered one by one, Inspector Gesicht discovers he is also in danger.".into()),
            },
            cinema_art([22, 84, 72], [52, 162, 134], [14, 30, 34]),
        ),
        (
            "tmdb:tv:95396",
            DemoCatalogItem {
                title: "Dark Matter".into(),
                is_tv: true,
                year: Some(2024),
                genres: vec!["Sci-Fi & Fantasy".into(), "Drama".into()],
                rating: Some(7.8),
                overview: Some("A physicist is abducted into an alternate version of his life and must navigate a labyrinth of realities to return home.".into()),
            },
            cinema_art([56, 32, 108], [116, 72, 188], [20, 16, 40]),
        ),
    ];

    // Assign distinct card and hero artwork & extracted palettes to listings too.
    let listing_art = [
        ("tv:jellyfin:watch_next:1", cinema_art([22, 82, 86], [56, 154, 148], [16, 30, 38]), cinema_art([46, 118, 122], [94, 192, 184], [22, 42, 52]).0),
        ("tv:netflix:watch_next:1", cinema_art([52, 74, 92], [118, 142, 160], [22, 28, 36]), cinema_art([88, 52, 74], [168, 92, 126], [30, 20, 32]).0),
        ("tv:netflix:watch_next:2", cinema_art([116, 54, 24], [192, 106, 44], [32, 20, 16]), cinema_art([76, 88, 34], [156, 174, 62], [26, 30, 16]).0),
        ("tv:stremio:preview:1", cinema_art([112, 28, 56], [184, 62, 92], [28, 16, 26]), cinema_art([56, 38, 108], [122, 88, 192], [20, 18, 42]).0),
        ("tv:stremio:preview:2", cinema_art([74, 68, 42], [148, 134, 78], [26, 24, 18]), cinema_art([42, 74, 68], [86, 152, 138], [18, 30, 28]).0),
        ("tv:smarttube:preview:1", cinema_art([126, 72, 24], [198, 134, 52], [32, 22, 14]), cinema_art([102, 42, 34], [184, 88, 66], [28, 18, 16]).0),
        ("tv:smarttube:preview:2", cinema_art([30, 56, 98], [76, 124, 186], [16, 24, 42]), cinema_art([46, 42, 112], [104, 94, 198], [20, 18, 44]).0),
        ("tv:smarttube:preview:3", cinema_art([28, 92, 64], [66, 166, 114], [16, 34, 26]), cinema_art([36, 78, 96], [82, 154, 182], [18, 30, 38]).0),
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

    let mut movie_ids = Vec::new();
    for (id, item, (source, palette)) in movies {
        movie_ids.push(id.to_owned());
        home.demo_catalog.insert(id.to_owned(), item);
        home.demo_tiles
            .insert(id.to_owned(), card_art_from_palette(&palette));
        home.demo_heroes.insert(id.to_owned(), (source, palette));
    }
    let mut show_ids = Vec::new();
    for (id, item, (source, palette)) in shows {
        show_ids.push(id.to_owned());
        home.demo_catalog.insert(id.to_owned(), item);
        home.demo_tiles
            .insert(id.to_owned(), card_art_from_palette(&palette));
        home.demo_heroes.insert(id.to_owned(), (source, palette));
    }

    home.demo_catalog_shelves = vec![
        Shelf {
            id: "trending-movies".into(),
            items: movie_ids,
            visible: true,
            show_empty_target: false,
        },
        Shelf {
            id: "trending-tv".into(),
            items: show_ids,
            visible: true,
            show_empty_target: false,
        },
    ];
}
