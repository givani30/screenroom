use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::providers::publisher_label;
use crate::rows::ChannelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogKind {
    Movie,
    Tv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchNextType {
    Continue,
    Next,
    New,
    Watchlist,
}

impl WatchNextType {
    fn from_raw(value: Option<&str>) -> Option<Self> {
        match value {
            Some("0") => Some(Self::Continue),
            Some("1") => Some(Self::Next),
            Some("2") => Some(Self::New),
            Some("3") => Some(Self::Watchlist),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListingSource {
    WatchNext(WatchNextType),
    Channel(ChannelKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelMeta {
    pub key: ChannelKey,
    pub channel_id: String,
    pub package_name: String,
    pub publisher: String,
    pub display_name: String,
    pub internal_provider_id: Option<String>,
    pub browsable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedListings {
    pub channels: Vec<ChannelMeta>,
    pub watch_next: Vec<Listing>,
    pub channel_listings: Vec<Listing>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredChannel {
    pub meta: ChannelMeta,
    pub item_count: usize,
    pub preview_titles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderChannelGroup {
    pub package_name: String,
    pub publisher: String,
    pub channels: Vec<DiscoveredChannel>,
}

/// Groups discovered Android TV preview channels by publisher package, attaching
/// live item counts and up to 3 preview titles per channel.
pub fn group_discovered_channels<'a, F>(
    channels: &[ChannelMeta],
    listings: impl IntoIterator<Item = &'a Listing>,
    app_label: F,
) -> Vec<ProviderChannelGroup>
where
    F: Fn(&str) -> Option<&'a str>,
{
    let channel_listings: Vec<&Listing> = listings
        .into_iter()
        .filter(|listing| matches!(listing.source, ListingSource::Channel(_)))
        .collect();

    let mut groups: BTreeMap<String, ProviderChannelGroup> = BTreeMap::new();
    for meta in channels {
        let mut item_count = 0usize;
        let mut preview_titles = Vec::new();
        for listing in &channel_listings {
            let ListingSource::Channel(item_key) = &listing.source else {
                continue;
            };
            if meta.key.matches(item_key) || item_key.matches(&meta.key) {
                item_count += 1;
                if preview_titles.len() < 3 && !preview_titles.iter().any(|t| t == &listing.title) {
                    preview_titles.push(listing.title.clone());
                }
            }
        }
        if !meta.browsable && item_count == 0 {
            continue;
        }
        let publisher = app_label(&meta.package_name)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| meta.publisher.clone());
        let group =
            groups
                .entry(meta.package_name.clone())
                .or_insert_with(|| ProviderChannelGroup {
                    package_name: meta.package_name.clone(),
                    publisher,
                    channels: Vec::new(),
                });
        group.channels.push(DiscoveredChannel {
            meta: meta.clone(),
            item_count,
            preview_titles,
        });
    }

    let mut result: Vec<ProviderChannelGroup> = groups
        .into_values()
        .filter(|group| !group.channels.is_empty())
        .collect();
    for group in &mut result {
        group.channels.sort_by(|a, b| {
            b.item_count.cmp(&a.item_count).then_with(|| {
                a.meta
                    .display_name
                    .to_ascii_lowercase()
                    .cmp(&b.meta.display_name.to_ascii_lowercase())
            })
        });
    }
    result.sort_by(|a, b| {
        a.publisher
            .to_ascii_lowercase()
            .cmp(&b.publisher.to_ascii_lowercase())
            .then_with(|| a.package_name.cmp(&b.package_name))
    });
    result
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub id: String,
    pub package: String,
    pub publisher: String,
    pub source: ListingSource,
    pub channel_name: Option<String>,
    pub title: String,
    pub artwork: Option<String>,
    pub description: Option<String>,
    pub intent: Option<String>,
    pub played: Option<i64>,
    pub progress: Option<f32>,
    pub hero_artwork: Vec<String>,
    pub catalog_kind: Option<CatalogKind>,
    pub release_year: Option<u16>,
    pub season: Option<String>,
    pub episode: Option<String>,
    pub episode_title: Option<String>,
    pub content_rating: Option<String>,
}

impl Listing {
    pub fn is_watch_next(&self) -> bool {
        matches!(self.source, ListingSource::WatchNext(_))
    }

    pub fn is_youtube_like(&self) -> bool {
        matches!(
            self.package.as_str(),
            "org.smarttube.stable" | "org.smarttube.beta" | "com.google.android.youtube.tv"
        ) || self
            .artwork
            .as_deref()
            .is_some_and(|uri| youtube_id(uri).is_some())
            || self
                .hero_artwork
                .iter()
                .any(|uri| youtube_id(uri).is_some())
    }

    /// Formats season/episode metadata for Continue Watching cards and hero copy.
    pub fn episode_label(&self) -> Option<String> {
        let season = self
            .season
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            // Some providers (e.g. Prime Video specials) publish internal
            // 3-digit season codes like "202"; only show real season numbers.
            .filter(|s| s.parse::<u32>().map_or(true, |n| (1..100).contains(&n)));
        let episode = self
            .episode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let ep_title = self
            .episode_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let code = match (season, episode) {
            (Some(s), Some(e)) => Some(format!(
                "{} {}",
                format_numbered('S', s),
                format_numbered('E', e)
            )),
            (None, Some(e)) => Some(format_numbered('E', e)),
            (Some(s), None) => Some(format_numbered('S', s)),
            (None, None) => None,
        };

        match (code, ep_title) {
            (Some(code), Some(title)) => Some(format!("{code} · {title}")),
            (Some(code), None) => Some(code),
            (None, Some(title)) => Some(title.to_owned()),
            (None, None) => None,
        }
    }
}

fn format_numbered(prefix: char, value: &str) -> String {
    if let Ok(number) = value.parse::<u32>() {
        format!("{prefix}{number:02}")
    } else if value
        .chars()
        .next()
        .is_some_and(|ch| ch.eq_ignore_ascii_case(&prefix))
    {
        value.to_owned()
    } else {
        format!("{prefix}{value}")
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum BrowsableFlag {
    Bool(bool),
    Int(i64),
    Text(String),
}

impl BrowsableFlag {
    fn as_bool(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Int(n) => *n != 0,
            Self::Text(s) => !matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false"),
        }
    }
}

#[derive(Deserialize)]
pub struct RawChannel {
    #[serde(rename = "_id")]
    pub id: Option<String>,
    pub package_name: Option<String>,
    pub internal_provider_id: Option<String>,
    pub display_name: Option<String>,
    pub browsable: Option<BrowsableFlag>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum ChannelsPayload {
    LegacyMap(BTreeMap<String, String>),
    StructuredList(Vec<RawChannel>),
    StructuredMap(BTreeMap<String, RawChannel>),
}

impl Default for ChannelsPayload {
    fn default() -> Self {
        Self::LegacyMap(BTreeMap::new())
    }
}

struct ResolvedChannels {
    by_id: HashMap<String, ChannelMeta>,
    legacy_names: HashMap<String, String>,
    ordered: Vec<ChannelMeta>,
}

impl ChannelsPayload {
    fn resolve(self) -> ResolvedChannels {
        let mut by_id = HashMap::new();
        let mut legacy_names = HashMap::new();
        let mut ordered = Vec::new();

        let mut push_raw = |fallback_id: Option<String>,
                            raw: RawChannel,
                            by_id: &mut HashMap<String, ChannelMeta>,
                            ordered: &mut Vec<ChannelMeta>| {
            let Some(channel_id) = non_empty(raw.id).or_else(|| non_empty(fallback_id)) else {
                return;
            };
            let Some(package_name) = non_empty(raw.package_name) else {
                if let Some(name) = non_empty(raw.display_name) {
                    legacy_names.insert(channel_id, name);
                }
                return;
            };
            let internal_provider_id = non_empty(raw.internal_provider_id);
            let display_name = non_empty(raw.display_name).unwrap_or_else(|| "Channel".into());
            let browsable = raw.browsable.as_ref().is_none_or(BrowsableFlag::as_bool);
            let key = ChannelKey::from_metadata(
                package_name.clone(),
                internal_provider_id.as_deref(),
                Some(&display_name),
                Some(&channel_id),
            );
            let meta = ChannelMeta {
                key,
                channel_id: channel_id.clone(),
                publisher: publisher_label(&package_name),
                package_name,
                display_name,
                internal_provider_id,
                browsable,
            };
            by_id.insert(channel_id, meta.clone());
            ordered.push(meta);
        };

        match self {
            Self::LegacyMap(map) => {
                for (id, name) in map {
                    if let Some(name) = non_empty(Some(name)) {
                        legacy_names.insert(id, name);
                    }
                }
            }
            Self::StructuredList(list) => {
                for raw in list {
                    push_raw(None, raw, &mut by_id, &mut ordered);
                }
            }
            Self::StructuredMap(map) => {
                for (id, raw) in map {
                    push_raw(Some(id), raw, &mut by_id, &mut ordered);
                }
            }
        }

        ResolvedChannels {
            by_id,
            legacy_names,
            ordered,
        }
    }
}

#[derive(Deserialize)]
pub struct ListingsSnapshot {
    #[serde(default)]
    pub channels: ChannelsPayload,
    #[serde(default)]
    pub previews: Vec<Program>,
    #[serde(default)]
    pub watch_next: Vec<Program>,
}

#[derive(Deserialize)]
pub struct Program {
    #[serde(rename = "_id")]
    id: Option<String>,
    package_name: Option<String>,
    title: Option<String>,
    channel_id: Option<String>,
    last_engagement_time_utc_millis: Option<String>,
    last_playback_position_millis: Option<String>,
    duration_millis: Option<String>,
    watch_next_type: Option<String>,
    weight: Option<String>,
    poster_art_uri: Option<String>,
    thumbnail_uri: Option<String>,
    poster_art_aspect_ratio: Option<String>,
    thumbnail_aspect_ratio: Option<String>,
    short_description: Option<String>,
    intent_uri: Option<String>,
    #[serde(rename = "type")]
    program_type: Option<String>,
    release_date: Option<String>,
    season_display_number: Option<String>,
    episode_display_number: Option<String>,
    episode_title: Option<String>,
    content_rating: Option<String>,
}

impl ListingsSnapshot {
    pub fn into_parsed(self) -> ParsedListings {
        let mut resolved = self.channels.resolve();

        let mut watch_next: Vec<_> = self
            .watch_next
            .into_iter()
            .filter_map(|program| program.into_listing(true, &resolved))
            .collect();
        sort_listings(&mut watch_next);

        let mut seen_ids = HashSet::new();
        let mut watch_next_titles = HashSet::new();
        let watch_next_listings: Vec<Listing> = watch_next
            .into_iter()
            .map(|(listing, _)| listing)
            .filter(|listing| {
                seen_ids.insert(listing.id.clone())
                    && watch_next_titles
                        .insert((listing.package.clone(), normalize_title(&listing.title)))
            })
            .collect();

        let mut previews: Vec<_> = self
            .previews
            .into_iter()
            .filter_map(|program| program.into_listing(false, &resolved))
            .collect();
        sort_listings(&mut previews);

        let mut channel_listings = Vec::new();
        let mut seen_channel_titles = HashSet::new();
        for (listing, _) in previews {
            if !seen_ids.insert(listing.id.clone()) {
                continue;
            }
            let dedup_key = (listing.package.clone(), normalize_title(&listing.title));
            if watch_next_titles.contains(&dedup_key) {
                continue;
            }
            let channel_dedup_key = (
                listing.package.clone(),
                listing.channel_name.clone(),
                normalize_title(&listing.title),
            );
            if !seen_channel_titles.insert(channel_dedup_key) {
                continue;
            }
            if let ListingSource::Channel(ref key) = listing.source
                && !resolved
                    .ordered
                    .iter()
                    .any(|meta| meta.key.canonical_id() == key.canonical_id())
            {
                resolved.ordered.push(ChannelMeta {
                    key: key.clone(),
                    channel_id: key.channel_id.clone().unwrap_or_default(),
                    package_name: listing.package.clone(),
                    publisher: listing.publisher.clone(),
                    display_name: listing
                        .channel_name
                        .clone()
                        .unwrap_or_else(|| "Channel".into()),
                    internal_provider_id: key.internal_provider_id.clone(),
                    browsable: true,
                });
            }
            channel_listings.push(listing);
        }

        let mut seen_channels = HashSet::new();
        let channels = resolved
            .ordered
            .into_iter()
            .filter(|meta| seen_channels.insert(meta.key.canonical_id()))
            .collect();

        ParsedListings {
            channels,
            watch_next: watch_next_listings,
            channel_listings,
        }
    }
}

fn sort_listings(items: &mut [(Listing, i32)]) {
    items.sort_by(|(left, left_weight), (right, right_weight)| {
        right
            .played
            .cmp(&left.played)
            .then_with(|| right_weight.cmp(left_weight))
    });
}

fn normalize_title(title: &str) -> String {
    title
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl Program {
    fn into_listing(self, watch_next: bool, channels: &ResolvedChannels) -> Option<(Listing, i32)> {
        let package = non_empty(self.package_name)?;
        let publisher = publisher_label(&package);

        let mut played = self
            .last_engagement_time_utc_millis
            .as_deref()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|&t| t > 0);
        let mut progress = None;
        let mut channel_name = None;

        let (table, source) = if watch_next {
            let wn_type = WatchNextType::from_raw(self.watch_next_type.as_deref())?;
            let position = self
                .last_playback_position_millis
                .as_deref()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite());
            let duration = self
                .duration_millis
                .as_deref()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite());

            match wn_type {
                WatchNextType::Continue => {
                    let time = played?;
                    let pos = position?;
                    let dur = duration?;
                    if pos <= 0.0 || dur <= pos {
                        return None;
                    }
                    played = Some(time);
                    progress = Some(pos / dur);
                }
                WatchNextType::Next | WatchNextType::New | WatchNextType::Watchlist => {
                    if let (Some(pos), Some(dur)) = (position, duration) {
                        if dur > 0.0 && pos >= dur {
                            return None;
                        }
                        if pos > 0.0 && dur > pos {
                            progress = Some(pos / dur);
                        }
                    }
                }
            }
            ("watch_next_program", ListingSource::WatchNext(wn_type))
        } else {
            let cid = non_empty(self.channel_id)?;
            let key = if let Some(meta) = channels.by_id.get(&cid) {
                channel_name = Some(meta.display_name.clone());
                meta.key.clone()
            } else if let Some(legacy_name) = channels.legacy_names.get(&cid) {
                channel_name = Some(legacy_name.clone());
                ChannelKey::from_metadata(package.clone(), None, Some(legacy_name), Some(&cid))
            } else {
                ChannelKey::from_metadata(package.clone(), None, None, Some(&cid))
            };
            ("preview_program", ListingSource::Channel(key))
        };

        let wide_poster = self
            .poster_art_uri
            .as_ref()
            .filter(|_| self.poster_art_aspect_ratio.as_deref() == Some("0"));
        let wide_thumbnail = self
            .thumbnail_uri
            .as_ref()
            .filter(|_| self.thumbnail_aspect_ratio.as_deref() == Some("0"));
        let mut hero_artwork = Vec::new();
        for uri in [&self.thumbnail_uri, &self.poster_art_uri]
            .into_iter()
            .flatten()
        {
            if let Some(video) = youtube_id(uri) {
                for size in ["maxresdefault", "hq720"] {
                    push_unique(
                        &mut hero_artwork,
                        format!("https://i.ytimg.com/vi/{video}/{size}.jpg"),
                    );
                }
            }
        }
        let is_wide_channel = !watch_next
            && channel_name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case("Recommended"));
        let wide = if is_wide_channel {
            [wide_thumbnail, wide_poster, self.thumbnail_uri.as_ref()]
        } else {
            [wide_poster, wide_thumbnail, self.thumbnail_uri.as_ref()]
        };
        for uri in wide.into_iter().flatten() {
            push_unique(&mut hero_artwork, uri.clone());
        }
        let catalog_kind = match self.program_type.as_deref() {
            Some("0") => Some(CatalogKind::Movie),
            Some("1" | "2" | "3") => Some(CatalogKind::Tv),
            _ => None,
        };
        let release_year = if matches!(self.program_type.as_deref(), Some("0" | "1")) {
            self.release_date
                .as_deref()
                .and_then(|date| date.get(..4))
                .and_then(|year| year.parse().ok())
        } else {
            None
        };
        let id = non_empty(self.id)?;
        let title = non_empty(self.title)?;
        Some((
            Listing {
                id: format!("tv:{package}:{table}:{id}"),
                package,
                publisher,
                source,
                channel_name,
                title,
                artwork: self.poster_art_uri.or(self.thumbnail_uri),
                description: self.short_description,
                intent: self.intent_uri,
                played,
                progress,
                hero_artwork,
                catalog_kind,
                release_year,
                season: non_empty(self.season_display_number),
                episode: non_empty(self.episode_display_number),
                episode_title: non_empty(self.episode_title),
                content_rating: non_empty(self.content_rating),
            },
            self.weight
                .and_then(|weight| weight.parse().ok())
                .unwrap_or_default(),
        ))
    }
}

fn youtube_id(uri: &str) -> Option<&str> {
    let path = uri
        .strip_prefix("https://i.ytimg.com/")?
        .split(['?', '#'])
        .next()?;
    let mut parts = path.split('/');
    if !matches!(parts.next(), Some("vi" | "vi_webp")) {
        return None;
    }
    let id = parts.next()?;
    (parts.next().is_some()
        && parts.next().is_none()
        && id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
    .then_some(id)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn push_unique(items: &mut Vec<String>, item: String) {
    if !items.contains(&item) {
        items.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(
        id: &str,
        source: ListingSource,
        title: &str,
        played: Option<i64>,
        season: Option<&str>,
        episode: Option<&str>,
        episode_title: Option<&str>,
    ) -> Listing {
        Listing {
            id: id.into(),
            package: "pkg".into(),
            publisher: "Jellyfin".into(),
            source,
            channel_name: None,
            title: title.into(),
            artwork: None,
            description: None,
            intent: None,
            played,
            progress: played.map(|_| 0.4),
            hero_artwork: Vec::new(),
            catalog_kind: Some(CatalogKind::Tv),
            release_year: None,
            season: season.map(str::to_owned),
            episode: episode.map(str::to_owned),
            episode_title: episode_title.map(str::to_owned),
            content_rating: None,
        }
    }

    #[test]
    fn episode_label_formats_numbers_and_titles_cleanly() {
        let full = sample(
            "1",
            ListingSource::WatchNext(WatchNextType::Continue),
            "Show",
            Some(10),
            Some("2"),
            Some("5"),
            Some("The Heist"),
        );
        assert_eq!(full.episode_label().as_deref(), Some("S02 E05 · The Heist"));

        let code_only = sample(
            "2",
            ListingSource::WatchNext(WatchNextType::Continue),
            "Show",
            Some(10),
            Some("1"),
            Some("12"),
            None,
        );
        assert_eq!(code_only.episode_label().as_deref(), Some("S01 E12"));

        let title_only = sample(
            "3",
            ListingSource::WatchNext(WatchNextType::Continue),
            "Show",
            Some(10),
            None,
            None,
            Some("Pilot"),
        );
        assert_eq!(title_only.episode_label().as_deref(), Some("Pilot"));
    }

    #[test]
    fn parses_arbitrary_channels_and_broadened_watch_next() {
        let payload = r#"{
            "channels": [
                {"_id": "10", "package_name": "com.plexapp.android", "internal_provider_id": "plex_recent", "display_name": "Recently Added", "browsable": true},
                {"_id": "11", "package_name": "com.plexapp.android", "internal_provider_id": "plex_hidden", "display_name": "Hidden", "browsable": false}
            ],
            "previews": [
                {"_id": "100", "package_name": "com.plexapp.android", "title": "Dune", "channel_id": "10"},
                {"_id": "101", "package_name": "com.plexapp.android", "title": "Secret", "channel_id": "11"},
                {"_id": "102", "package_name": "com.plexapp.android", "title": "Next Up Show", "channel_id": "10"}
            ],
            "watch_next": [
                {"_id": "200", "package_name": "com.plexapp.android", "title": "Next Up Show", "last_engagement_time_utc_millis": "5000", "watch_next_type": "1"},
                {"_id": "201", "package_name": "com.netflix.ninja", "title": "Watchlist Film", "watch_next_type": "3"},
                {"_id": "202", "package_name": "com.netflix.ninja", "title": "Finished Film", "last_engagement_time_utc_millis": "9000", "last_playback_position_millis": "100", "duration_millis": "100", "watch_next_type": "1"}
            ]
        }"#;
        let parsed: ListingsSnapshot = serde_json::from_str(payload).unwrap();
        let result = parsed.into_parsed();
        assert_eq!(result.channels.len(), 2);
        assert!(result.channels[0].browsable);
        assert!(!result.channels[1].browsable);
        assert_eq!(
            result
                .watch_next
                .iter()
                .map(|l| l.title.as_str())
                .collect::<Vec<_>>(),
            ["Next Up Show", "Watchlist Film"]
        );
        assert_eq!(
            result
                .channel_listings
                .iter()
                .map(|l| l.title.as_str())
                .collect::<Vec<_>>(),
            ["Dune", "Secret"]
        );
        assert_eq!(result.channel_listings[0].publisher, "Plex");
    }

    #[test]
    fn group_discovered_channels_groups_counts_previews_and_sorts() {
        let plex_recent_key = ChannelKey::from_metadata(
            "com.plexapp.android",
            Some("recent"),
            Some("Recently Added"),
            Some("10"),
        );
        let plex_hidden_empty = ChannelKey::from_metadata(
            "com.plexapp.android",
            Some("hidden"),
            Some("Hidden Empty"),
            Some("11"),
        );
        let jellyfin_key = ChannelKey::from_metadata(
            "org.jellyfin.androidtv",
            Some("next"),
            Some("Next Up"),
            Some("20"),
        );
        let channels = vec![
            ChannelMeta {
                key: plex_recent_key.clone(),
                channel_id: "10".into(),
                package_name: "com.plexapp.android".into(),
                publisher: "Plex".into(),
                display_name: "Recently Added".into(),
                internal_provider_id: Some("recent".into()),
                browsable: true,
            },
            ChannelMeta {
                key: plex_hidden_empty,
                channel_id: "11".into(),
                package_name: "com.plexapp.android".into(),
                publisher: "Plex".into(),
                display_name: "Hidden Empty".into(),
                internal_provider_id: Some("hidden".into()),
                browsable: false,
            },
            ChannelMeta {
                key: jellyfin_key.clone(),
                channel_id: "20".into(),
                package_name: "org.jellyfin.androidtv".into(),
                publisher: "Jellyfin".into(),
                display_name: "Next Up".into(),
                internal_provider_id: Some("next".into()),
                browsable: true,
            },
        ];
        let listings = vec![
            sample(
                "p1",
                ListingSource::Channel(plex_recent_key.clone()),
                "Dune",
                None,
                None,
                None,
                None,
            ),
            sample(
                "p2",
                ListingSource::Channel(plex_recent_key),
                "Arrival",
                None,
                None,
                None,
                None,
            ),
            sample(
                "j1",
                ListingSource::Channel(jellyfin_key),
                "Severance",
                None,
                None,
                None,
                None,
            ),
        ];

        let groups = group_discovered_channels(&channels, &listings, |pkg| match pkg {
            "org.jellyfin.androidtv" => Some("Jellyfin TV"),
            _ => None,
        });

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].publisher, "Jellyfin TV");
        assert_eq!(groups[0].channels.len(), 1);
        assert_eq!(groups[0].channels[0].item_count, 1);
        assert_eq!(groups[0].channels[0].preview_titles, ["Severance"]);

        assert_eq!(groups[1].publisher, "Plex");
        assert_eq!(groups[1].channels.len(), 1);
        assert_eq!(groups[1].channels[0].item_count, 2);
        assert_eq!(groups[1].channels[0].preview_titles, ["Dune", "Arrival"]);
    }
}
