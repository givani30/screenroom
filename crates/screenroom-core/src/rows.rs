use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const DEFAULT_INITIAL_ROW: &str = "favorites";
pub const ROWS_SCHEMA_VERSION: u32 = 2;

/// Stable identifier for an Android TV preview channel.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelKey {
    pub package_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal_provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
}

impl ChannelKey {
    /// Builds a `ChannelKey`, trimming string fields and discarding empty values.
    pub fn from_metadata(
        package_name: impl Into<String>,
        internal_provider_id: Option<&str>,
        display_name: Option<&str>,
        channel_id: Option<&str>,
    ) -> Self {
        Self {
            package_name: package_name.into().trim().to_owned(),
            internal_provider_id: non_empty(internal_provider_id),
            display_name: non_empty(display_name),
            channel_id: non_empty(channel_id),
        }
    }

    /// Builds a `ChannelKey` identified by package name and channel display name.
    pub fn by_display_name(
        package_name: impl Into<String>,
        display_name: impl Into<String>,
    ) -> Self {
        Self::from_metadata(package_name, None, Some(display_name.into().as_str()), None)
    }

    /// Returns a deterministic canonical identifier with priority:
    /// `internal_provider_id` -> `display_name` -> `channel_id` -> `default`.
    pub fn canonical_id(&self) -> String {
        if let Some(pid) = self.internal_provider_id.as_deref() {
            format!("channel:{}:pid:{pid}", self.package_name)
        } else if let Some(name) = self.display_name.as_deref() {
            format!(
                "channel:{}:name:{}",
                self.package_name,
                name.to_ascii_lowercase()
            )
        } else if let Some(id) = self.channel_id.as_deref() {
            format!("channel:{}:id:{id}", self.package_name)
        } else {
            format!("channel:{}:default", self.package_name)
        }
    }

    /// Matches another `ChannelKey` from the same package using the highest-priority
    /// shared identifier (`internal_provider_id` -> `display_name` -> `channel_id`).
    pub fn matches(&self, other: &Self) -> bool {
        if self.package_name != other.package_name {
            return false;
        }
        if let (Some(a), Some(b)) = (&self.internal_provider_id, &other.internal_provider_id) {
            return a == b;
        }
        if let (Some(a), Some(b)) = (&self.display_name, &other.display_name) {
            return a.eq_ignore_ascii_case(b);
        }
        if let (Some(a), Some(b)) = (&self.channel_id, &other.channel_id) {
            return a == b;
        }
        false
    }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TmdbMediaType {
    #[default]
    Movie,
    Tv,
    Mixed,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TmdbPreset {
    #[default]
    Trending,
    Popular,
    TopRated,
    Upcoming,
    Discover,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TmdbSortOrder {
    #[default]
    PopularityDesc,
    VoteAverageDesc,
    ReleaseDateDesc,
    RevenueDesc,
}

/// Configurable TMDB shelf specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TmdbRowSpec {
    pub media_type: TmdbMediaType,
    pub preset: TmdbPreset,
    pub genres: Vec<u32>,
    pub year_min: Option<u16>,
    pub year_max: Option<u16>,
    pub min_rating: Option<f32>,
    pub min_votes: Option<u32>,
    pub language: Option<String>,
    pub region: Option<String>,
    pub watch_providers: Vec<u32>,
    pub sort_order: TmdbSortOrder,
    /// Maximum entries per TMDB page fetch (TMDB serves 20 per page for
    /// most endpoints). Doubles as the shelf's initial batch size; later
    /// pages are appended by trailing-focus prefetch.
    pub limit: u8,
}

impl Default for TmdbRowSpec {
    fn default() -> Self {
        Self {
            media_type: TmdbMediaType::Movie,
            preset: TmdbPreset::Trending,
            genres: Vec::new(),
            year_min: None,
            year_max: None,
            min_rating: None,
            min_votes: None,
            language: None,
            region: None,
            watch_providers: Vec::new(),
            sort_order: TmdbSortOrder::PopularityDesc,
            limit: 20,
        }
    }
}

impl TmdbRowSpec {
    pub fn trending_movies() -> Self {
        Self {
            media_type: TmdbMediaType::Movie,
            preset: TmdbPreset::Trending,
            ..Self::default()
        }
    }

    pub fn trending_tv() -> Self {
        Self {
            media_type: TmdbMediaType::Tv,
            preset: TmdbPreset::Trending,
            ..Self::default()
        }
    }

    /// Returns a canonicalized copy with invalid endpoint/filter combinations stripped.
    pub fn sanitized(&self) -> Self {
        let mut out = self.clone();
        out.limit = out.limit.clamp(1, 40);
        out.language = non_empty(out.language.as_deref());
        out.region = non_empty(out.region.as_deref()).map(|r| r.to_ascii_uppercase());

        if out.preset != TmdbPreset::Discover {
            out.genres.clear();
            out.year_min = None;
            out.year_max = None;
            out.min_rating = None;
            out.min_votes = None;
            out.watch_providers.clear();
            out.sort_order = TmdbSortOrder::PopularityDesc;
            if out.preset == TmdbPreset::Trending {
                out.region = None;
            }
        } else {
            out.genres.sort_unstable();
            out.genres.dedup();
            out.watch_providers.sort_unstable();
            out.watch_providers.dedup();
            if let (Some(min), Some(max)) = (out.year_min, out.year_max)
                && min > max
            {
                out.year_min = Some(max);
                out.year_max = Some(min);
            }
            out.min_rating = out
                .min_rating
                .filter(|r| r.is_finite() && (0.0..=10.0).contains(r))
                .map(|r| (r * 10.0).round() / 10.0);
            out.min_votes = out.min_votes.filter(|&v| v > 0);
            if out.media_type == TmdbMediaType::Tv && out.sort_order == TmdbSortOrder::RevenueDesc {
                out.sort_order = TmdbSortOrder::PopularityDesc;
            }
        }
        out
    }

    /// Prunes `genres` to only those valid for `self.media_type` and clears
    /// `RevenueDesc` when switching away from `Movie`.
    pub fn retain_valid_genres(&mut self) {
        let valid = tmdb_genres_for_media_type(self.media_type);
        self.genres
            .retain(|id| valid.iter().any(|opt| opt.id == *id));
        if self.media_type != TmdbMediaType::Movie && self.sort_order == TmdbSortOrder::RevenueDesc
        {
            self.sort_order = TmdbSortOrder::PopularityDesc;
        }
    }

    /// Generates a concise, natural row title from the spec.
    pub fn suggested_title(&self) -> String {
        let media = match self.media_type {
            TmdbMediaType::Movie => "Movies",
            TmdbMediaType::Tv => "TV",
            TmdbMediaType::Mixed => "Movies & TV",
        };
        match self.preset {
            TmdbPreset::Trending => format!("Trending {media}"),
            TmdbPreset::Popular => format!("Popular {media}"),
            TmdbPreset::TopRated => format!("Top Rated {media}"),
            TmdbPreset::Upcoming => match self.media_type {
                TmdbMediaType::Movie => "Upcoming Movies".into(),
                TmdbMediaType::Tv => "On the Air TV".into(),
                TmdbMediaType::Mixed => "Upcoming & On the Air".into(),
            },
            TmdbPreset::Discover => {
                let genre_label = self.genres.first().and_then(|id| {
                    tmdb_genres_for_media_type(self.media_type)
                        .iter()
                        .find(|opt| opt.id == *id)
                        .map(|opt| opt.label)
                });
                let prefix = match self.sort_order {
                    TmdbSortOrder::VoteAverageDesc => Some("Top"),
                    TmdbSortOrder::ReleaseDateDesc => Some("New"),
                    _ => None,
                };
                match (prefix, genre_label) {
                    (Some(p), Some(g)) => format!("{p} {g} {media}"),
                    (None, Some(g)) => format!("{g} {media}"),
                    (Some(p), None) => format!("{p} {media}"),
                    (None, None) => format!("Discover {media}"),
                }
            }
        }
    }

    /// Compact human-readable description for Active Home Rows subtitles.
    pub fn summary(&self) -> String {
        let preset = match self.preset {
            TmdbPreset::Trending => "Trending",
            TmdbPreset::Popular => "Popular",
            TmdbPreset::TopRated => "Top Rated",
            TmdbPreset::Upcoming => "Upcoming",
            TmdbPreset::Discover => "Discover",
        };
        let media = match self.media_type {
            TmdbMediaType::Movie => "Movies",
            TmdbMediaType::Tv => "TV",
            TmdbMediaType::Mixed => "Movies & TV",
        };
        let mut parts = vec![format!("TMDB · {preset} {media}")];
        if self.preset == TmdbPreset::Discover {
            if !self.genres.is_empty() {
                let valid = tmdb_genres_for_media_type(self.media_type);
                let labels: Vec<&str> = self
                    .genres
                    .iter()
                    .filter_map(|id| valid.iter().find(|opt| opt.id == *id).map(|opt| opt.label))
                    .take(2)
                    .collect();
                if !labels.is_empty() {
                    parts.push(labels.join(", "));
                } else {
                    parts.push(format!("{} genres", self.genres.len()));
                }
            }
            if let Some(rating) = self.min_rating {
                parts.push(format!("★ {rating:.1}+"));
            }
            if !self.watch_providers.is_empty() {
                parts.push(format!("{} providers", self.watch_providers.len()));
            }
        }
        if let Some(region) = &self.region
            && tmdb_supports_region(self.preset, self.media_type)
        {
            parts.push(region.clone());
        }
        parts.join(" · ")
    }
}

/// Option entry for TMDB genres and watch providers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TmdbOption {
    pub id: u32,
    pub label: &'static str,
}

const MOVIE_GENRES: &[TmdbOption] = &[
    TmdbOption {
        id: 28,
        label: "Action",
    },
    TmdbOption {
        id: 12,
        label: "Adventure",
    },
    TmdbOption {
        id: 16,
        label: "Animation",
    },
    TmdbOption {
        id: 35,
        label: "Comedy",
    },
    TmdbOption {
        id: 80,
        label: "Crime",
    },
    TmdbOption {
        id: 99,
        label: "Documentary",
    },
    TmdbOption {
        id: 18,
        label: "Drama",
    },
    TmdbOption {
        id: 10751,
        label: "Family",
    },
    TmdbOption {
        id: 14,
        label: "Fantasy",
    },
    TmdbOption {
        id: 36,
        label: "History",
    },
    TmdbOption {
        id: 27,
        label: "Horror",
    },
    TmdbOption {
        id: 10402,
        label: "Music",
    },
    TmdbOption {
        id: 9648,
        label: "Mystery",
    },
    TmdbOption {
        id: 10749,
        label: "Romance",
    },
    TmdbOption {
        id: 878,
        label: "Sci-Fi",
    },
    TmdbOption {
        id: 53,
        label: "Thriller",
    },
    TmdbOption {
        id: 10752,
        label: "War",
    },
    TmdbOption {
        id: 37,
        label: "Western",
    },
];

const TV_GENRES: &[TmdbOption] = &[
    TmdbOption {
        id: 10759,
        label: "Action & Adventure",
    },
    TmdbOption {
        id: 16,
        label: "Animation",
    },
    TmdbOption {
        id: 35,
        label: "Comedy",
    },
    TmdbOption {
        id: 80,
        label: "Crime",
    },
    TmdbOption {
        id: 99,
        label: "Documentary",
    },
    TmdbOption {
        id: 18,
        label: "Drama",
    },
    TmdbOption {
        id: 10751,
        label: "Family",
    },
    TmdbOption {
        id: 10762,
        label: "Kids",
    },
    TmdbOption {
        id: 9648,
        label: "Mystery",
    },
    TmdbOption {
        id: 10763,
        label: "News",
    },
    TmdbOption {
        id: 10764,
        label: "Reality",
    },
    TmdbOption {
        id: 10765,
        label: "Sci-Fi & Fantasy",
    },
    TmdbOption {
        id: 10766,
        label: "Soap",
    },
    TmdbOption {
        id: 10767,
        label: "Talk",
    },
    TmdbOption {
        id: 10768,
        label: "War & Politics",
    },
    TmdbOption {
        id: 37,
        label: "Western",
    },
];

/// Maps a standard TMDB genre ID to its display label without extra API calls.
/// Shared with `screenroom-media` so the genre tables only live here.
pub fn tmdb_genre_label(id: u32) -> Option<&'static str> {
    const TV_MOVIE: TmdbOption = TmdbOption {
        id: 10770,
        label: "TV Movie",
    };
    MOVIE_GENRES
        .iter()
        .chain(TV_GENRES.iter())
        .chain(std::iter::once(&TV_MOVIE))
        .find(|option| option.id == id)
        .map(|option| option.label)
}

const MIXED_GENRES: &[TmdbOption] = &[
    TmdbOption {
        id: 16,
        label: "Animation",
    },
    TmdbOption {
        id: 35,
        label: "Comedy",
    },
    TmdbOption {
        id: 80,
        label: "Crime",
    },
    TmdbOption {
        id: 99,
        label: "Documentary",
    },
    TmdbOption {
        id: 18,
        label: "Drama",
    },
    TmdbOption {
        id: 10751,
        label: "Family",
    },
    TmdbOption {
        id: 9648,
        label: "Mystery",
    },
    TmdbOption {
        id: 37,
        label: "Western",
    },
];

pub fn tmdb_genres_for_media_type(media_type: TmdbMediaType) -> &'static [TmdbOption] {
    match media_type {
        TmdbMediaType::Movie => MOVIE_GENRES,
        TmdbMediaType::Tv => TV_GENRES,
        TmdbMediaType::Mixed => MIXED_GENRES,
    }
}

pub const TMDB_WATCH_PROVIDERS: &[TmdbOption] = &[
    TmdbOption {
        id: 8,
        label: "Netflix",
    },
    TmdbOption {
        id: 9,
        label: "Prime Video",
    },
    TmdbOption {
        id: 337,
        label: "Disney+",
    },
    TmdbOption {
        id: 350,
        label: "Apple TV+",
    },
    TmdbOption {
        id: 1899,
        label: "Max",
    },
    TmdbOption {
        id: 283,
        label: "Crunchyroll",
    },
    TmdbOption {
        id: 531,
        label: "Paramount+",
    },
    TmdbOption {
        id: 538,
        label: "Plex",
    },
];

pub fn tmdb_sort_orders_for_media_type(media_type: TmdbMediaType) -> &'static [TmdbSortOrder] {
    const MOVIE_SORTS: &[TmdbSortOrder] = &[
        TmdbSortOrder::PopularityDesc,
        TmdbSortOrder::VoteAverageDesc,
        TmdbSortOrder::ReleaseDateDesc,
        TmdbSortOrder::RevenueDesc,
    ];
    const NON_MOVIE_SORTS: &[TmdbSortOrder] = &[
        TmdbSortOrder::PopularityDesc,
        TmdbSortOrder::VoteAverageDesc,
        TmdbSortOrder::ReleaseDateDesc,
    ];
    if media_type == TmdbMediaType::Movie {
        MOVIE_SORTS
    } else {
        NON_MOVIE_SORTS
    }
}

pub fn tmdb_supports_region(preset: TmdbPreset, media_type: TmdbMediaType) -> bool {
    match preset {
        TmdbPreset::Trending => false,
        TmdbPreset::Discover => true,
        TmdbPreset::Popular | TmdbPreset::TopRated | TmdbPreset::Upcoming => {
            media_type != TmdbMediaType::Tv
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SystemRow {
    Favorites,
    WatchNext,
    Watchlist,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "config", rename_all = "camelCase")]
pub enum RowSource {
    System(SystemRow),
    AppChannel(ChannelKey),
    Tmdb(TmdbRowSpec),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDefinition {
    pub id: String,
    pub title: String,
    pub enabled: bool,
    pub source: RowSource,
}

/// Default Watchlist row definition.
pub fn default_watchlist_row() -> RowDefinition {
    RowDefinition {
        id: "watchlist".into(),
        title: "Watchlist".into(),
        enabled: true,
        source: RowSource::System(SystemRow::Watchlist),
    }
}

/// Default Home row layout for clean installs: Watchlist, Android Watch Next,
/// Favorites, and TMDB Trending shelves (no hardcoded third-party channels).
pub fn default_rows() -> Vec<RowDefinition> {
    vec![
        default_watchlist_row(),
        RowDefinition {
            id: "watch-next".into(),
            title: "Continue Watching".into(),
            enabled: true,
            source: RowSource::System(SystemRow::WatchNext),
        },
        RowDefinition {
            id: "favorites".into(),
            title: "Favorites".into(),
            enabled: true,
            source: RowSource::System(SystemRow::Favorites),
        },
        RowDefinition {
            id: "trending-movies".into(),
            title: "Trending Movies".into(),
            enabled: true,
            source: RowSource::Tmdb(TmdbRowSpec::trending_movies()),
        },
        RowDefinition {
            id: "trending-tv".into(),
            title: "Trending TV".into(),
            enabled: true,
            source: RowSource::Tmdb(TmdbRowSpec::trending_tv()),
        },
    ]
}

const LEGACY_DISCOVERY: [&str; 3] = ["Trending Movies", "Recommendations", "Trending TV"];

/// Migrates legacy `hidden_rows` and `discovery_row_order` into `Vec<RowDefinition>`.
pub fn migrate_legacy_rows(
    hidden_rows: &BTreeSet<String>,
    discovery_row_order: &[String],
) -> Vec<RowDefinition> {
    let watch_enabled = !hidden_rows.contains("Continue Watching");
    let mut rows = vec![
        default_watchlist_row(),
        RowDefinition {
            id: "stremio".into(),
            title: "Continue Watching".into(),
            enabled: watch_enabled,
            source: RowSource::AppChannel(ChannelKey::by_display_name(
                "com.stremio.one",
                "Continue Watching",
            )),
        },
        RowDefinition {
            id: "watch-next".into(),
            title: "Continue Watching".into(),
            enabled: watch_enabled,
            source: RowSource::System(SystemRow::WatchNext),
        },
        RowDefinition {
            id: "favorites".into(),
            title: "Favorites".into(),
            enabled: true,
            source: RowSource::System(SystemRow::Favorites),
        },
    ];

    let mut order = Vec::new();
    for name in discovery_row_order
        .iter()
        .map(String::as_str)
        .chain(LEGACY_DISCOVERY)
    {
        if let Some(&known) = LEGACY_DISCOVERY
            .iter()
            .find(|candidate| **candidate == name)
            && !order.contains(&known)
        {
            order.push(known);
        }
    }

    for name in order {
        let enabled = !hidden_rows.contains(name);
        match name {
            "Trending Movies" => rows.push(RowDefinition {
                id: "trending-movies".into(),
                title: "Trending Movies".into(),
                enabled,
                source: RowSource::Tmdb(TmdbRowSpec::trending_movies()),
            }),
            "Recommendations" => {
                rows.push(RowDefinition {
                    id: "recommended".into(),
                    title: "Recommended".into(),
                    enabled,
                    source: RowSource::AppChannel(ChannelKey::by_display_name(
                        "org.smarttube.stable",
                        "Recommended",
                    )),
                });
            }
            "Trending TV" => rows.push(RowDefinition {
                id: "trending-tv".into(),
                title: "Trending TV".into(),
                enabled,
                source: RowSource::Tmdb(TmdbRowSpec::trending_tv()),
            }),
            _ => {}
        }
    }
    rows
}

/// Ensures a `System(SystemRow::Watchlist)` row exists above Continue Watching
/// when migrating Sprint 2 row layouts that do not yet contain it.
pub fn ensure_watchlist_row_above_continue_watching(rows: &mut Vec<RowDefinition>) -> bool {
    if has_system_row(rows, SystemRow::Watchlist) {
        return false;
    }
    let insert_at = rows
        .iter()
        .position(|row| {
            matches!(row.source, RowSource::System(SystemRow::WatchNext))
                || matches!(
                    &row.source,
                    RowSource::AppChannel(key)
                        if key.package_name == "com.stremio.one"
                            && key
                                .display_name
                                .as_deref()
                                .is_some_and(|name| name.eq_ignore_ascii_case("Continue Watching"))
                )
                || row.id == "stremio"
        })
        .unwrap_or(0);

    let mut row = default_watchlist_row();
    if rows.iter().any(|existing| existing.id == row.id) {
        row.id = next_row_id(rows, "watchlist");
    }
    rows.insert(insert_at, row);
    true
}

/// Ensures a `System(SystemRow::Favorites)` row exists in `rows`.
pub fn ensure_favorites_row(rows: &mut Vec<RowDefinition>) {
    if let Some(fav) = rows
        .iter_mut()
        .find(|row| matches!(row.source, RowSource::System(SystemRow::Favorites)))
    {
        fav.enabled = true;
        return;
    }
    rows.insert(
        0,
        RowDefinition {
            id: "favorites".into(),
            title: "Favorites".into(),
            enabled: true,
            source: RowSource::System(SystemRow::Favorites),
        },
    );
}

/// Swaps the row with `id` with its previous (`forward = false`) or next (`forward = true`) neighbor.
pub fn reorder_row(rows: &mut [RowDefinition], id: &str, forward: bool) -> bool {
    let Some(index) = rows.iter().position(|row| row.id == id) else {
        return false;
    };
    let neighbor = if forward {
        (index + 1 < rows.len()).then_some(index + 1)
    } else {
        index.checked_sub(1)
    };
    let Some(neighbor) = neighbor else {
        return false;
    };
    rows.swap(index, neighbor);
    true
}

/// Generates a deterministic unique row ID (`"{prefix}-1"`, `"{prefix}-2"`, ...) not in `rows`.
pub fn next_row_id(rows: &[RowDefinition], prefix: &str) -> String {
    let mut n = 1usize;
    loop {
        let candidate = format!("{prefix}-{n}");
        if !rows.iter().any(|row| row.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Returns whether `rows` already contains the given `SystemRow`.
pub fn has_system_row(rows: &[RowDefinition], system: SystemRow) -> bool {
    rows.iter()
        .any(|row| matches!(row.source, RowSource::System(existing) if existing == system))
}

/// Finds an existing `AppChannel` row matching `key` via `ChannelKey::matches`.
pub fn find_channel_row<'a>(
    rows: &'a [RowDefinition],
    key: &ChannelKey,
) -> Option<&'a RowDefinition> {
    rows.iter().find(|row| match &row.source {
        RowSource::AppChannel(existing) => existing.matches(key) || key.matches(existing),
        _ => false,
    })
}

/// Removes row `id` unless it is `SystemRow::Favorites`, resetting `preferred_initial_row`
/// to `DEFAULT_INITIAL_ROW` if it pointed at the removed row.
pub fn remove_row(
    rows: &mut Vec<RowDefinition>,
    preferred_initial_row: &mut Option<String>,
    id: &str,
) -> bool {
    let Some(index) = rows.iter().position(|row| row.id == id) else {
        return false;
    };
    if matches!(rows[index].source, RowSource::System(SystemRow::Favorites)) {
        return false;
    }
    rows.remove(index);
    if preferred_initial_row.as_deref() == Some(id) {
        *preferred_initial_row = Some(DEFAULT_INITIAL_ROW.to_owned());
    }
    true
}

/// Renames row `id` if `new_title` is non-empty after trimming.
pub fn rename_row(rows: &mut [RowDefinition], id: &str, new_title: &str) -> bool {
    let trimmed = new_title.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(row) = rows.iter_mut().find(|row| row.id == id) else {
        return false;
    };
    row.title = trimmed.to_owned();
    true
}

/// Resets `rows` and `preferred_initial_row` to the default layout.
pub fn reset_rows_to_default(
    rows: &mut Vec<RowDefinition>,
    preferred_initial_row: &mut Option<String>,
) {
    *rows = default_rows();
    *preferred_initial_row = Some(DEFAULT_INITIAL_ROW.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_key_canonical_id_and_matching_follow_priority() {
        let with_pid = ChannelKey::from_metadata(
            "com.example.tv",
            Some("chan_1"),
            Some("Featured"),
            Some("9"),
        );
        assert_eq!(with_pid.canonical_id(), "channel:com.example.tv:pid:chan_1");

        let by_name =
            ChannelKey::from_metadata("com.example.tv", None, Some("Featured"), Some("9"));
        assert_eq!(
            by_name.canonical_id(),
            "channel:com.example.tv:name:featured"
        );

        let by_id = ChannelKey::from_metadata("com.example.tv", None, None, Some("9"));
        assert_eq!(by_id.canonical_id(), "channel:com.example.tv:id:9");

        // Matching uses internal_provider_id first, then case-insensitive display_name, then channel_id.
        let pid_same =
            ChannelKey::from_metadata("com.example.tv", Some("chan_1"), Some("Other"), None);
        assert!(with_pid.matches(&pid_same));
        assert!(with_pid.matches(&by_name));
        assert!(!with_pid.matches(&ChannelKey::by_display_name("com.other.tv", "Featured")));
    }

    #[test]
    fn tmdb_row_spec_sanitizes_endpoint_filters() {
        let dirty = TmdbRowSpec {
            media_type: TmdbMediaType::Tv,
            preset: TmdbPreset::Trending,
            genres: vec![18, 878, 18],
            year_min: Some(2024),
            year_max: Some(2020),
            min_rating: Some(7.54),
            min_votes: Some(100),
            language: Some(" en-US ".into()),
            region: Some(" nl ".into()),
            watch_providers: vec![8, 9, 8],
            sort_order: TmdbSortOrder::RevenueDesc,
            limit: 99,
        };
        let clean = dirty.sanitized();
        assert_eq!(clean.limit, 40);
        assert_eq!(clean.language.as_deref(), Some("en-US"));
        assert_eq!(clean.region, None);
        assert!(clean.genres.is_empty());
        assert!(clean.watch_providers.is_empty());
        assert_eq!(clean.sort_order, TmdbSortOrder::PopularityDesc);

        let discover = TmdbRowSpec {
            preset: TmdbPreset::Discover,
            ..dirty
        }
        .sanitized();
        assert_eq!(discover.genres, vec![18, 878]);
        assert_eq!(discover.watch_providers, vec![8, 9]);
        assert_eq!(discover.year_min, Some(2020));
        assert_eq!(discover.year_max, Some(2024));
        assert_eq!(discover.min_rating, Some(7.5));
        assert_eq!(discover.region.as_deref(), Some("NL"));
        assert_eq!(discover.sort_order, TmdbSortOrder::PopularityDesc);
    }

    #[test]
    fn migrate_legacy_rows_preserves_visibility_and_discovery_order() {
        let hidden = BTreeSet::from(["Trending TV".to_owned(), "Continue Watching".to_owned()]);
        let order = vec!["Trending TV".to_owned(), "Recommendations".to_owned()];
        let rows = migrate_legacy_rows(&hidden, &order);
        let ids: Vec<_> = rows.iter().map(|r| (r.id.as_str(), r.enabled)).collect();
        assert_eq!(
            ids,
            [
                ("watchlist", true),
                ("stremio", false),
                ("watch-next", false),
                ("favorites", true),
                ("trending-tv", false),
                ("recommended", true),
                ("trending-movies", true),
            ]
        );
    }

    #[test]
    fn row_editor_helpers_enforce_invariants() {
        let mut rows = default_rows();
        let mut preferred = Some("trending-movies".to_owned());

        assert_eq!(next_row_id(&rows, "tmdb"), "tmdb-1");
        assert!(has_system_row(&rows, SystemRow::Watchlist));
        assert!(has_system_row(&rows, SystemRow::Favorites));
        assert!(has_system_row(&rows, SystemRow::WatchNext));

        // Favorites cannot be removed.
        assert!(!remove_row(&mut rows, &mut preferred, "favorites"));
        assert!(has_system_row(&rows, SystemRow::Favorites));

        // Removing the preferred starting row resets preferred_initial_row to DEFAULT_INITIAL_ROW.
        assert!(remove_row(&mut rows, &mut preferred, "trending-movies"));
        assert_eq!(preferred.as_deref(), Some(DEFAULT_INITIAL_ROW));
        assert!(!remove_row(&mut rows, &mut preferred, "missing"));

        // Renaming trims whitespace and rejects empty names.
        assert!(!rename_row(&mut rows, "trending-tv", "   "));
        assert!(rename_row(&mut rows, "trending-tv", "  Top Shows  "));
        assert_eq!(
            rows.iter()
                .find(|r| r.id == "trending-tv")
                .map(|r| r.title.as_str()),
            Some("Top Shows")
        );

        // Channel matching deduplicates across display_name and internal_provider_id.
        let mut with_channel = rows.clone();
        with_channel.push(RowDefinition {
            id: "channel-1".into(),
            title: "Continue Watching".into(),
            enabled: true,
            source: RowSource::AppChannel(ChannelKey::by_display_name(
                "com.stremio.one",
                "Continue Watching",
            )),
        });
        let stremio_with_pid = ChannelKey::from_metadata(
            "com.stremio.one",
            Some("continue"),
            Some("Continue Watching"),
            Some("5"),
        );
        assert!(find_channel_row(&with_channel, &stremio_with_pid).is_some());
        let other = ChannelKey::by_display_name("com.plexapp.android", "On Deck");
        assert!(find_channel_row(&with_channel, &other).is_none());

        reset_rows_to_default(&mut rows, &mut preferred);
        assert_eq!(rows, default_rows());
        assert_eq!(preferred.as_deref(), Some(DEFAULT_INITIAL_ROW));
    }

    #[test]
    fn clean_default_rows_have_no_hardcoded_app_channels_or_duplicate_titles() {
        let rows = default_rows();
        let mut titles = BTreeSet::new();
        for row in &rows {
            assert!(
                !matches!(row.source, RowSource::AppChannel(_)),
                "clean default_rows() must not hardcode AppChannel rows: {:?}",
                row.id
            );
            assert!(
                titles.insert(row.title.to_ascii_lowercase()),
                "duplicate default row title: {}",
                row.title
            );
        }
    }

    #[test]
    fn tmdb_endpoint_metadata_and_genre_pruning_match_media_types() {
        assert_eq!(
            tmdb_sort_orders_for_media_type(TmdbMediaType::Movie),
            &[
                TmdbSortOrder::PopularityDesc,
                TmdbSortOrder::VoteAverageDesc,
                TmdbSortOrder::ReleaseDateDesc,
                TmdbSortOrder::RevenueDesc,
            ]
        );
        assert_eq!(
            tmdb_sort_orders_for_media_type(TmdbMediaType::Tv),
            &[
                TmdbSortOrder::PopularityDesc,
                TmdbSortOrder::VoteAverageDesc,
                TmdbSortOrder::ReleaseDateDesc,
            ]
        );
        assert!(!tmdb_supports_region(
            TmdbPreset::Trending,
            TmdbMediaType::Movie
        ));
        assert!(!tmdb_supports_region(
            TmdbPreset::Popular,
            TmdbMediaType::Tv
        ));
        assert!(tmdb_supports_region(
            TmdbPreset::Popular,
            TmdbMediaType::Movie
        ));
        assert!(tmdb_supports_region(
            TmdbPreset::Discover,
            TmdbMediaType::Tv
        ));

        let mut spec = TmdbRowSpec {
            media_type: TmdbMediaType::Tv,
            preset: TmdbPreset::Discover,
            genres: vec![878, 18], // 878 is Movie Sci-Fi, 18 is Drama (valid on TV)
            sort_order: TmdbSortOrder::RevenueDesc,
            ..TmdbRowSpec::default()
        };
        spec.retain_valid_genres();
        assert_eq!(spec.genres, vec![18]);
        assert_eq!(spec.sort_order, TmdbSortOrder::PopularityDesc);
        assert_eq!(spec.suggested_title(), "Drama TV");

        let sci_fi_movies = TmdbRowSpec {
            media_type: TmdbMediaType::Movie,
            preset: TmdbPreset::Discover,
            genres: vec![878],
            sort_order: TmdbSortOrder::VoteAverageDesc,
            ..TmdbRowSpec::default()
        };
        assert_eq!(sci_fi_movies.suggested_title(), "Top Sci-Fi Movies");
    }

    #[test]
    fn watchlist_default_placement_and_sprint2_migration() {
        let defaults = default_rows();
        assert_eq!(defaults[0].id, "watchlist");
        assert!(matches!(
            defaults[0].source,
            RowSource::System(SystemRow::Watchlist)
        ));
        assert!(defaults[0].enabled);

        // Sprint 2 layout with Stremio + WatchNext: Watchlist is inserted above Stremio.
        let mut sprint2_rows = vec![
            RowDefinition {
                id: "favorites".into(),
                title: "Favorites".into(),
                enabled: true,
                source: RowSource::System(SystemRow::Favorites),
            },
            RowDefinition {
                id: "stremio".into(),
                title: "Continue Watching".into(),
                enabled: true,
                source: RowSource::AppChannel(ChannelKey::by_display_name(
                    "com.stremio.one",
                    "Continue Watching",
                )),
            },
            RowDefinition {
                id: "watch-next".into(),
                title: "Continue Watching".into(),
                enabled: true,
                source: RowSource::System(SystemRow::WatchNext),
            },
        ];
        assert!(ensure_watchlist_row_above_continue_watching(
            &mut sprint2_rows
        ));
        let ids: Vec<&str> = sprint2_rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["favorites", "watchlist", "stremio", "watch-next"]);

        // Idempotent when already present.
        assert!(!ensure_watchlist_row_above_continue_watching(
            &mut sprint2_rows
        ));

        // WatchNext-only layout: Watchlist is inserted right before WatchNext.
        let mut watch_next_only = vec![
            RowDefinition {
                id: "favorites".into(),
                title: "Favorites".into(),
                enabled: true,
                source: RowSource::System(SystemRow::Favorites),
            },
            RowDefinition {
                id: "watch-next".into(),
                title: "Continue Watching".into(),
                enabled: true,
                source: RowSource::System(SystemRow::WatchNext),
            },
        ];
        assert!(ensure_watchlist_row_above_continue_watching(
            &mut watch_next_only
        ));
        let ids: Vec<&str> = watch_next_only.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["favorites", "watchlist", "watch-next"]);

        // No Continue Watching rows: Watchlist is inserted at index 0.
        let mut no_continue = vec![RowDefinition {
            id: "favorites".into(),
            title: "Favorites".into(),
            enabled: true,
            source: RowSource::System(SystemRow::Favorites),
        }];
        assert!(ensure_watchlist_row_above_continue_watching(
            &mut no_continue
        ));
        let ids: Vec<&str> = no_continue.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["watchlist", "favorites"]);
    }
}
