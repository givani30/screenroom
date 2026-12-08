use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::details::is_valid_youtube_key;
use crate::tv_listings::{CatalogKind, Listing};

pub const LIBRARY_SCHEMA_VERSION: u32 = 1;

/// Canonical identifier for deduplicating Watchlist entries and hiding media
/// across TMDB rows, Search, and App Channels.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MediaKey {
    Tmdb { kind: CatalogKind, id: u64 },
    YouTube { video_id: String },
    Listing { package: String, key: String },
}

impl MediaKey {
    pub fn tmdb(kind: CatalogKind, id: u64) -> Self {
        Self::Tmdb { kind, id }
    }

    pub fn youtube(video_id: &str) -> Option<Self> {
        let trimmed = video_id.trim();
        is_valid_youtube_key(trimmed).then(|| Self::YouTube {
            video_id: trimmed.to_owned(),
        })
    }

    /// Derives a canonical `MediaKey` from a `Listing` and optional TMDB match.
    pub fn from_listing(listing: &Listing, matched_tmdb: Option<(CatalogKind, u64)>) -> Self {
        if let Some((kind, id)) = matched_tmdb {
            return Self::Tmdb { kind, id };
        }

        let youtube_id = listing
            .intent
            .as_deref()
            .and_then(extract_youtube_video_id)
            .or_else(|| {
                listing
                    .artwork
                    .as_deref()
                    .and_then(extract_youtube_video_id)
            })
            .or_else(|| {
                listing
                    .hero_artwork
                    .iter()
                    .find_map(|uri| extract_youtube_video_id(uri))
            });

        if let Some(video_id) = youtube_id {
            return Self::YouTube { video_id };
        }

        let key = listing
            .intent
            .as_deref()
            .and_then(normalize_intent_uri)
            .unwrap_or_else(|| listing.id.trim().to_owned());

        Self::Listing {
            package: listing.package.trim().to_owned(),
            key,
        }
    }
}

/// Extracts and validates an 11-character YouTube video ID from YouTube/SmartTube
/// URLs, thumbnails, `vnd.youtube:` URIs, or `#Intent;` extras.
pub fn extract_youtube_video_id(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(idx) = trimmed.find("#Intent;") {
        let (prefix, intent_tail) = trimmed.split_at(idx);
        if !prefix.is_empty()
            && !prefix.eq_ignore_ascii_case("intent:")
            && !prefix.eq_ignore_ascii_case("intent://")
            && let Some(id) = extract_youtube_from_uri_part(prefix)
        {
            return Some(id);
        }

        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("youtube") || lower.contains("youtu.be") || lower.contains("smarttube") {
            for part in intent_tail.split(';') {
                if let Some(val) = part
                    .strip_prefix("S.video_id=")
                    .or_else(|| part.strip_prefix("S.videoId="))
                {
                    let candidate = val.trim();
                    if is_valid_youtube_key(candidate) {
                        return Some(candidate.to_owned());
                    }
                }
            }
        }
        return None;
    }

    extract_youtube_from_uri_part(trimmed)
}

fn extract_youtube_from_uri_part(raw: &str) -> Option<String> {
    let no_frag = raw.split('#').next().unwrap_or(raw);

    // Handle `vnd.youtube:<id>`, `vnd.youtube://<id>`, `vnd.youtube://watch?v=<id>`.
    if let Some(rest) = strip_prefix_ignore_ascii_case(no_frag, "vnd.youtube:") {
        let rest = rest.strip_prefix("//").unwrap_or(rest);
        let (path, query) = match rest.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (rest, None),
        };
        if let Some(q) = query
            && let Some(id) = extract_query_param(q, "v").filter(|id| is_valid_youtube_key(id))
        {
            return Some(id.to_owned());
        }
        let candidate = path.trim_matches('/').split('/').next().unwrap_or("");
        if is_valid_youtube_key(candidate) {
            return Some(candidate.to_owned());
        }
        return None;
    }

    // Handle `http://`, `https://`, and `intent://` URLs.
    let (scheme, after_slashes) = no_frag.split_once("://")?;
    if !matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "intent"
    ) {
        return None;
    }

    let (authority, path_and_query) = match after_slashes.find('/') {
        Some(idx) => (&after_slashes[..idx], &after_slashes[idx..]),
        None => match after_slashes.find('?') {
            Some(idx) => (&after_slashes[..idx], &after_slashes[idx..]),
            None => (after_slashes, ""),
        },
    };
    let host = authority
        .split('@')
        .next_back()
        .unwrap_or(authority)
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    let (path, query) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_and_query, None),
    };

    if host == "youtu.be" {
        let candidate = path.trim_start_matches('/').split('/').next().unwrap_or("");
        return is_valid_youtube_key(candidate).then(|| candidate.to_owned());
    }

    if host == "i.ytimg.com" || host == "img.youtube.com" {
        let mut segments = path.trim_start_matches('/').split('/');
        if matches!(segments.next(), Some("vi" | "vi_webp"))
            && let Some(candidate) = segments.next()
            && segments.next().is_some()
            && is_valid_youtube_key(candidate)
        {
            return Some(candidate.to_owned());
        }
        return None;
    }

    let is_youtube_host = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com");
    if !is_youtube_host {
        return None;
    }

    if let Some(q) = query
        && let Some(id) = extract_query_param(q, "v").filter(|id| is_valid_youtube_key(id))
    {
        return Some(id.to_owned());
    }

    let mut segments = path.trim_start_matches('/').split('/');
    if matches!(
        segments.next(),
        Some("shorts" | "embed" | "live" | "v" | "watch")
    ) && let Some(candidate) = segments.next()
        && is_valid_youtube_key(candidate)
    {
        return Some(candidate.to_owned());
    }

    None
}

fn strip_prefix_ignore_ascii_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    input
        .get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &input[prefix.len()..])
}

fn extract_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

/// Normalizes an intent URI for deterministic `MediaKey::Listing` deduplication.
pub fn normalize_intent_uri(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(idx) = trimmed.find("#Intent;") {
        let (prefix, suffix) = trimmed.split_at(idx);
        if prefix.is_empty()
            || prefix.eq_ignore_ascii_case("intent:")
            || prefix.eq_ignore_ascii_case("intent://")
        {
            return Some(trimmed.to_owned());
        }
        let normalized_prefix = normalize_standard_uri(prefix);
        return Some(format!("{normalized_prefix}{suffix}"));
    }

    Some(normalize_standard_uri(trimmed))
}

fn normalize_standard_uri(raw: &str) -> String {
    let no_frag = raw.split('#').next().unwrap_or(raw);
    let (base, query) = match no_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (no_frag, None),
    };

    let normalized_base = if let Some(scheme_end) = base.find("://") {
        let scheme = &base[..scheme_end];
        if is_valid_scheme(scheme) {
            let after_slashes = &base[scheme_end + 3..];
            let (authority, mut path) = match after_slashes.find('/') {
                Some(idx) => (&after_slashes[..idx], &after_slashes[idx..]),
                None => (after_slashes, ""),
            };
            while path.len() > 1 && path.ends_with('/') {
                path = &path[..path.len() - 1];
            }
            format!(
                "{}://{}{}",
                scheme.to_ascii_lowercase(),
                authority.to_ascii_lowercase(),
                path
            )
        } else {
            base.to_owned()
        }
    } else if let Some((scheme, rest)) = base.split_once(':')
        && is_valid_scheme(scheme)
    {
        format!("{}:{}", scheme.to_ascii_lowercase(), rest)
    } else {
        let mut path = base;
        while path.len() > 1 && path.ends_with('/') {
            path = &path[..path.len() - 1];
        }
        path.to_owned()
    };

    let Some(query) = query else {
        return normalized_base;
    };

    let mut params: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            if pair.is_empty() {
                return false;
            }
            let key = pair.split_once('=').map_or(*pair, |(k, _)| k);
            let key_lower = key.to_ascii_lowercase();
            !(key_lower.starts_with("utm_")
                || matches!(
                    key_lower.as_str(),
                    "si" | "pp" | "feature" | "fbclid" | "gclid" | "ref"
                ))
        })
        .collect();
    params.sort_unstable();

    if params.is_empty() {
        normalized_base
    } else {
        format!("{normalized_base}?{}", params.join("&"))
    }
}

fn is_valid_scheme(scheme: &str) -> bool {
    !scheme.is_empty()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// A saved item in the user's local account-free Screenroom Watchlist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WatchlistItem {
    Tmdb {
        kind: CatalogKind,
        tmdb_id: u64,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        year: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backdrop_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_backdrop_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poster_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        overview: Option<String>,
        #[serde(default)]
        saved_at: i64,
    },
    Channel {
        key: MediaKey,
        title: String,
        publisher: String,
        package: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artwork: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hero_artwork: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default)]
        saved_at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        matched_tmdb_kind: Option<CatalogKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        matched_tmdb_id: Option<u64>,
    },
}

impl WatchlistItem {
    pub fn from_listing(
        listing: &Listing,
        saved_at: i64,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> Self {
        let (matched_tmdb_kind, matched_tmdb_id) = match matched_tmdb {
            Some((kind, id)) => (Some(kind), Some(id)),
            None => (None, None),
        };
        Self::Channel {
            key: MediaKey::from_listing(listing, None),
            title: listing.title.clone(),
            publisher: listing.publisher.clone(),
            package: listing.package.clone(),
            intent: listing.intent.clone(),
            artwork: listing.artwork.clone(),
            hero_artwork: listing.hero_artwork.clone(),
            description: listing.description.clone(),
            saved_at,
            matched_tmdb_kind,
            matched_tmdb_id,
        }
    }

    pub fn media_key(&self) -> MediaKey {
        match self {
            Self::Tmdb { kind, tmdb_id, .. } => MediaKey::tmdb(*kind, *tmdb_id),
            Self::Channel { key, .. } => key.clone(),
        }
    }

    pub fn tmdb_ref(&self) -> Option<(CatalogKind, u64)> {
        match self {
            Self::Tmdb { kind, tmdb_id, .. } => Some((*kind, *tmdb_id)),
            Self::Channel {
                matched_tmdb_kind: Some(kind),
                matched_tmdb_id: Some(id),
                ..
            } => Some((*kind, *id)),
            Self::Channel { .. } => None,
        }
    }

    pub fn matches_key(&self, target: &MediaKey) -> bool {
        self.media_key() == *target
            || self
                .tmdb_ref()
                .is_some_and(|(kind, id)| *target == MediaKey::Tmdb { kind, id })
    }

    pub fn title(&self) -> &str {
        match self {
            Self::Tmdb { title, .. } | Self::Channel { title, .. } => title,
        }
    }

    pub fn saved_at(&self) -> i64 {
        match self {
            Self::Tmdb { saved_at, .. } | Self::Channel { saved_at, .. } => *saved_at,
        }
    }

    pub fn is_available(&self, is_package_installed: impl Fn(&str) -> bool) -> bool {
        match self {
            Self::Tmdb { .. } => true,
            Self::Channel { package, .. } => is_package_installed(package),
        }
    }

    pub fn tmdb_tile_artwork(&self) -> Option<String> {
        let Self::Tmdb {
            card_backdrop_path,
            backdrop_path,
            poster_path,
            ..
        } = self
        else {
            return None;
        };
        card_backdrop_path
            .as_deref()
            .map(|path| format!("https://image.tmdb.org/t/p/w780{path}"))
            .or_else(|| {
                backdrop_path
                    .as_deref()
                    .map(|path| format!("https://image.tmdb.org/t/p/w780{path}"))
            })
            .or_else(|| {
                poster_path
                    .as_deref()
                    .map(|path| format!("https://image.tmdb.org/t/p/w342{path}"))
            })
    }

    pub fn tmdb_hero_artwork(&self) -> Option<String> {
        let Self::Tmdb {
            backdrop_path,
            card_backdrop_path,
            ..
        } = self
        else {
            return None;
        };
        backdrop_path
            .as_deref()
            .map(|path| format!("https://image.tmdb.org/t/p/w1280{path}"))
            .or_else(|| {
                card_backdrop_path
                    .as_deref()
                    .map(|path| format!("https://image.tmdb.org/t/p/w1280{path}"))
            })
    }
}

/// Persistent local Watchlist and hidden-media state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibraryState {
    pub version: u32,
    pub watchlist: Vec<WatchlistItem>,
    pub hidden_media: BTreeSet<MediaKey>,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            version: LIBRARY_SCHEMA_VERSION,
            watchlist: Vec::new(),
            hidden_media: BTreeSet::new(),
        }
    }
}

impl LibraryState {
    pub fn add_to_watchlist(&mut self, item: WatchlistItem) -> bool {
        let primary_key = item.media_key();
        let tmdb_key = item.tmdb_ref().map(|(kind, id)| MediaKey::tmdb(kind, id));

        let before_len = self.watchlist.len();
        self.watchlist.retain(|existing| {
            !existing.matches_key(&primary_key)
                && tmdb_key
                    .as_ref()
                    .is_none_or(|tmdb| !existing.matches_key(tmdb))
        });
        let newly_added = self.watchlist.len() == before_len;

        self.hidden_media.remove(&primary_key);
        if let Some(tmdb) = &tmdb_key {
            self.hidden_media.remove(tmdb);
        }

        self.watchlist.insert(0, item);
        newly_added
    }

    pub fn remove_from_watchlist(&mut self, key: &MediaKey) -> bool {
        let before_len = self.watchlist.len();
        self.watchlist.retain(|item| !item.matches_key(key));
        self.watchlist.len() != before_len
    }

    pub fn is_in_watchlist(&self, key: &MediaKey) -> bool {
        self.watchlist.iter().any(|item| item.matches_key(key))
    }

    pub fn is_listing_in_watchlist(
        &self,
        listing: &Listing,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> bool {
        let listing_key = MediaKey::from_listing(listing, None);
        if self.is_in_watchlist(&listing_key) {
            return true;
        }
        matched_tmdb.is_some_and(|(kind, id)| self.is_in_watchlist(&MediaKey::tmdb(kind, id)))
    }

    pub fn hide_media(&mut self, key: MediaKey) -> bool {
        self.remove_from_watchlist(&key);
        self.hidden_media.insert(key)
    }

    pub fn unhide_media(&mut self, key: &MediaKey) -> bool {
        self.hidden_media.remove(key)
    }

    pub fn is_media_hidden(&self, key: &MediaKey) -> bool {
        self.hidden_media.contains(key)
    }

    pub fn is_listing_media_hidden(
        &self,
        listing: &Listing,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> bool {
        let listing_key = MediaKey::from_listing(listing, None);
        if self.is_media_hidden(&listing_key) {
            return true;
        }
        matched_tmdb.is_some_and(|(kind, id)| self.is_media_hidden(&MediaKey::tmdb(kind, id)))
    }

    pub fn restore_hidden_media(&mut self) -> usize {
        let count = self.hidden_media.len();
        self.hidden_media.clear();
        count
    }

    pub fn hidden_media_count(&self) -> usize {
        self.hidden_media.len()
    }

    pub fn visible_watchlist<'a>(
        &'a self,
        is_package_installed: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a WatchlistItem> {
        self.watchlist.iter().filter(move |item| {
            if !item.is_available(&is_package_installed) {
                return false;
            }
            if self.is_media_hidden(&item.media_key()) {
                return false;
            }
            if let Some((kind, id)) = item.tmdb_ref()
                && self.is_media_hidden(&MediaKey::tmdb(kind, id))
            {
                return false;
            }
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::ChannelKey;
    use crate::tv_listings::ListingSource;

    fn sample_listing(
        id: &str,
        package: &str,
        title: &str,
        intent: Option<&str>,
        artwork: Option<&str>,
    ) -> Listing {
        Listing {
            id: id.to_owned(),
            package: package.to_owned(),
            publisher: "Publisher".to_owned(),
            source: ListingSource::Channel(ChannelKey::by_display_name(package, "Recommended")),
            channel_name: Some("Recommended".to_owned()),
            title: title.to_owned(),
            artwork: artwork.map(str::to_owned),
            description: None,
            intent: intent.map(str::to_owned),
            played: None,
            progress: None,
            hero_artwork: Vec::new(),
            catalog_kind: None,
            release_year: None,
            season: None,
            episode: None,
            episode_title: None,
            content_rating: None,
        }
    }

    #[test]
    fn youtube_video_id_extraction_covers_urls_thumbnails_and_intents() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&si=abc"),
            Some("dQw4w9WgXcQ".to_owned())
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/Way9Dexny3w?t=42"),
            Some("Way9Dexny3w".to_owned())
        );
        assert_eq!(
            extract_youtube_video_id("https://m.youtube.com/shorts/6W1d_5N2p8w"),
            Some("6W1d_5N2p8w".to_owned())
        );
        assert_eq!(
            extract_youtube_video_id("https://i.ytimg.com/vi_webp/Way9Dexny3w/maxresdefault.webp"),
            Some("Way9Dexny3w".to_owned())
        );
        assert_eq!(
            extract_youtube_video_id("vnd.youtube:Way9Dexny3w"),
            Some("Way9Dexny3w".to_owned())
        );
        assert_eq!(
            extract_youtube_video_id(
                "intent://www.youtube.com/watch?v=Way9Dexny3w#Intent;package=org.smarttube.stable;end"
            ),
            Some("Way9Dexny3w".to_owned())
        );
        assert_eq!(
            extract_youtube_video_id(
                "intent:#Intent;package=org.smarttube.stable;S.video_id=Way9Dexny3w;end"
            ),
            Some("Way9Dexny3w".to_owned())
        );

        // Non-YouTube domains must not be misclassified even if they have `?v=...`.
        assert_eq!(
            extract_youtube_video_id("https://example.com/watch?v=Way9Dexny3w"),
            None
        );
        assert_eq!(
            extract_youtube_video_id("stremio:///detail/movie/tt1234567"),
            None
        );
    }

    #[test]
    fn media_key_canonicalization_and_intent_normalization() {
        let smarttube = sample_listing(
            "tv:org.smarttube.stable:program:1",
            "org.smarttube.stable",
            "Video",
            Some("https://www.youtube.com/watch?v=Way9Dexny3w&utm_source=feed&si=xyz"),
            None,
        );
        let youtube = sample_listing(
            "tv:com.google.android.youtube.tv:program:9",
            "com.google.android.youtube.tv",
            "Video",
            Some("https://youtu.be/Way9Dexny3w"),
            None,
        );
        assert_eq!(
            MediaKey::from_listing(&smarttube, None),
            MediaKey::YouTube {
                video_id: "Way9Dexny3w".to_owned(),
            }
        );
        assert_eq!(
            MediaKey::from_listing(&smarttube, None),
            MediaKey::from_listing(&youtube, None)
        );

        let generic_a = sample_listing(
            "1",
            "com.stremio.one",
            "Dune",
            Some("HTTPS://App.Strem.io/detail/movie/tt15239678/?b=2&utm_campaign=x&a=1#frag"),
            None,
        );
        let generic_b = sample_listing(
            "2",
            "com.stremio.one",
            "Dune",
            Some("https://app.strem.io/detail/movie/tt15239678?a=1&b=2&si=99"),
            None,
        );
        assert_eq!(
            MediaKey::from_listing(&generic_a, None),
            MediaKey::Listing {
                package: "com.stremio.one".to_owned(),
                key: "https://app.strem.io/detail/movie/tt15239678?a=1&b=2".to_owned(),
            }
        );
        assert_eq!(
            MediaKey::from_listing(&generic_a, None),
            MediaKey::from_listing(&generic_b, None)
        );

        // Matched TMDB overrides channel-specific key.
        assert_eq!(
            MediaKey::from_listing(&generic_a, Some((CatalogKind::Movie, 693134))),
            MediaKey::Tmdb {
                kind: CatalogKind::Movie,
                id: 693134,
            }
        );
    }

    #[test]
    fn watchlist_dedup_hide_unhide_restore_and_uninstalled_filtering() {
        let mut state = LibraryState::default();

        let tmdb_item = WatchlistItem::Tmdb {
            kind: CatalogKind::Movie,
            tmdb_id: 693134,
            title: "Dune: Part Two".to_owned(),
            year: Some(2024),
            backdrop_path: Some("/backdrop.jpg".to_owned()),
            card_backdrop_path: None,
            poster_path: Some("/poster.jpg".to_owned()),
            overview: None,
            saved_at: 100,
        };
        assert!(state.add_to_watchlist(tmdb_item.clone()));
        assert!(!state.add_to_watchlist(tmdb_item));
        assert_eq!(state.watchlist.len(), 1);

        let channel_listing = sample_listing(
            "tv:org.smarttube.stable:program:1",
            "org.smarttube.stable",
            "Cool Video",
            Some("https://youtu.be/Way9Dexny3w"),
            None,
        );
        let channel_item = WatchlistItem::from_listing(&channel_listing, 200, None);
        assert!(state.add_to_watchlist(channel_item));
        assert_eq!(state.watchlist.len(), 2);
        // Most recently added item is first.
        assert_eq!(state.watchlist[0].title(), "Cool Video");

        // Uninstalled package is filtered out of visible_watchlist.
        let visible_titles: Vec<&str> = state
            .visible_watchlist(|pkg| pkg != "org.smarttube.stable")
            .map(WatchlistItem::title)
            .collect();
        assert_eq!(visible_titles, vec!["Dune: Part Two"]);

        // Hiding a TMDB-matched channel snapshot also removes it from Watchlist.
        let matched_listing = sample_listing(
            "tv:com.stremio.one:program:5",
            "com.stremio.one",
            "Dune: Part Two",
            Some("stremio:///detail/movie/tt15239678"),
            None,
        );
        let matched_item =
            WatchlistItem::from_listing(&matched_listing, 300, Some((CatalogKind::Movie, 693134)));
        // Replaces the TMDB entry because `matches_key` matches the TMDB ref.
        assert!(!state.add_to_watchlist(matched_item));
        assert!(
            state.is_listing_in_watchlist(&matched_listing, Some((CatalogKind::Movie, 693134)))
        );

        assert!(state.hide_media(MediaKey::tmdb(CatalogKind::Movie, 693134)));
        assert!(!state.is_in_watchlist(&MediaKey::tmdb(CatalogKind::Movie, 693134)));
        assert!(
            state.is_listing_media_hidden(&matched_listing, Some((CatalogKind::Movie, 693134)))
        );
        assert_eq!(state.hidden_media_count(), 1);

        assert!(state.unhide_media(&MediaKey::tmdb(CatalogKind::Movie, 693134)));
        assert_eq!(state.hidden_media_count(), 0);

        state.hide_media(MediaKey::youtube("Way9Dexny3w").unwrap());
        assert_eq!(state.restore_hidden_media(), 1);
        assert_eq!(state.hidden_media_count(), 0);
    }

    #[test]
    fn library_state_json_round_trip() {
        let mut state = LibraryState::default();
        state.add_to_watchlist(WatchlistItem::Tmdb {
            kind: CatalogKind::Tv,
            tmdb_id: 1396,
            title: "Breaking Bad".to_owned(),
            year: Some(2008),
            backdrop_path: Some("/bb.jpg".to_owned()),
            card_backdrop_path: None,
            poster_path: None,
            overview: Some("Chemistry".to_owned()),
            saved_at: 42,
        });
        state.hide_media(MediaKey::youtube("Way9Dexny3w").unwrap());

        let json = serde_json::to_string(&state).unwrap();
        let decoded: LibraryState = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, state);
    }
}
