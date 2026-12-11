use std::{
    collections::{BTreeMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream};
use reqwest::{Client, Url};
pub use screenroom_core::rows::{TmdbMediaType, TmdbPreset, TmdbRowSpec, TmdbSortOrder};
use serde::Deserialize;

use crate::{Error, client, decode, endpoint};

mod cache;
mod model;

pub use cache::{CachedRow, MatchCache, ROW_CACHE_TTL, ROW_STALE_TTL, RowCache, row_cache_key};
use cache::{DIGITAL_OFFER_CACHE, DIGITAL_OFFER_CAP, normalize};
use model::valid_image;
use model::valid_imdb;
pub use model::{Details, Entry, Kind, Query, watchlist_hero_artwork, watchlist_tile_artwork};

#[derive(Clone)]
pub struct Tmdb {
    http: Client,
    base: Url,
    token: String,
    language: String,
}

impl Tmdb {
    pub fn new(token: &str, language: &str) -> Result<Option<Self>, Error> {
        if token.trim().is_empty() {
            return Ok(None);
        }
        // The authorization header is set on each request. The transport can
        // reuse its connections across token and language changes.
        static HTTP: Mutex<Option<Client>> = Mutex::new(None);
        let mut http = HTTP
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if http.is_none() {
            *http = Some(client(Duration::from_millis(2500))?);
        }
        Ok(Some(Self {
            http: http.as_ref().expect("initialized above").clone(),
            base: Url::parse("https://api.themoviedb.org/3").expect("fixed TMDB URL"),
            token: token.trim().to_owned(),
            language: language.into(),
        }))
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        self.get_with_language(segments, query, &self.language)
            .await
    }

    async fn get_with_language<T: serde::de::DeserializeOwned>(
        &self,
        segments: &[&str],
        query: &[(&str, &str)],
        language: &str,
    ) -> Result<T, Error> {
        let mut builder = self
            .http
            .get(endpoint(&self.base, segments)?)
            .bearer_auth(&self.token)
            .header(reqwest::header::ACCEPT, "application/json");
        if !query.iter().any(|(key, _)| *key == "language") {
            builder = builder.query(&[("language", language)]);
        }
        let response = builder.query(query).send().await?;
        decode(response).await
    }

    /// Searches movies and TV shows, excluding people and duplicate media IDs.
    pub async fn search_multi(&self, query: &str, limit: usize) -> Result<Vec<Entry>, Error> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let results: Titles = self
            .get(
                &["search", "multi"],
                &[("include_adult", "false"), ("query", query)],
            )
            .await?;
        let entries = multi_search_entries(results, limit);
        // No `hydrate_card_backdrops` here: search cards render tiles without
        // a hero backdrop, so awaiting up to `limit` extra /images requests
        // would only delay first results behind network round-trips that the
        // UI never shows. Row shelves hydrate separately.
        Ok(entries)
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub async fn fetch_match(&self, query: &Query<'_>) -> Result<Option<Entry>, Error> {
        let normalized = normalize(query.title);
        if normalized.is_empty() {
            return Ok(None);
        }
        let candidates = if let (Some(kind), Some(id)) = (query.kind, query.tmdb_id) {
            match self
                .get::<Title>(&[kind.path(), &id.to_string()], &[])
                .await
            {
                Ok(item) => item.entry(kind).into_iter().collect(),
                Err(Error::Status(status)) if status == reqwest::StatusCode::NOT_FOUND => {
                    Vec::new()
                }
                Err(error) => return Err(error),
            }
        } else if let Some(imdb) = query.imdb_id.filter(|id| valid_imdb(id)) {
            let results: ExternalResults = self
                .get(&["find", imdb], &[("external_source", "imdb_id")])
                .await?;
            results
                .movie_results
                .into_iter()
                .filter_map(|title| title.entry(Kind::Movie))
                .chain(
                    results
                        .tv_results
                        .into_iter()
                        .filter_map(|title| title.entry(Kind::Tv)),
                )
                .filter(|entry| query.kind.is_none_or(|kind| entry.kind == kind))
                .collect()
        } else {
            let results: Titles = self
                .get(
                    &["search", query.kind.map_or("multi", Kind::path)],
                    &[("include_adult", "false"), ("query", query.title)],
                )
                .await?;
            matching_titles(results.results, query.kind, query.year, &normalized)
        };
        let mut entry = unique_entry(candidates);
        if let Some(matched) = entry.as_mut() {
            matched.card_backdrop_path = self.card_backdrop(matched).await;
        }
        Ok(entry)
    }

    pub async fn match_entry(
        &self,
        query: &Query<'_>,
        cache: &mut MatchCache,
        now: u64,
        allow_network: bool,
    ) -> Result<Option<Entry>, Error> {
        if let Some(cached) = cache.lookup(query, &self.language, now) {
            return Ok(cached);
        }
        if !allow_network || normalize(query.title).is_empty() {
            return Ok(None);
        }
        let entry = self.fetch_match(query).await?;
        cache.record(query, &self.language, now, entry.clone());
        Ok(entry)
    }

    pub async fn details(&self, entry: &Entry) -> Result<Details, Error> {
        let data: DetailsResponse = self
            .get(
                &[entry.kind.path(), &entry.id.to_string()],
                &[("append_to_response", "external_ids,watch/providers,videos")],
            )
            .await?;
        Ok(data.into_details(entry.kind, &self.language))
    }

    pub async fn fetch_row(&self, spec: &TmdbRowSpec) -> Result<Vec<Entry>, Error> {
        Ok(self.fetch_row_page(spec, 1).await?.entries)
    }

    /// Fetches a single page of a TMDB row; `page` numbering starts at 1.
    /// For mixed rows, movie and TV requests run concurrently on the same
    /// page number and their entries are interleaved.
    pub async fn fetch_row_page(&self, spec: &TmdbRowSpec, page: u32) -> Result<RowPage, Error> {
        let page = page.max(1);
        let sanitized = spec.sanitized();
        let limit = usize::from(sanitized.limit);
        let filter_digital = should_filter_digital_movies(&sanitized);
        let requests: Vec<ResolvedRequest> = resolve_row_requests(&sanitized, &self.language)
            .into_iter()
            .map(|mut request| {
                request.query.push(("page".to_owned(), page.to_string()));
                request
            })
            .collect();
        let (mut entries, total_pages) = if requests.len() == 1 {
            let req = &requests[0];
            let segs: Vec<&str> = req.segments.iter().map(String::as_str).collect();
            let params: Vec<(&str, &str)> = req
                .query
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let titles: Titles = self
                .get_with_language(&segs, &params, &self.language)
                .await?;
            let (mut page_entries, total_pages) = entries_from_titles(titles, req.kind);
            if req.kind == Kind::Movie && filter_digital {
                page_entries = self.filter_digital_movies(page_entries).await;
            }
            page_entries.truncate(limit);
            (page_entries, total_pages)
        } else {
            let (movie_req, tv_req) = (&requests[0], &requests[1]);
            let m_segs: Vec<&str> = movie_req.segments.iter().map(String::as_str).collect();
            let m_params: Vec<(&str, &str)> = movie_req
                .query
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let t_segs: Vec<&str> = tv_req.segments.iter().map(String::as_str).collect();
            let t_params: Vec<(&str, &str)> = tv_req
                .query
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let (movies_res, tv_res) = futures_util::future::join(
                self.get_with_language::<Titles>(&m_segs, &m_params, &self.language),
                self.get_with_language::<Titles>(&t_segs, &t_params, &self.language),
            )
            .await;
            let (mut movies, movie_pages) = entries_from_titles(movies_res?, Kind::Movie);
            if filter_digital {
                movies = self.filter_digital_movies(movies).await;
            }
            let (tv, tv_pages) = entries_from_titles(tv_res?, Kind::Tv);
            let entries = merge_mixed_entries(movies, tv, limit);
            (entries, movie_pages.max(tv_pages))
        };
        self.hydrate_card_backdrops(&mut entries).await;
        Ok(RowPage {
            page,
            total_pages,
            entries,
        })
    }

    async fn filter_digital_movies(&self, entries: Vec<Entry>) -> Vec<Entry> {
        let checks = stream::iter(entries.into_iter().map(|entry| async move {
            let now = Instant::now();
            let cached = DIGITAL_OFFER_CACHE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_at(entry.id, now);
            let available = match cached {
                Some(available) => available,
                None => match self
                    .get::<Offers>(&["movie", &entry.id.to_string(), "watch", "providers"], &[])
                    .await
                {
                    Ok(offers) => {
                        let available = offers.has_digital_offer();
                        DIGITAL_OFFER_CACHE
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .insert_at(entry.id, available, Instant::now(), DIGITAL_OFFER_CAP);
                        available
                    }
                    Err(_) => false,
                },
            };
            available.then_some(entry)
        }))
        .buffered(5)
        .collect::<Vec<_>>()
        .await;
        checks.into_iter().flatten().collect()
    }
}

fn multi_search_entries(results: Titles, limit: usize) -> Vec<Entry> {
    let mut seen = HashSet::new();
    results
        .results
        .into_iter()
        .filter_map(|title| match title.media_type.as_deref()? {
            "movie" => title.entry(Kind::Movie),
            "tv" => title.entry(Kind::Tv),
            _ => None,
        })
        .filter(|entry| seen.insert((entry.kind, entry.id)))
        .take(limit.min(100))
        .collect()
}

pub fn should_filter_digital_movies(spec: &TmdbRowSpec) -> bool {
    spec.preset != TmdbPreset::Upcoming && spec.watch_providers.is_empty()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedRequest {
    pub kind: Kind,
    pub segments: Vec<String>,
    pub query: Vec<(String, String)>,
}

/// One fetched page of a TMDB shelf row: the entries plus the row's
/// pagination metadata (the maximum across interleaved movie & TV requests).
#[derive(Clone, Debug, PartialEq)]
pub struct RowPage {
    pub page: u32,
    pub total_pages: u32,
    pub entries: Vec<Entry>,
}

impl RowPage {
    /// Whether another page can be fetched after this one.
    pub fn has_more(&self) -> bool {
        self.page < self.total_pages
    }
}

/// Converts a titles response into deduplicated entries plus the response's
/// total page count (clamped to at least 1).
fn entries_from_titles(titles: Titles, kind: Kind) -> (Vec<Entry>, u32) {
    let total_pages = titles.total_pages.max(1);
    let mut seen = HashSet::new();
    let entries = titles
        .results
        .into_iter()
        .filter_map(|title| title.entry(kind))
        .filter(|entry| seen.insert(entry.id))
        .collect();
    (entries, total_pages)
}

/// Resolves a `TmdbRowSpec` into one (Movie or Tv) or two (Mixed) validated TMDB requests.
pub fn resolve_row_requests(spec: &TmdbRowSpec, default_language: &str) -> Vec<ResolvedRequest> {
    let spec = spec.sanitized();
    let effective_language = spec
        .language
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_language)
        .to_owned();
    let watch_region = spec
        .region
        .as_deref()
        .map(str::to_owned)
        .or_else(|| {
            effective_language
                .split(['-', '_'])
                .nth(1)
                .map(str::to_ascii_uppercase)
        })
        .unwrap_or_else(|| "US".into());

    let kinds: &[Kind] = match spec.media_type {
        TmdbMediaType::Movie => &[Kind::Movie],
        TmdbMediaType::Tv => &[Kind::Tv],
        TmdbMediaType::Mixed => &[Kind::Movie, Kind::Tv],
    };

    kinds
        .iter()
        .map(|&kind| build_kind_request(&spec, kind, &effective_language, &watch_region))
        .collect()
}

fn build_kind_request(
    spec: &TmdbRowSpec,
    kind: Kind,
    language: &str,
    watch_region: &str,
) -> ResolvedRequest {
    let mut query = vec![("language".to_owned(), language.to_owned())];
    let segments: Vec<String> = match spec.preset {
        TmdbPreset::Trending => {
            vec!["trending".into(), kind.path().into(), "week".into()]
        }
        TmdbPreset::Popular => {
            if kind == Kind::Movie
                && let Some(region) = &spec.region
            {
                query.push(("region".into(), region.clone()));
            }
            vec![kind.path().into(), "popular".into()]
        }
        TmdbPreset::TopRated => {
            if kind == Kind::Movie
                && let Some(region) = &spec.region
            {
                query.push(("region".into(), region.clone()));
            }
            vec![kind.path().into(), "top_rated".into()]
        }
        TmdbPreset::Upcoming => {
            if kind == Kind::Movie {
                if let Some(region) = &spec.region {
                    query.push(("region".into(), region.clone()));
                }
                vec!["movie".into(), "upcoming".into()]
            } else {
                vec!["tv".into(), "on_the_air".into()]
            }
        }
        TmdbPreset::Discover => {
            query.push(("include_adult".into(), "false".into()));
            let sort_by = match (kind, spec.sort_order) {
                (_, TmdbSortOrder::PopularityDesc) => "popularity.desc",
                (_, TmdbSortOrder::VoteAverageDesc) => "vote_average.desc",
                (Kind::Movie, TmdbSortOrder::ReleaseDateDesc) => "primary_release_date.desc",
                (Kind::Tv, TmdbSortOrder::ReleaseDateDesc) => "first_air_date.desc",
                (Kind::Movie, TmdbSortOrder::RevenueDesc) => "revenue.desc",
                (Kind::Tv, TmdbSortOrder::RevenueDesc) => "popularity.desc",
            };
            query.push(("sort_by".into(), sort_by.into()));

            if !spec.genres.is_empty() {
                let joined = spec
                    .genres
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                query.push(("with_genres".into(), joined));
            }
            let date_prefix = if kind == Kind::Movie {
                "primary_release_date"
            } else {
                "first_air_date"
            };
            if let Some(year_min) = spec.year_min {
                query.push((format!("{date_prefix}.gte"), format!("{year_min}-01-01")));
            }
            if let Some(year_max) = spec.year_max {
                query.push((format!("{date_prefix}.lte"), format!("{year_max}-12-31")));
            }
            if let Some(min_rating) = spec.min_rating {
                query.push(("vote_average.gte".into(), format!("{min_rating:.1}")));
            }
            if let Some(min_votes) = spec.min_votes {
                query.push(("vote_count.gte".into(), min_votes.to_string()));
            }
            if kind == Kind::Movie
                && let Some(region) = &spec.region
            {
                query.push(("region".into(), region.clone()));
            }
            if !spec.watch_providers.is_empty() {
                let joined = spec
                    .watch_providers
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join("|");
                query.push(("with_watch_providers".into(), joined));
                query.push(("watch_region".into(), watch_region.to_owned()));
            }
            vec!["discover".into(), kind.path().into()]
        }
    };
    ResolvedRequest {
        kind,
        segments,
        query,
    }
}

/// Deterministically interleaves Movie and TV entries while deduplicating by `(kind, id)`.
pub fn merge_mixed_entries(movies: Vec<Entry>, tv: Vec<Entry>, limit: usize) -> Vec<Entry> {
    let mut merged = Vec::with_capacity(limit);
    let mut seen = HashSet::new();
    let mut m_iter = movies.into_iter();
    let mut t_iter = tv.into_iter();

    while merged.len() < limit {
        let mut progressed = false;
        if let Some(m) = m_iter.next() {
            progressed = true;
            if seen.insert((m.kind, m.id)) {
                merged.push(m);
                if merged.len() >= limit {
                    break;
                }
            }
        }
        if let Some(t) = t_iter.next() {
            progressed = true;
            if seen.insert((t.kind, t.id)) {
                merged.push(t);
            }
        }
        if !progressed {
            break;
        }
    }
    merged
}

/// Returns a stable 128-bit FNV-1a hex key for a canonicalized `TmdbRowSpec` + language.
#[derive(Deserialize)]
struct Offers {
    results: BTreeMap<String, Market>,
}

impl Offers {
    fn has_digital_offer(&self) -> bool {
        self.results.values().any(|market| {
            [
                &market.flatrate,
                &market.free,
                &market.ads,
                &market.rent,
                &market.buy,
            ]
            .into_iter()
            .flatten()
            .any(|offers| !offers.is_empty())
        })
    }
}

#[derive(Deserialize)]
struct Market {
    flatrate: Option<Vec<serde_json::Value>>,
    free: Option<Vec<serde_json::Value>>,
    ads: Option<Vec<serde_json::Value>>,
    rent: Option<Vec<serde_json::Value>>,
    buy: Option<Vec<serde_json::Value>>,
}

#[derive(Deserialize)]
struct Titles {
    results: Vec<Title>,
    #[serde(default = "default_total_pages")]
    total_pages: u32,
}

fn default_total_pages() -> u32 {
    1
}

#[derive(Deserialize)]
struct ExternalResults {
    #[serde(default)]
    movie_results: Vec<Title>,
    #[serde(default)]
    tv_results: Vec<Title>,
}

#[derive(Deserialize)]
struct Title {
    id: u64,
    #[serde(default)]
    adult: bool,
    media_type: Option<String>,
    title: Option<String>,
    name: Option<String>,
    original_title: Option<String>,
    original_name: Option<String>,
    release_date: Option<String>,
    first_air_date: Option<String>,
    overview: Option<String>,
    backdrop_path: Option<String>,
    poster_path: Option<String>,
    vote_average: Option<f64>,
    vote_count: Option<u64>,
    #[serde(default)]
    genre_ids: Vec<u32>,
    #[serde(default)]
    genres: Vec<Genre>,
}

impl Title {
    fn year(&self, kind: Kind) -> Option<u16> {
        match kind {
            Kind::Movie => self.release_date.as_deref(),
            Kind::Tv => self.first_air_date.as_deref(),
        }?
        .get(..4)?
        .parse()
        .ok()
    }

    fn entry(self, kind: Kind) -> Option<Entry> {
        if self.id == 0 || self.adult {
            return None;
        }
        let year = self.year(kind);
        let title = match kind {
            Kind::Movie => self.title,
            Kind::Tv => self.name,
        }
        .filter(|name| !name.trim().is_empty())?;
        let genres = if !self.genres.is_empty() {
            self.genres
                .into_iter()
                .map(|genre| genre.name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .take(3)
                .collect()
        } else {
            self.genre_ids
                .into_iter()
                .filter_map(tmdb_genre_name)
                .map(str::to_owned)
                .take(3)
                .collect()
        };
        Some(Entry {
            kind,
            id: self.id,
            title,
            year,
            overview: self.overview.filter(|text| !text.trim().is_empty()),
            backdrop_path: self.backdrop_path.filter(|path| valid_image(path)),
            card_backdrop_path: None,
            poster_path: self.poster_path.filter(|path| valid_image(path)),
            rating: self
                .vote_average
                .filter(|rating| (0.0..=10.0).contains(rating) && self.vote_count.unwrap_or(0) > 0),
            genres,
        })
    }
}

/// Maps standard TMDB movie & TV genre IDs to display labels without extra API
/// calls; the tables live in `screenroom-core::rows`.
pub fn tmdb_genre_name(id: u32) -> Option<&'static str> {
    screenroom_core::rows::tmdb_genre_label(id)
}

fn matching_titles(
    titles: Vec<Title>,
    kind: Option<Kind>,
    year: Option<u16>,
    needle: &str,
) -> Vec<Entry> {
    titles
        .into_iter()
        .filter_map(|title| {
            let kind = kind.or(match title.media_type.as_deref() {
                Some("movie") => Some(Kind::Movie),
                Some("tv") => Some(Kind::Tv),
                _ => None,
            })?;
            let names = match kind {
                Kind::Movie => [&title.title, &title.original_title],
                Kind::Tv => [&title.name, &title.original_name],
            };
            let same_title = names
                .into_iter()
                .flatten()
                .any(|name| normalize(name) == needle);
            if same_title && year.is_none_or(|year| title.year(kind) == Some(year)) {
                title.entry(kind)
            } else {
                None
            }
        })
        .collect()
}

fn unique_entry(entries: Vec<Entry>) -> Option<Entry> {
    let mut ids = HashSet::new();
    let mut entries = entries
        .into_iter()
        .filter(|entry| ids.insert((entry.kind, entry.id)));
    let first = entries.next()?;
    entries.next().is_none().then_some(first)
}

#[derive(Deserialize)]
struct ImagesResponse {
    #[serde(default)]
    backdrops: Vec<BackdropImage>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct BackdropImage {
    file_path: String,
    iso_639_1: Option<String>,
    #[serde(default)]
    vote_average: f64,
    #[serde(default)]
    vote_count: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
}

fn select_card_backdrop(
    backdrops: &[BackdropImage],
    hero_path: Option<&str>,
    language: &str,
) -> Option<String> {
    let lang2 = language.split('-').next().unwrap_or(language);
    backdrops
        .iter()
        .filter(|image| {
            valid_image(&image.file_path)
                && Some(image.file_path.as_str()) != hero_path
                && (image.height == 0 || image.width >= image.height)
        })
        .max_by_key(|image| {
            let tier = match image.iso_639_1.as_deref() {
                Some(code) if code == lang2 => 2u8,
                Some("en") => 1u8,
                _ => 0u8,
            };
            (tier, (image.vote_average * 100.0) as i64, image.vote_count)
        })
        .map(|image| image.file_path.clone())
}

impl Tmdb {
    async fn card_backdrop_for(
        &self,
        kind: Kind,
        id: u64,
        backdrop_path: Option<&str>,
    ) -> Option<String> {
        let lang2 = self.language.split('-').next().unwrap_or(&self.language);
        let include = format!("{lang2},en,null");
        let images: ImagesResponse = self
            .get(
                &[kind.path(), &id.to_string(), "images"],
                &[("include_image_language", &include)],
            )
            .await
            .ok()?;
        select_card_backdrop(&images.backdrops, backdrop_path, &self.language)
    }

    async fn card_backdrop(&self, entry: &Entry) -> Option<String> {
        self.card_backdrop_for(entry.kind, entry.id, entry.backdrop_path.as_deref())
            .await
    }

    async fn hydrate_card_backdrops(&self, entries: &mut [Entry]) {
        let targets: Vec<_> = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (index, entry.kind, entry.id, entry.backdrop_path.clone()))
            .collect();
        let results = stream::iter(targets.into_iter().map(
            |(index, kind, id, backdrop_path)| async move {
                (
                    index,
                    self.card_backdrop_for(kind, id, backdrop_path.as_deref())
                        .await,
                )
            },
        ))
        .buffer_unordered(5)
        .collect::<Vec<_>>()
        .await;
        for (index, path) in results {
            entries[index].card_backdrop_path = path;
        }
    }
}

#[derive(Deserialize)]
struct DetailsResponse {
    runtime: Option<u16>,
    episode_run_time: Option<Vec<u16>>,
    last_episode_to_air: Option<LastEpisode>,
    number_of_seasons: Option<u16>,
    tagline: Option<String>,
    genres: Option<Vec<Genre>>,
    external_ids: Option<ExternalIds>,
    imdb_id: Option<String>,
    #[serde(rename = "watch/providers")]
    watch_providers: Option<WatchProvidersResponse>,
    videos: Option<VideoResults>,
}

#[derive(Deserialize)]
struct VideoResults {
    #[serde(default)]
    results: Vec<Video>,
}

#[derive(Deserialize)]
struct Video {
    key: String,
    site: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    official: bool,
}

impl VideoResults {
    fn best_youtube_trailer(self) -> Option<String> {
        self.results
            .into_iter()
            .filter(|video| {
                video.site.eq_ignore_ascii_case("YouTube")
                    && video.kind.eq_ignore_ascii_case("Trailer")
                    && screenroom_core::details::is_valid_youtube_key(&video.key)
            })
            .max_by_key(|video| video.official)
            .map(|video| video.key)
    }
}

#[derive(Deserialize)]
struct WatchProvidersResponse {
    #[serde(default)]
    results: BTreeMap<String, WatchProviderMarket>,
}

#[derive(Deserialize)]
struct WatchProviderMarket {
    #[serde(default)]
    flatrate: Vec<WatchProviderEntry>,
    #[serde(default)]
    free: Vec<WatchProviderEntry>,
    #[serde(default)]
    ads: Vec<WatchProviderEntry>,
}

#[derive(Deserialize)]
struct WatchProviderEntry {
    provider_name: Option<String>,
}

#[derive(Deserialize)]
struct LastEpisode {
    runtime: Option<u16>,
}

#[derive(Deserialize)]
struct Genre {
    name: String,
}

#[derive(Deserialize)]
struct ExternalIds {
    imdb_id: Option<String>,
}

impl DetailsResponse {
    fn into_details(self, kind: Kind, language: &str) -> Details {
        let runtime = match kind {
            Kind::Movie => self.runtime.filter(|minutes| *minutes > 0),
            Kind::Tv => self
                .episode_run_time
                .into_iter()
                .flatten()
                .find(|minutes| *minutes > 0),
        };
        let fallback = if kind == Kind::Tv && runtime.is_none() {
            self.last_episode_to_air
                .and_then(|episode| episode.runtime)
                .filter(|minutes| *minutes > 0)
        } else {
            None
        };
        let region = language
            .split(['-', '_'])
            .nth(1)
            .map(str::to_ascii_uppercase);
        let mut watch_providers = Vec::new();
        if let Some(wp) = self.watch_providers {
            let market = region
                .as_deref()
                .and_then(|code| wp.results.get(code))
                .or_else(|| wp.results.get("US"))
                .or_else(|| wp.results.values().next());
            if let Some(market) = market {
                for entry in market
                    .flatrate
                    .iter()
                    .chain(market.free.iter())
                    .chain(market.ads.iter())
                {
                    if let Some(name) = entry
                        .provider_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        && !watch_providers.iter().any(|existing| existing == name)
                    {
                        watch_providers.push(name.to_owned());
                    }
                }
            }
        }
        Details {
            runtime_minutes: runtime.or(fallback),
            last_episode_runtime: fallback.is_some(),
            seasons: (kind == Kind::Tv)
                .then_some(self.number_of_seasons)
                .flatten()
                .filter(|&n| n > 0),
            tagline: self
                .tagline
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            genres: self
                .genres
                .into_iter()
                .flatten()
                .map(|genre| genre.name)
                .filter(|name| !name.trim().is_empty())
                .collect(),
            imdb_id: [self.external_ids.and_then(|ids| ids.imdb_id), self.imdb_id]
                .into_iter()
                .flatten()
                .find(|id| valid_imdb(id)),
            watch_providers,
            trailer_key: self.videos.and_then(VideoResults::best_youtube_trailer),
        }
    }
}

#[cfg(test)]
mod trailer_tests {
    use super::*;

    #[test]
    fn details_choose_an_official_youtube_trailer_and_ignore_invalid_videos() {
        let videos: VideoResults = serde_json::from_value(serde_json::json!({
            "results": [
                {"key": "bad/key", "site": "YouTube", "type": "Trailer", "official": true},
                {"key": "abcdefghijk", "site": "Vimeo", "type": "Trailer", "official": true},
                {"key": "teaser123456", "site": "YouTube", "type": "Teaser", "official": true},
                {"key": "unoffic12345", "site": "YouTube", "type": "Trailer", "official": false},
                {"key": "official123", "site": "YouTube", "type": "Trailer", "official": true}
            ]
        }))
        .unwrap();

        assert_eq!(
            videos.best_youtube_trailer().as_deref(),
            Some("official123")
        );
    }

    #[test]
    fn details_without_a_valid_youtube_trailer_keep_trailer_empty() {
        let videos: VideoResults = serde_json::from_value(serde_json::json!({
            "results": [
                {"key": "abcdefghijk", "site": "Vimeo", "type": "Trailer", "official": true},
                {"key": "short", "site": "YouTube", "type": "Trailer", "official": true}
            ]
        }))
        .unwrap();

        assert_eq!(videos.best_youtube_trailer(), None);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::cache::{
        DIGITAL_OFFER_TTL, DigitalOfferCache, MATCH_TTL, MISS_TTL, MatchRecord, normalize,
    };
    use super::*;

    #[test]
    fn multi_search_filters_people_deduplicates_and_limits_results() {
        let results: Titles = serde_json::from_value(serde_json::json!({"results": [
            {"id": 12, "media_type": "person", "name": "A Person"},
            {"id": 7, "media_type": "movie", "title": "Film", "release_date": "2020-01-01", "poster_path": "/poster.jpg", "backdrop_path": "/backdrop.jpg"},
            {"id": 7, "media_type": "movie", "title": "Duplicate", "release_date": "2020-01-01"},
            {"id": 7, "media_type": "tv", "name": "Series", "first_air_date": "2021-01-01"},
            {"id": 8, "media_type": "movie", "title": "Beyond limit"}
        ]})).unwrap();
        let entries = multi_search_entries(results, 2);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].kind, Kind::Movie);
        assert_eq!(entries[0].id, 7);
        assert_eq!(entries[0].poster_path.as_deref(), Some("/poster.jpg"));
        assert_eq!(entries[0].backdrop_path.as_deref(), Some("/backdrop.jpg"));
        assert_eq!(entries[1].kind, Kind::Tv);
    }

    #[test]
    fn exact_original_titles_need_a_year_when_remakes_collide() {
        let response = r#"{"results":[
            {"id":1,"media_type":"movie","title":"Le film","original_title":"Café Express","release_date":"1992-09-02"},
            {"id":2,"media_type":"movie","title":"Café Express","release_date":"2025-03-04"},
            {"id":3,"media_type":"person","name":"Café Express"}
        ]}"#;
        let needle = normalize("CAFE\u{301}–Express");
        let titles = || serde_json::from_str::<Titles>(response).unwrap().results;
        assert!(unique_entry(matching_titles(titles(), None, None, &needle)).is_none());
        let entry = unique_entry(matching_titles(titles(), None, Some(1992), &needle)).unwrap();
        assert_eq!(entry.id, 1);
    }

    fn sample_entry(id: u64, year: u16) -> Entry {
        Entry {
            kind: Kind::Movie,
            id,
            title: "Example Movie".into(),
            overview: Some("An example.".into()),
            backdrop_path: Some("/example.jpg".into()),
            card_backdrop_path: None,
            poster_path: None,
            rating: Some(7.5),
            year: Some(year),
            genres: vec!["Drama".into()],
        }
    }

    #[test]
    fn maps_tmdb_genre_ids_and_deserializes_legacy_cached_entries() {
        let response = r#"{"results":[
            {"id":42,"media_type":"movie","title":"Dune","release_date":"2021-10-22","genre_ids":[878,12,18,28]}
        ]}"#;
        let titles = serde_json::from_str::<Titles>(response).unwrap().results;
        let entry = titles
            .into_iter()
            .next()
            .unwrap()
            .entry(Kind::Movie)
            .unwrap();
        assert_eq!(entry.genres, vec!["Sci-Fi", "Adventure", "Drama"]);

        // Legacy cached entries without a `genres` field must still deserialize.
        let legacy = r#"{"kind":"movie","id":7,"title":"Old Cache","overview":null,"backdrop_path":null,"poster_path":null,"rating":8.1,"year":2020}"#;
        let parsed: Entry = serde_json::from_str(legacy).unwrap();
        assert!(parsed.genres.is_empty());
    }

    fn match_key(query: &Query<'_>, language: &str) -> String {
        serde_json::json!([
            normalize(query.title),
            query.kind,
            query.year,
            query.tmdb_id,
            query.imdb_id,
            language
        ])
        .to_string()
    }

    /// Polls a future that must resolve without awaiting I/O, so the cache
    /// tests stay free of a runtime.
    fn cached<F: std::future::Future>(future: F) -> F::Output {
        let waker = futures_util::task::noop_waker();
        let mut context = std::task::Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        for _ in 0..16 {
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
        panic!("cache lookups must not await a request");
    }

    #[test]
    fn match_cache_serves_hits_and_expires_on_the_reference_lifetimes() {
        let tmdb = Tmdb::new("token", "en-US").unwrap().unwrap();
        let now = 1_800_000_000;
        let query = Query {
            title: "Example Movie",
            kind: Some(Kind::Movie),
            year: Some(2024),
            tmdb_id: None,
            imdb_id: None,
        };
        let entry = sample_entry(7, 2024);
        let key = match_key(&query, "en-US");

        let mut cache = MatchCache::default();
        cache.records.insert(
            key.clone(),
            MatchRecord {
                until: now + MATCH_TTL,
                entry: Some(entry.clone()),
            },
        );
        // A fresh hit is served without a request.
        assert_eq!(cache.cached_entry(&query, "en-US", now), Some(&entry));
        assert_eq!(cache.cached_entry(&query, "fr-FR", now), None);
        assert_eq!(
            cached(tmdb.match_entry(&query, &mut cache, now, false)).unwrap(),
            Some(entry.clone())
        );

        // A match is cached for 30 days, a miss for 6 hours.
        assert_eq!(MATCH_TTL, 30 * 24 * 60 * 60);
        assert_eq!(MISS_TTL, 6 * 60 * 60);

        cache.records.insert(
            key.clone(),
            MatchRecord {
                until: now,
                entry: Some(entry),
            },
        );
        assert_eq!(cache.cached_entry(&query, "en-US", now), None);
        assert_eq!(
            cached(tmdb.match_entry(&query, &mut cache, now, false)).unwrap(),
            None
        );

        cache.records.insert(
            key,
            MatchRecord {
                until: now + MISS_TTL,
                entry: None,
            },
        );
        assert_eq!(
            cached(tmdb.match_entry(&query, &mut cache, now, false)).unwrap(),
            None
        );
    }

    #[test]
    fn movie_availability_requires_an_actual_digital_offer() {
        let empty: Offers =
            serde_json::from_str(r#"{"results":{"NL":{"link":"https://example.test","buy":[]}}}"#)
                .unwrap();
        let digital: Offers =
            serde_json::from_str(r#"{"results":{"NL":{"ads":[{"provider_id":42}]}}}"#).unwrap();
        assert!(!empty.has_digital_offer());
        assert!(digital.has_digital_offer());
    }

    #[test]
    fn select_card_backdrop_prefers_distinct_localized_landscape_backdrop() {
        let backdrops = vec![
            BackdropImage {
                file_path: "/hero.jpg".into(),
                iso_639_1: Some("en".into()),
                vote_average: 9.0,
                vote_count: 100,
                width: 1920,
                height: 1080,
            },
            BackdropImage {
                file_path: "/textless.jpg".into(),
                iso_639_1: None,
                vote_average: 8.5,
                vote_count: 80,
                width: 1920,
                height: 1080,
            },
            BackdropImage {
                file_path: "/portrait.jpg".into(),
                iso_639_1: Some("nl".into()),
                vote_average: 9.5,
                vote_count: 50,
                width: 1000,
                height: 1500,
            },
            BackdropImage {
                file_path: "/cardEn.jpg".into(),
                iso_639_1: Some("en".into()),
                vote_average: 7.0,
                vote_count: 20,
                width: 1920,
                height: 1080,
            },
        ];
        assert_eq!(
            select_card_backdrop(&backdrops, Some("/hero.jpg"), "en-US").as_deref(),
            Some("/cardEn.jpg")
        );
        assert_eq!(
            select_card_backdrop(&backdrops[..2], Some("/hero.jpg"), "en-US").as_deref(),
            Some("/textless.jpg")
        );
    }

    #[test]
    fn resolve_row_requests_validates_endpoints_and_sanitizes_filters() {
        let trending = TmdbRowSpec {
            media_type: TmdbMediaType::Movie,
            preset: TmdbPreset::Trending,
            genres: vec![28],
            region: Some("NL".into()),
            ..TmdbRowSpec::default()
        };
        let reqs = resolve_row_requests(&trending, "en-US");
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].segments, ["trending", "movie", "week"]);
        assert_eq!(reqs[0].query, [("language".into(), "en-US".into())]);

        let discover = TmdbRowSpec {
            media_type: TmdbMediaType::Mixed,
            preset: TmdbPreset::Discover,
            genres: vec![878, 18],
            year_min: Some(2020),
            year_max: Some(2025),
            min_rating: Some(7.2),
            min_votes: Some(50),
            watch_providers: vec![8],
            sort_order: TmdbSortOrder::RevenueDesc,
            ..TmdbRowSpec::default()
        };
        let mixed = resolve_row_requests(&discover, "en-GB");
        assert_eq!(mixed.len(), 2);
        assert_eq!(mixed[0].segments, ["discover", "movie"]);
        assert!(
            mixed[0]
                .query
                .contains(&("sort_by".into(), "revenue.desc".into()))
        );
        assert!(
            mixed[0]
                .query
                .contains(&("watch_region".into(), "GB".into()))
        );
        assert_eq!(mixed[1].segments, ["discover", "tv"]);
        // RevenueDesc is not valid for TV discover and falls back to popularity.desc.
        assert!(
            mixed[1]
                .query
                .contains(&("sort_by".into(), "popularity.desc".into()))
        );
    }

    #[test]
    fn merge_mixed_entries_interleaves_and_deduplicates() {
        let m1 = sample_entry(1, 2024);
        let m2 = sample_entry(2, 2023);
        let mut t1 = sample_entry(1, 2024);
        t1.kind = Kind::Tv;
        let mut t2 = sample_entry(3, 2022);
        t2.kind = Kind::Tv;
        let merged = merge_mixed_entries(vec![m1.clone(), m2.clone()], vec![t1.clone(), t2], 3);
        assert_eq!(merged, vec![m1, t1, m2]);
    }

    /// Builds a `Titles` JSON response with `count` unique entries whose ids
    /// start at `start_id`. Emits both `title` (movies) and `name` (series)
    /// so entries parse for either kind.
    fn titles_payload(page: u32, total_pages: u32, start_id: u64, count: usize) -> String {
        let results: Vec<String> = (start_id..start_id + count as u64)
            .map(|id| {
                format!(
                    r#"{{"id":{id},"title":"Title {id}","name":"Title {id}","release_date":"2024-01-01"}}"#
                )
            })
            .collect();
        format!(
            r#"{{"page":{page},"total_pages":{total_pages},"results":[{}]}}"#,
            results.join(",")
        )
    }

    #[test]
    fn entries_from_titles_deduplicates_and_reports_pagination() {
        // Same movie id appears twice with different metadata: keep the first.
        let payload = r#"{"page":2,"total_pages":7,"results":[
            {"id":5,"media_type":"movie","title":"First","release_date":"2020-01-01"},
            {"id":5,"media_type":"movie","title":"Second","release_date":"2021-01-01"},
            {"id":6,"media_type":"movie","title":"Third","release_date":"2022-01-01"}
        ]}"#;
        let titles: Titles = serde_json::from_str(payload).unwrap();
        let (entries, total_pages) = entries_from_titles(titles, Kind::Movie);
        assert_eq!(total_pages, 7);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "First");
        assert_eq!(entries[1].title, "Third");
    }

    #[test]
    fn mixed_media_pagination_dedups_across_pages_and_caps_total_pages() {
        // Page 1: movies 1..=3 and tv 3..=5; page 3 of a 3-page row.
        let movies: Titles = serde_json::from_str(&titles_payload(1, 3, 1, 3)).unwrap();
        let tv: Titles = serde_json::from_str(&titles_payload(2, 2, 3, 3)).unwrap();

        let (movie_entries, movie_total) = entries_from_titles(movies, Kind::Movie);
        let (tv_entries, tv_total) = entries_from_titles(tv, Kind::Tv);
        assert_eq!(movie_total, 3);
        assert_eq!(tv_total, 2);

        // Interleaved merge alternates one movie, one series, and dedups
        // by (kind, id).
        let merged = merge_mixed_entries(movie_entries, tv_entries, 6);
        assert_eq!(
            merged.iter().map(|e| (e.kind, e.id)).collect::<Vec<_>>(),
            vec![
                (Kind::Movie, 1),
                (Kind::Tv, 3),
                (Kind::Movie, 2),
                (Kind::Tv, 4),
                (Kind::Movie, 3),
                (Kind::Tv, 5),
            ]
        );

        // Row pagination metadata: 3 movie pages > 2 tv pages.
        let row_page = RowPage {
            page: 1,
            total_pages: movie_total.max(tv_total),
            entries: merged,
        };
        assert!(row_page.has_more());
        assert!(
            !RowPage {
                page: 3,
                total_pages: row_page.total_pages,
                entries: Vec::new()
            }
            .has_more()
        );
    }

    #[test]
    fn row_page_pagination_counts_missing_metadata_default_to_one_page() {
        // Legacy-shaped responses without page metadata parse with defaults.
        let payload = r#"{"results":[{"id":9,"media_type":"movie","title":"Solo"}]}"#;
        let titles: Titles = serde_json::from_str(payload).unwrap();
        assert_eq!(titles.total_pages, 1);

        let (entries, total) = entries_from_titles(titles, Kind::Movie);
        assert_eq!(total, 1);
        assert_eq!(entries.len(), 1);

        let page = RowPage {
            page: 1,
            total_pages: total,
            entries,
        };
        assert!(!page.has_more());
    }

    #[test]
    fn row_cache_reads_writes_and_prunes_orphans() {
        let dir = std::env::temp_dir().join(format!("screenroom-tmdb-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let spec = TmdbRowSpec::trending_movies();
        let key = row_cache_key(&spec, "en-US");
        let entry = sample_entry(42, 2024);
        let now = 1_800_000_000;

        RowCache::write(&dir, &key, "en-US", std::slice::from_ref(&entry), now).unwrap();
        let (entries, fresh) = RowCache::read(&dir, &key, now + 60).unwrap();
        assert!(fresh);
        assert_eq!(entries, vec![entry]);

        let (_, stale) = RowCache::read(&dir, &key, now + ROW_CACHE_TTL + 1).unwrap();
        assert!(!stale);
        assert!(RowCache::read(&dir, &key, now + ROW_STALE_TTL + 1).is_none());

        RowCache::write(&dir, "orphan_key", "en-US", &[], now).unwrap();
        let active = HashSet::from([key.clone()]);
        assert_eq!(RowCache::prune_orphans(&dir, &active).unwrap(), 1);
        assert!(dir.join(format!("{key}.json")).exists());
        assert!(!dir.join("orphan_key.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn should_filter_digital_movies_skips_upcoming_and_explicit_watch_providers() {
        assert!(should_filter_digital_movies(&TmdbRowSpec::trending_movies()));
        assert!(should_filter_digital_movies(&TmdbRowSpec {
            preset: TmdbPreset::Popular,
            ..TmdbRowSpec::default()
        }));
        assert!(should_filter_digital_movies(&TmdbRowSpec {
            preset: TmdbPreset::TopRated,
            ..TmdbRowSpec::default()
        }));
        assert!(should_filter_digital_movies(&TmdbRowSpec {
            preset: TmdbPreset::Discover,
            ..TmdbRowSpec::default()
        }));
        assert!(!should_filter_digital_movies(&TmdbRowSpec {
            preset: TmdbPreset::Upcoming,
            ..TmdbRowSpec::default()
        }));
        assert!(!should_filter_digital_movies(&TmdbRowSpec {
            preset: TmdbPreset::Discover,
            watch_providers: vec![8],
            ..TmdbRowSpec::default()
        }));
    }

    #[test]
    fn digital_offer_cache_serves_hits_expires_and_evicts() {
        let mut cache = DigitalOfferCache::default();
        let t0 = Instant::now();
        cache.insert_at(10, true, t0, 2);
        cache.insert_at(20, false, t0 + Duration::from_secs(10), 2);

        assert_eq!(cache.get_at(10, t0 + Duration::from_secs(60)), Some(true));
        assert_eq!(cache.get_at(20, t0 + Duration::from_secs(60)), Some(false));

        // Adding a 3rd entry at cap=2 evicts oldest (10).
        cache.insert_at(30, true, t0 + Duration::from_secs(20), 2);
        assert_eq!(cache.get_at(10, t0 + Duration::from_secs(60)), None);
        assert_eq!(cache.get_at(30, t0 + Duration::from_secs(60)), Some(true));

        // Expires after 6h TTL.
        assert_eq!(
            cache.get_at(30, t0 + DIGITAL_OFFER_TTL + Duration::from_secs(21)),
            None
        );
    }
}
