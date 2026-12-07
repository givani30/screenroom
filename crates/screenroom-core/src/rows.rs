use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const DEFAULT_INITIAL_ROW: &str = "favorites";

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
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SystemRow {
    Favorites,
    WatchNext,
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

/// Default Home row layout matching the classic Screenroom experience.
pub fn default_rows() -> Vec<RowDefinition> {
    vec![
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
            id: "recommended".into(),
            title: "Recommended".into(),
            enabled: true,
            source: RowSource::AppChannel(ChannelKey::by_display_name(
                "org.smarttube.stable",
                "Recommended",
            )),
        },
        RowDefinition {
            id: "recommended-beta".into(),
            title: "Recommended".into(),
            enabled: true,
            source: RowSource::AppChannel(ChannelKey::by_display_name(
                "org.smarttube.beta",
                "Recommended",
            )),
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
                rows.push(RowDefinition {
                    id: "recommended-beta".into(),
                    title: "Recommended".into(),
                    enabled,
                    source: RowSource::AppChannel(ChannelKey::by_display_name(
                        "org.smarttube.beta",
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
                ("stremio", false),
                ("watch-next", false),
                ("favorites", true),
                ("trending-tv", false),
                ("recommended", true),
                ("recommended-beta", true),
                ("trending-movies", true),
            ]
        );
    }
}
