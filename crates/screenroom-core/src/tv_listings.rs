use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    Stremio,
    WatchNext,
    Recommended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKind {
    Movie,
    Tv,
}

#[derive(PartialEq)]
pub struct Listing {
    pub id: String,
    pub package: String,
    pub publisher: &'static str,
    pub shelf: ShelfKind,
    pub title: String,
    pub artwork: Option<String>,
    pub description: Option<String>,
    pub intent: Option<String>,
    pub played: Option<i64>,
    pub progress: Option<f32>,
    pub hero_artwork: Vec<String>,
    pub catalog_kind: Option<CatalogKind>,
    pub release_year: Option<u16>,
}

#[derive(Deserialize)]
pub struct ListingsSnapshot {
    pub channels: BTreeMap<String, String>,
    pub previews: Vec<Program>,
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
}

impl ListingsSnapshot {
    pub fn into_shelves(self) -> Vec<Listing> {
        let mut programs: Vec<_> = self
            .previews
            .into_iter()
            .filter_map(|program| program.into_listing(false, &self.channels))
            .chain(
                self.watch_next
                    .into_iter()
                    .filter_map(|program| program.into_listing(true, &self.channels)),
            )
            .collect();
        programs.sort_by(|(left, left_weight), (right, right_weight)| {
            right
                .played
                .cmp(&left.played)
                .then_with(|| right_weight.cmp(left_weight))
        });
        let mut seen = std::collections::HashSet::new();
        programs
            .into_iter()
            .map(|(listing, _)| listing)
            .filter(|listing| seen.insert(listing.id.clone()))
            .collect()
    }
}

impl Program {
    fn into_listing(
        self,
        watch_next: bool,
        channels: &BTreeMap<String, String>,
    ) -> Option<(Listing, i32)> {
        let package = self.package_name?;
        let publisher = publisher(&package)?;
        let channel = self
            .channel_id
            .as_ref()
            .and_then(|id| channels.get(id))
            .map(String::as_str);
        let mut played = None;
        let mut progress = None;
        let (table, shelf) = if watch_next {
            let time = self.last_engagement_time_utc_millis?.parse::<i64>().ok()?;
            let position = self.last_playback_position_millis?.parse::<f32>().ok()?;
            let duration = self.duration_millis?.parse::<f32>().ok()?;
            if time <= 0
                || !position.is_finite()
                || !duration.is_finite()
                || position <= 0.0
                || duration <= position
                || self.watch_next_type.as_deref() != Some("0")
            {
                return None;
            }
            played = Some(time);
            progress = Some(position / duration);
            ("watch_next_program", ShelfKind::WatchNext)
        } else {
            let channel = channel?;
            if publisher == "SmartTube" && channel.eq_ignore_ascii_case("Recommended") {
                ("preview_program", ShelfKind::Recommended)
            } else if publisher == "Stremio" && channel.eq_ignore_ascii_case("Continue Watching") {
                ("preview_program", ShelfKind::Stremio)
            } else {
                return None;
            }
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
        if publisher == "SmartTube" {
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
        }
        let wide = if shelf == ShelfKind::Recommended {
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
        let id = self.id?;
        Some((
            Listing {
                id: format!("tv:{package}:{table}:{id}"),
                package,
                publisher,
                shelf,
                title: self.title?,
                artwork: self.poster_art_uri.or(self.thumbnail_uri),
                description: self.short_description,
                intent: self.intent_uri,
                played,
                progress,
                hero_artwork,
                catalog_kind,
                release_year,
            },
            self.weight
                .and_then(|weight| weight.parse().ok())
                .unwrap_or_default(),
        ))
    }
}

fn publisher(package: &str) -> Option<&'static str> {
    Some(match package {
        "org.smarttube.stable" | "org.smarttube.beta" => "SmartTube",
        "com.netflix.ninja" => "Netflix",
        "com.amazon.amazonvideo.livingroom" => "Prime Video",
        "com.crunchyroll.crunchyroid" => "Crunchyroll",
        "com.stremio.one" => "Stremio",
        "org.jellyfin.androidtv" => "Jellyfin",
        "com.google.android.youtube.tv" => "YouTube",
        _ => return None,
    })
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

fn push_unique(items: &mut Vec<String>, item: String) {
    if !items.contains(&item) {
        items.push(item);
    }
}
