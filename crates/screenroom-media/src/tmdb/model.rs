//! TMDB data model: the `Kind`/`Entry`/`Details` types shared by the client,
//! caches, and callers, plus watchlist artwork URL helpers.

use screenroom_core::library::WatchlistItem;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Movie,
    Tv,
}

impl Kind {
    pub fn path(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Tv => "tv",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Entry {
    pub kind: Kind,
    pub id: u64,
    pub title: String,
    pub overview: Option<String>,
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub card_backdrop_path: Option<String>,
    pub poster_path: Option<String>,
    pub rating: Option<f64>,
    pub year: Option<u16>,
    #[serde(default)]
    pub genres: Vec<String>,
}

impl Entry {
    pub fn card_tile_artwork(&self) -> Option<String> {
        self.card_backdrop_path
            .as_deref()
            .map(|path| format!("https://image.tmdb.org/t/p/w780{path}"))
    }

    pub fn tile_artwork(&self) -> Option<String> {
        self.card_tile_artwork()
            .or_else(|| {
                self.backdrop_path
                    .as_deref()
                    .map(|path| format!("https://image.tmdb.org/t/p/w780{path}"))
            })
            .or_else(|| {
                self.poster_path
                    .as_deref()
                    .map(|path| format!("https://image.tmdb.org/t/p/w342{path}"))
            })
    }

    pub fn poster_artwork(&self) -> Option<String> {
        self.poster_path
            .as_deref()
            .map(|path| format!("https://image.tmdb.org/t/p/w342{path}"))
    }

    pub fn hero_artwork(&self) -> Option<String> {
        self.backdrop_path
            .as_deref()
            .map(|path| format!("https://image.tmdb.org/t/p/w1280{path}"))
    }
}

pub fn watchlist_tile_artwork(item: &WatchlistItem) -> Option<String> {
    let WatchlistItem::Tmdb {
        card_backdrop_path,
        backdrop_path,
        poster_path,
        ..
    } = item
    else {
        return None;
    };
    card_backdrop_path
        .as_deref()
        .filter(|path| valid_image(path))
        .map(|path| format!("https://image.tmdb.org/t/p/w780{path}"))
        .or_else(|| {
            backdrop_path
                .as_deref()
                .filter(|path| valid_image(path))
                .map(|path| format!("https://image.tmdb.org/t/p/w780{path}"))
        })
        .or_else(|| {
            poster_path
                .as_deref()
                .filter(|path| valid_image(path))
                .map(|path| format!("https://image.tmdb.org/t/p/w342{path}"))
        })
}

pub fn watchlist_hero_artwork(item: &WatchlistItem) -> Option<String> {
    let WatchlistItem::Tmdb {
        backdrop_path,
        card_backdrop_path,
        ..
    } = item
    else {
        return None;
    };
    backdrop_path
        .as_deref()
        .filter(|path| valid_image(path))
        .map(|path| format!("https://image.tmdb.org/t/p/w1280{path}"))
        .or_else(|| {
            card_backdrop_path
                .as_deref()
                .filter(|path| valid_image(path))
                .map(|path| format!("https://image.tmdb.org/t/p/w1280{path}"))
        })
}

pub struct Query<'a> {
    pub title: &'a str,
    pub kind: Option<Kind>,
    pub year: Option<u16>,
    pub tmdb_id: Option<u64>,
    pub imdb_id: Option<&'a str>,
}

impl Query<'_> {
    pub(super) fn cache_key(&self, normalized: &str, language: &str) -> String {
        serde_json::json!([
            normalized,
            self.kind,
            self.year,
            self.tmdb_id,
            self.imdb_id,
            language
        ])
        .to_string()
    }
}

#[derive(Clone, Debug)]
pub struct Details {
    pub runtime_minutes: Option<u16>,
    pub last_episode_runtime: bool,
    pub seasons: Option<u16>,
    pub tagline: Option<String>,
    pub genres: Vec<String>,
    pub imdb_id: Option<String>,
    pub watch_providers: Vec<String>,
    pub trailer_key: Option<String>,
}

pub(super) fn valid_imdb(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

pub(super) fn valid_image(path: &str) -> bool {
    path.strip_prefix('/')
        .and_then(|path| path.rsplit_once('.'))
        .is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && stem.bytes().all(|byte| byte.is_ascii_alphanumeric())
                && matches!(extension, "jpg" | "png")
        })
}
