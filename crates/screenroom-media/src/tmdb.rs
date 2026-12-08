use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write as _,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::{StreamExt, stream};
use reqwest::{Client, Url};
pub use screenroom_core::rows::{TmdbMediaType, TmdbPreset, TmdbRowSpec, TmdbSortOrder};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{Error, client, decode, endpoint};

const MATCH_TTL: u64 = 30 * 24 * 60 * 60;
const MISS_TTL: u64 = 6 * 60 * 60;
const AVAILABLE_TTL: u64 = 6 * 60 * 60;
const UNAVAILABLE_TTL: u64 = 30 * 60;
const MOVIE_SHELF_TTL: u64 = 48 * 60 * 60;
pub const ROW_CACHE_TTL: u64 = 6 * 60 * 60;
pub const ROW_STALE_TTL: u64 = 7 * 24 * 60 * 60;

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

pub struct Query<'a> {
    pub title: &'a str,
    pub kind: Option<Kind>,
    pub year: Option<u16>,
    pub tmdb_id: Option<u64>,
    pub imdb_id: Option<&'a str>,
}

impl Query<'_> {
    fn cache_key(&self, normalized: &str, language: &str) -> String {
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
        let mut entries = multi_search_entries(results, limit);
        self.hydrate_card_backdrops(&mut entries).await;
        Ok(entries)
    }

    pub async fn match_entry(
        &self,
        query: &Query<'_>,
        cache: &mut MatchCache,
        now: u64,
        allow_network: bool,
    ) -> Result<Option<Entry>, Error> {
        let normalized = normalize(query.title);
        let key = query.cache_key(&normalized, &self.language);
        if let Some(record) = cache.records.get(&key).filter(|record| now < record.until) {
            return Ok(record.entry.clone());
        }
        if !allow_network || normalized.is_empty() {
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
        cache.revision += 1;
        cache.records.retain(|_, record| record.until > now);
        let ttl = if entry.is_some() { MATCH_TTL } else { MISS_TTL };
        cache.records.insert(
            key,
            MatchRecord {
                until: now.saturating_add(ttl),
                entry: entry.clone(),
            },
        );
        let mut keys: Vec<_> = cache
            .records
            .iter()
            .map(|(key, value)| (key.clone(), value.until))
            .collect();
        keys.sort_by_key(|(_, until)| std::cmp::Reverse(*until));
        for (key, _) in keys.into_iter().skip(256) {
            cache.records.remove(&key);
        }
        Ok(entry)
    }

    pub async fn trending(
        &self,
        kind: Kind,
        cache: &mut TrendingCache,
        now: u64,
        force: bool,
    ) -> Result<Vec<Entry>, Error> {
        let titles: Titles = self.get(&["trending", kind.path(), "week"], &[]).await?;
        let mut ids = HashSet::new();
        let mut entries = titles
            .results
            .into_iter()
            .filter_map(|title| title.entry(kind))
            .filter(|entry| ids.insert(entry.id))
            .take(20)
            .collect::<Vec<_>>();
        if kind == Kind::Tv {
            self.hydrate_card_backdrops(&mut entries).await;
            return Ok(entries);
        }
        let outcomes = &cache.outcomes;
        let ids: Vec<_> = entries.iter().map(|entry| entry.id).collect();
        let results = stream::iter(ids.into_iter().map(|id| async move {
            let cached = outcomes.get(&id).copied();
            if !force && cached.is_some_and(|result| result.fresh(now, result.refresh_ttl())) {
                return (id, cached);
            }
            let queried = self
                .get::<Offers>(&["movie", &id.to_string(), "watch", "providers"], &[])
                .await;
            let availability = queried
                .ok()
                .map(|offers| Availability {
                    available: offers.has_digital_offer(),
                    checked_at: now,
                })
                .or(cached);
            (id, availability)
        }))
        .buffer_unordered(5)
        .collect::<Vec<_>>()
        .await;
        cache.outcomes.extend(
            results
                .into_iter()
                .filter_map(|(id, result)| result.map(|result| (id, result))),
        );
        cache.language.clone_from(&self.language);
        let mut available_entries = entries
            .into_iter()
            .filter(|entry| {
                cache
                    .outcomes
                    .get(&entry.id)
                    .is_some_and(|outcome| outcome.available && outcome.fresh(now, MOVIE_SHELF_TTL))
            })
            .collect::<Vec<_>>();
        self.hydrate_card_backdrops(&mut available_entries).await;
        cache.movies = available_entries
            .into_iter()
            .filter_map(|entry| {
                let outcome = cache.outcomes.get(&entry.id)?;
                Some(CachedMovie {
                    entry,
                    checked_at: outcome.checked_at,
                })
            })
            .collect();
        let mut outcomes: Vec<_> = cache
            .outcomes
            .iter()
            .map(|(id, value)| (*id, value.checked_at))
            .collect();
        outcomes.sort_by_key(|(_, checked)| std::cmp::Reverse(*checked));
        for (id, _) in outcomes.into_iter().skip(100) {
            cache.outcomes.remove(&id);
        }
        Ok(cache.cached_movies(&self.language, now))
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
        let sanitized = spec.sanitized();
        let limit = usize::from(sanitized.limit);
        let filter_digital = should_filter_digital_movies(&sanitized);
        let requests = resolve_row_requests(&sanitized, &self.language);
        let mut entries = if requests.len() == 1 {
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
            let mut ids = HashSet::new();
            let mut page_entries: Vec<Entry> = titles
                .results
                .into_iter()
                .filter_map(|title| title.entry(req.kind))
                .filter(|entry| ids.insert(entry.id))
                .collect();
            if req.kind == Kind::Movie && filter_digital {
                page_entries = self.filter_digital_movies(page_entries).await;
            }
            page_entries.truncate(limit);
            page_entries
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
            let mut movies: Vec<Entry> = movies_res?
                .results
                .into_iter()
                .filter_map(|t| t.entry(Kind::Movie))
                .collect();
            if filter_digital {
                movies = self.filter_digital_movies(movies).await;
            }
            let tv = tv_res?
                .results
                .into_iter()
                .filter_map(|t| t.entry(Kind::Tv))
                .collect();
            merge_mixed_entries(movies, tv, limit)
        };
        self.hydrate_card_backdrops(&mut entries).await;
        Ok(entries)
    }

    async fn filter_digital_movies(&self, entries: Vec<Entry>) -> Vec<Entry> {
        let checks = stream::iter(entries.into_iter().map(|entry| async move {
            let available = self
                .get::<Offers>(&["movie", &entry.id.to_string(), "watch", "providers"], &[])
                .await
                .is_ok_and(|offers| offers.has_digital_offer());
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedRequest {
    pub kind: Kind,
    pub segments: Vec<String>,
    pub query: Vec<(String, String)>,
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
pub fn row_cache_key(spec: &TmdbRowSpec, default_language: &str) -> String {
    let clean = spec.sanitized();
    let lang = clean
        .language
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_language);
    let payload = serde_json::json!(["v2", &clean, lang]).to_string();
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in payload.as_bytes() {
        hash ^= u128::from(*byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    format!("{hash:032x}")
}

#[derive(Deserialize, Serialize)]
pub struct CachedRow {
    pub fetched_at: u64,
    pub language: String,
    pub entries: Vec<Entry>,
}

pub struct RowCache;

impl RowCache {
    pub fn read(dir: &Path, key: &str, now: u64) -> Option<(Vec<Entry>, bool)> {
        let path = dir.join(format!("{key}.json"));
        let raw = fs::read_to_string(path).ok()?;
        let cached: CachedRow = serde_json::from_str(&raw).ok()?;
        let age = now.checked_sub(cached.fetched_at)?;
        if age >= ROW_STALE_TTL {
            return None;
        }
        let is_fresh = age < ROW_CACHE_TTL;
        Some((cached.entries, is_fresh))
    }

    pub fn write(
        dir: &Path,
        key: &str,
        language: &str,
        entries: &[Entry],
        now: u64,
    ) -> std::io::Result<()> {
        static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(dir)?;
        let payload = serde_json::to_string(&CachedRow {
            fetched_at: now,
            language: language.to_owned(),
            entries: entries.to_vec(),
        })
        .map_err(std::io::Error::other)?;
        let path = dir.join(format!("{key}.json"));
        let (temp, mut file) = loop {
            let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let temp = dir.join(format!("{key}.{id}.tmp"));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(file) => break (temp, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        };
        if let Err(error) = file.write_all(payload.as_bytes()) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        drop(file);
        if let Err(error) = fs::rename(&temp, &path) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        Ok(())
    }

    pub fn prune_orphans(dir: &Path, active_keys: &HashSet<String>) -> std::io::Result<usize> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Ok(0);
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !active_keys.contains(stem) && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[derive(Default, Deserialize, Serialize)]
pub struct MatchCache {
    records: BTreeMap<String, MatchRecord>,
    #[serde(skip)]
    revision: u64,
}

impl MatchCache {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn cached_entry(&self, query: &Query<'_>, language: &str, now: u64) -> Option<&Entry> {
        self.records
            .get(&query.cache_key(&normalize(query.title), language))
            .filter(|record| now < record.until)?
            .entry
            .as_ref()
    }
}

#[derive(Deserialize, Serialize)]
struct MatchRecord {
    until: u64,
    entry: Option<Entry>,
}

#[derive(Default, Deserialize, Serialize)]
pub struct TrendingCache {
    language: String,
    outcomes: BTreeMap<u64, Availability>,
    movies: Vec<CachedMovie>,
}

impl TrendingCache {
    pub fn cached_movies(&self, language: &str, now: u64) -> Vec<Entry> {
        if self.language != language {
            return Vec::new();
        }
        self.movies
            .iter()
            .filter(|movie| {
                now.checked_sub(movie.checked_at)
                    .is_some_and(|age| age < MOVIE_SHELF_TTL)
            })
            .map(|movie| movie.entry.clone())
            .collect()
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Availability {
    available: bool,
    checked_at: u64,
}

impl Availability {
    fn fresh(self, now: u64, lifetime: u64) -> bool {
        now.checked_sub(self.checked_at)
            .is_some_and(|age| age < lifetime)
    }

    fn refresh_ttl(self) -> u64 {
        if self.available {
            AVAILABLE_TTL
        } else {
            UNAVAILABLE_TTL
        }
    }
}

#[derive(Deserialize, Serialize)]
struct CachedMovie {
    entry: Entry,
    checked_at: u64,
}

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

/// Maps standard TMDB movie & TV genre IDs to display labels without extra API calls.
pub fn tmdb_genre_name(id: u32) -> Option<&'static str> {
    Some(match id {
        12 => "Adventure",
        14 => "Fantasy",
        16 => "Animation",
        18 => "Drama",
        27 => "Horror",
        28 => "Action",
        35 => "Comedy",
        36 => "History",
        37 => "Western",
        53 => "Thriller",
        80 => "Crime",
        99 => "Documentary",
        878 => "Sci-Fi",
        9648 => "Mystery",
        10402 => "Music",
        10749 => "Romance",
        10751 => "Family",
        10752 => "War",
        10759 => "Action & Adventure",
        10762 => "Kids",
        10763 => "News",
        10764 => "Reality",
        10765 => "Sci-Fi & Fantasy",
        10766 => "Soap",
        10767 => "Talk",
        10768 => "War & Politics",
        10770 => "TV Movie",
        _ => return None,
    })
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

fn valid_imdb(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

fn valid_image(path: &str) -> bool {
    path.strip_prefix('/')
        .and_then(|path| path.rsplit_once('.'))
        .is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && stem.bytes().all(|byte| byte.is_ascii_alphanumeric())
                && matches!(extension, "jpg" | "png")
        })
}

fn normalize(title: &str) -> String {
    title
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_alphanumeric())
        .collect()
}

#[cfg(test)]
mod tests {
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
    fn trending_shelf_expires_after_two_days_and_matches_the_language() {
        let entry = sample_entry(11, 2025);
        let cache = TrendingCache {
            language: "en-US".into(),
            movies: vec![CachedMovie {
                entry: entry.clone(),
                checked_at: 1_000,
            }],
            ..TrendingCache::default()
        };
        assert_eq!(
            cache.cached_movies("en-US", 1_000 + MOVIE_SHELF_TTL - 1),
            [entry]
        );
        assert!(
            cache
                .cached_movies("en-US", 1_000 + MOVIE_SHELF_TTL)
                .is_empty()
        );
        assert!(cache.cached_movies("nl-NL", 1_100).is_empty());
        assert_eq!(MOVIE_SHELF_TTL, 48 * 60 * 60);
    }

    #[test]
    fn availability_refresh_uses_the_reference_lifetimes() {
        let available = Availability {
            available: true,
            checked_at: 1_000,
        };
        let unavailable = Availability {
            available: false,
            checked_at: 1_000,
        };
        assert_eq!(available.refresh_ttl(), AVAILABLE_TTL);
        assert_eq!(unavailable.refresh_ttl(), UNAVAILABLE_TTL);
        assert_eq!(AVAILABLE_TTL, 6 * 60 * 60);
        assert_eq!(UNAVAILABLE_TTL, 30 * 60);
        let lifetime = available.refresh_ttl();
        assert!(available.fresh(1_000 + lifetime - 1, lifetime));
        assert!(!available.fresh(1_000 + lifetime, lifetime));
        // A future timestamp is not treated as fresh.
        assert!(!unavailable.fresh(999, unavailable.refresh_ttl()));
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
}
