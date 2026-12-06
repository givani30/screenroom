use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{collections::HashMap, sync::LazyLock};

use gpui::{
    Context, ImageSource, ObjectFit, ScrollHandle, Task, Window, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::{
    navigation::{Focus, Route, Shelf},
    tv_listings::{CatalogKind, Listing, ShelfKind},
};
use screenroom_media::tmdb::{Details, Entry, Kind, MatchCache, Query, Tmdb, TrendingCache};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::task::AbortOnDropHandle;

use crate::{Home, MEDIA_RUNTIME, android, artwork::Request};

static MATCH_CACHE: LazyLock<Mutex<Option<MatchCache>>> = LazyLock::new(|| Mutex::new(None));

pub fn save_tmdb_token(token: &str) -> Result<(), String> {
    let mut cache = MATCH_CACHE.blocking_lock();
    android::save_tmdb_token(token)?;
    *cache = None;
    Ok(())
}

#[derive(Deserialize)]
struct Options {
    token: String,
    language: String,
}

#[derive(Default, Deserialize, Serialize)]
struct SavedTrending {
    movies: TrendingCache,
    language: String,
    shows_at: u64,
    shows: Vec<Entry>,
}

#[derive(Default)]
pub struct Catalog {
    index: HashMap<String, (bool, usize)>,
    movies: Vec<Entry>,
    shows: Vec<Entry>,
    refreshed: Option<Instant>,
    refresh: Option<Task<()>>,
    pub refresh_message: Option<&'static str>,
    details_task: Option<Task<()>>,
    details: Option<Details>,
    details_entry: Option<Entry>,
    pub play_focused: bool,
    details_scroll: ScrollHandle,
    match_target: Option<MatchTarget>,
    artwork_matches: HashMap<String, Entry>,
    cached_matches_loaded: bool,
    cached_matches_task: Option<Task<()>>,
    match_task: Option<Task<()>>,
}

fn entry_id(entry: &Entry) -> String {
    format!("tmdb:{}:{}", entry.kind.path(), entry.id)
}

impl Catalog {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn invalidate(&mut self) {
        self.refreshed = None;
    }
    pub fn matched_artwork(&self, id: &str) -> Option<&Entry> {
        self.artwork_matches.get(id)
    }

    pub fn awaiting_hero_match(&self, listing: &Listing) -> bool {
        listing.shelf != ShelfKind::Recommended
            && !self.artwork_matches.contains_key(&listing.id)
            && (!self.cached_matches_loaded || self.match_task.is_some())
    }

    pub fn invalidate_artwork_matches(&mut self) {
        self.artwork_matches.clear();
        self.cached_matches_loaded = false;
        self.cached_matches_task = None;
        self.match_target = None;
        self.match_task = None;
    }

    pub fn shelves(&self) -> impl Iterator<Item = Shelf> + '_ {
        [
            ("trending-movies", &self.movies),
            ("trending-tv", &self.shows),
        ]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(id, entries)| Shelf {
            id: id.into(),
            items: entries.iter().map(entry_id).collect(),
            visible: true,
            show_empty_target: false,
        })
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        let &(movie, index) = self.index.get(id)?;
        if movie {
            self.movies.get(index)
        } else {
            self.shows.get(index)
        }
    }

    fn rebuild_index(&mut self) {
        self.index.clear();
        for (movie, entries) in [(true, &self.movies), (false, &self.shows)] {
            for (index, entry) in entries.iter().enumerate() {
                self.index.entry(entry_id(entry)).or_insert((movie, index));
            }
        }
    }

    pub fn close(&mut self) {
        self.details_task = None;
        self.details = None;
        self.details_entry = None;
        self.play_focused = false;
        self.details_scroll = ScrollHandle::new();
    }

    pub fn playable(&self, stremio_installed: bool) -> bool {
        stremio_installed
            && self
                .details
                .as_ref()
                .is_some_and(|details| details.imdb_id.is_some())
    }

    pub fn move_details_focus(&mut self, key: &str, stremio_installed: bool) {
        let playable = self.playable(stremio_installed);
        let mut offset = self.details_scroll.offset();
        let bottom = -self.details_scroll.max_offset().y;
        match key {
            "down" if !self.play_focused && offset.y > bottom => {
                offset.y = (offset.y - px(64.0)).max(bottom);
                self.details_scroll.set_offset(offset);
            }
            "up" if !self.play_focused && offset.y < px(0.0) => {
                offset.y = (offset.y + px(64.0)).min(px(0.0));
                self.details_scroll.set_offset(offset);
            }
            "down" | "right" => self.play_focused = playable,
            _ => self.play_focused = false,
        }
    }

    pub fn play(&self) {
        if let Some((entry, imdb)) = self.details_entry.as_ref().zip(
            self.details
                .as_ref()
                .and_then(|details| details.imdb_id.as_deref()),
        ) {
            android::open_stremio(entry.kind.path(), imdb);
        }
    }

    pub fn element(
        &self,
        stremio_installed: bool,
        backdrop: ImageSource,
        poster: Option<ImageSource>,
        window: &Window,
        cx: &Context<Home>,
    ) -> impl IntoElement {
        let playable = self.playable(stremio_installed);
        let play_focused = playable && self.play_focused;
        let viewport = window.viewport_size();
        let poster_width = px((viewport.height.as_f32() * 0.42).clamp(145.0, 230.0));
        div()
            .absolute()
            .inset_0()
            .bg(rgb(0x0a0d13))
            .overflow_hidden()
            .child(
                img(backdrop)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(div().absolute().inset_0().bg(linear_gradient(
                90.0,
                linear_color_stop(rgba(0x0a0d13fa), 0.15),
                linear_color_stop(rgba(0x0a0d1347), 0.9),
            )))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x0a0d1300), 0.35),
                linear_color_stop(rgb(0x0a0d13), 1.0),
            )))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px(rems(2.25))
                    .py(rems(1.25))
                    .child(div().flex().flex_none().child(crate::modal_button(
                        "Back",
                        !play_focused,
                        details_button("‹ Back", !play_focused),
                        cx,
                        |home, _, cx| {
                            if matches!(home.navigation.route(), Route::Details(_)) {
                                home.navigation.back();
                                home.catalog.close();
                                home.scroll_to_focus();
                                cx.notify();
                            }
                        },
                    )))
                    .when_some(self.details_entry.as_ref(), |panel, entry| {
                        let details = self.details.as_ref();
                        let metadata = screenroom_core::details::metadata_line(
                            entry.year,
                            details.and_then(|details| {
                                details
                                    .runtime_minutes
                                    .map(|minutes| (minutes, details.last_episode_runtime))
                            }),
                            entry.kind == Kind::Tv,
                            details.map_or(&[][..], |details| details.genres.as_slice()),
                            entry.rating,
                        );
                        panel.child(
                            div()
                                .flex()
                                .flex_1()
                                .min_h_0()
                                .items_center()
                                .gap(rems(2.0))
                                .child(
                                    div()
                                        .id("catalog-copy")
                                        .track_scroll(&self.details_scroll)
                                        .flex_1()
                                        .min_w_0()
                                        .max_h_full()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex_none()
                                                .font_family("Instrument Serif")
                                                .text_size(rems(if viewport.height < px(450.0) {
                                                    3.0
                                                } else {
                                                    3.875
                                                }))
                                                .child(entry.title.clone()),
                                        )
                                        .when(!metadata.is_empty(), |copy| {
                                            copy.child(
                                                div()
                                                    .flex_none()
                                                    .text_sm()
                                                    .text_color(rgb(0xaeb5c0))
                                                    .child(metadata),
                                            )
                                        })
                                        .when_some(entry.overview.as_ref(), |copy, overview| {
                                            copy.child(
                                                div()
                                                    .flex_none()
                                                    .max_w(rems(32.0))
                                                    .text_size(rems(1.0625))
                                                    .line_height(rems(1.56))
                                                    .child(overview.clone()),
                                            )
                                        }),
                                )
                                .when_some(poster, |row, poster| {
                                    row.child(
                                        img(poster)
                                            .flex_none()
                                            .w(poster_width)
                                            .h(poster_width * 1.5)
                                            .object_fit(ObjectFit::Cover)
                                            .rounded_md(),
                                    )
                                }),
                        )
                    })
                    .when(playable, |panel| {
                        panel.child(div().flex().flex_none().child(crate::modal_button(
                            "Open in Stremio",
                            play_focused,
                            details_button("Open in Stremio", play_focused),
                            cx,
                            |home, _, _| {
                                if matches!(home.navigation.route(), Route::Details(_))
                                    && home
                                        .catalog
                                        .playable(home.launcher.app("com.stremio.one").is_some())
                                {
                                    home.catalog.play();
                                }
                            },
                        )))
                    })
                    .child(div().flex_none().text_xs().text_color(rgb(0xaeb5c0)).child(
                        "This product uses the TMDB API but is not endorsed or certified by TMDB.",
                    )),
            )
    }
}

fn details_button(label: &str, focused: bool) -> gpui::Div {
    div()
        .px_4()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(rgba(if focused { 0xe6ebf4ff } else { 0xaeb5c04d }))
        .bg(rgb(if focused { 0xe6ebf4 } else { 0x181d26 }))
        .text_color(rgb(if focused { 0x0a0d13 } else { 0xf1f0ee }))
        .child(label.to_owned())
}

impl Home {
    pub fn details_artwork(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (ImageSource, Option<ImageSource>) {
        let Some(entry) = self.catalog.details_entry.as_ref() else {
            return (ImageSource::Image(self.artwork.clone()), None);
        };
        let backdrop = Request::new(entry.hero_artwork(), true);
        let viewport = window.viewport_size();
        let poster = if viewport.width >= px(740.0) && viewport.height >= px(390.0) {
            Request::new(entry.poster_artwork(), true)
        } else {
            None
        };
        let mut resolve = |request: Option<Request>| {
            let request = request?;
            if let Some(image) = self.media_artwork.image(&request) {
                Some(ImageSource::Render(image))
            } else {
                self.request_artwork(request, window, cx);
                None
            }
        };
        let backdrop = resolve(backdrop);
        let poster = resolve(poster);
        (
            backdrop.unwrap_or_else(|| ImageSource::Image(self.artwork.clone())),
            poster,
        )
    }

    pub fn refresh_catalog(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.token_panel.is_updating()
            || self.catalog.refresh.is_some()
            || self
                .catalog
                .refreshed
                .is_some_and(|time| time.elapsed() < Duration::from_secs(900))
        {
            return;
        }
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        enum Update {
            Cached(Vec<Entry>, Vec<Entry>),
            Live(Kind, Vec<Entry>),
        }
        let (updates, receiver) = async_channel::unbounded();
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let (options, saved) = tokio::task::spawn_blocking(|| {
                let options =
                    serde_json::from_str::<Options>(&android::catalog_options().ok()?).ok()?;
                let saved = android::read_trending()
                    .and_then(|value| serde_json::from_str::<SavedTrending>(&value).ok())
                    .unwrap_or_default();
                Some((options, saved))
            })
            .await
            .ok()
            .flatten()
            .ok_or("Could not read TMDB settings")?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "Could not read the system clock")?
                .as_secs();
            let mut cache = saved.movies;
            let cached_movies = cache.cached_movies(&options.language, now);
            let fresh_shows = saved.language == options.language
                && now
                    .checked_sub(saved.shows_at)
                    .is_some_and(|age| age < 7 * 86400);
            let cached_shows = if fresh_shows { saved.shows } else { Vec::new() };
            let _ = updates.try_send(Update::Cached(cached_movies, cached_shows.clone()));
            let Some(client) = Tmdb::new(&options.token, &options.language)
                .map_err(|_| "Could not initialize TMDB")?
            else {
                return Err("Add a TMDB access token to load trending titles");
            };
            let mut shows_cache = TrendingCache::default();
            let (movies, shows) = futures_util::future::join(
                async {
                    let result = client.trending(Kind::Movie, &mut cache, now, false).await;
                    if let Ok(entries) = result.as_ref() {
                        let _ = updates.try_send(Update::Live(Kind::Movie, entries.clone()));
                    }
                    result
                },
                async {
                    let result = client
                        .trending(Kind::Tv, &mut shows_cache, now, false)
                        .await;
                    if let Ok(entries) = result.as_ref() {
                        let _ = updates.try_send(Update::Live(Kind::Tv, entries.clone()));
                    }
                    result
                },
            )
            .await;
            if movies.is_err() && shows.is_err() {
                return Err("Could not refresh TMDB trending titles");
            }
            let message = match (&movies, &shows) {
                (Err(_), Ok(_)) => Some("Could not refresh Trending Movies"),
                (Ok(_), Err(_)) => Some("Could not refresh Trending TV"),
                _ => None,
            };
            let snapshot = SavedTrending {
                movies: cache,
                language: options.language,
                shows_at: if shows.is_ok() {
                    now
                } else if fresh_shows {
                    saved.shows_at
                } else {
                    0
                },
                shows: shows.unwrap_or(cached_shows),
            };
            if let Ok(payload) = serde_json::to_string(&snapshot) {
                let _ = tokio::task::spawn_blocking(move || android::save_trending(&payload)).await;
            }
            Ok(message)
        }));
        self.catalog.refresh_message = Some("Refreshing TMDB");
        self.catalog.refresh = Some(cx.spawn_in(window, async move |home, cx| {
            while let Ok(update) = receiver.recv().await {
                let _ = home.update(cx, |home, cx| {
                    let catalog = &mut home.catalog;
                    match update {
                        Update::Cached(movies, shows) => {
                            if catalog.movies.is_empty() {
                                catalog.movies = movies;
                            }
                            if catalog.shows.is_empty() {
                                catalog.shows = shows;
                            }
                        }
                        Update::Live(Kind::Movie, movies) => catalog.movies = movies,
                        Update::Live(Kind::Tv, shows) => catalog.shows = shows,
                    }
                    catalog.rebuild_index();
                    home.sync_shelves();
                    cx.notify();
                });
            }
            let outcome = request.await.unwrap_or(Err("TMDB refresh interrupted"));
            let _ = home.update(cx, |home, cx| {
                home.catalog.refresh = None;
                home.catalog.refresh_message = match outcome {
                    Ok(message) => {
                        home.catalog.refreshed = Some(Instant::now());
                        message
                    }
                    Err(message) => Some(message),
                };
                cx.notify();
            });
        }));
    }

    pub fn open_catalog_details(
        &mut self,
        id: String,
        entry: Entry,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.navigation.open(Route::Details(id.clone()));
        self.catalog.close();
        self.catalog.details_entry = Some(entry.clone());
        cx.notify();
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let options = tokio::task::spawn_blocking(|| {
                serde_json::from_str::<Options>(&android::catalog_options().ok()?).ok()
            })
            .await
            .ok()??;
            let client = Tmdb::new(&options.token, &options.language).ok()??;
            client.details(&entry).await.ok()
        }));
        self.catalog.details_task = Some(cx.spawn_in(window, async move |home, cx| {
            let details = request.await.ok().flatten();
            let _ = home.update(cx, |home, cx| {
                if home.navigation.route() == &Route::Details(id) {
                    home.catalog.details = details;
                    home.catalog.details_task = None;
                    cx.notify();
                }
            });
        }));
    }
}

#[derive(Clone, PartialEq, Eq)]
struct MatchTarget {
    id: String,
    title: String,
    kind: Option<Kind>,
    year: Option<u16>,
    tmdb_id: Option<u64>,
    imdb_id: Option<String>,
}

impl MatchTarget {
    fn for_listing(listing: &Listing) -> Option<Self> {
        (listing.shelf != ShelfKind::Recommended).then(|| Self {
            id: listing.id.clone(),
            title: listing.title.clone(),
            kind: listing.catalog_kind.map(|kind| match kind {
                CatalogKind::Movie => Kind::Movie,
                CatalogKind::Tv => Kind::Tv,
            }),
            year: listing.release_year,
            tmdb_id: None,
            imdb_id: None,
        })
    }

    fn query(&self) -> Query<'_> {
        Query {
            title: &self.title,
            kind: self.kind,
            year: self.year,
            tmdb_id: self.tmdb_id,
            imdb_id: self.imdb_id.as_deref(),
        }
    }
}

async fn match_options() -> Option<Options> {
    tokio::task::spawn_blocking(|| {
        serde_json::from_str::<Options>(&android::catalog_options().ok()?).ok()
    })
    .await
    .ok()?
}

async fn match_cache() -> tokio::sync::MutexGuard<'static, Option<MatchCache>> {
    let mut cache = MATCH_CACHE.lock().await;
    if cache.is_none() {
        let saved = tokio::task::spawn_blocking(|| {
            android::read_catalog_matches()
                .and_then(|value| serde_json::from_str::<MatchCache>(&value).ok())
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default();
        *cache = Some(saved);
    }
    cache
}

impl Home {
    fn load_cached_artwork_matches(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.catalog.cached_matches_task.is_some() {
            return;
        }
        let targets: Vec<_> = self
            .listings
            .values()
            .filter_map(MatchTarget::for_listing)
            .collect();
        let (false, Ok(runtime)) = (targets.is_empty(), &*MEDIA_RUNTIME) else {
            self.catalog.cached_matches_loaded = true;
            return;
        };
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let Some(options) = match_options().await else {
                return HashMap::new();
            };
            if options.token.trim().is_empty() {
                return HashMap::new();
            }
            let cache = match_cache().await;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            targets
                .into_iter()
                .filter_map(|target| {
                    let entry =
                        cache
                            .as_ref()?
                            .cached_entry(&target.query(), &options.language, now)?;
                    Some((target.id, entry.clone()))
                })
                .collect()
        }));
        self.catalog.cached_matches_task = Some(cx.spawn_in(window, async move |home, cx| {
            let matches = request.await.unwrap_or_default();
            let _ = home.update(cx, |home, cx| {
                home.media_artwork.invalidate_requests();
                home.catalog.artwork_matches = matches;
                home.catalog.cached_matches_loaded = true;
                home.catalog.cached_matches_task = None;
                cx.notify();
            });
        }));
    }

    pub fn match_focused_media(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.catalog.cached_matches_loaded {
            self.load_cached_artwork_matches(window, cx);
            if !self.catalog.cached_matches_loaded {
                return;
            }
        }

        let target = match self.navigation.focus() {
            Focus::Shelf { item: Some(id), .. } if self.navigation.route() == &Route::Home => self
                .listings
                .get(id)
                .filter(|item| self.catalog.matched_artwork(&item.id).is_none())
                .and_then(MatchTarget::for_listing),
            _ => None,
        };
        if target == self.catalog.match_target {
            return;
        }
        self.catalog.match_target = target.clone();
        self.catalog.match_task = None;
        let (Some(target), Ok(runtime)) = (target, &*MEDIA_RUNTIME) else {
            return;
        };
        let request_target = target.clone();
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let options = match_options().await?;
            let mut shared_cache = match_cache().await;
            let cache = shared_cache.as_mut()?;
            let revision = cache.revision();
            let client = Tmdb::new(&options.token, &options.language).ok()??;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            let query = request_target.query();
            let result = client.match_entry(&query, cache, now, true).await.ok()?;
            if cache.revision() != revision {
                // Keep saves in mutation order even if focus cancels this request.
                let _ = tokio::task::spawn_blocking(move || {
                    if let Some(cache) = shared_cache.as_ref()
                        && let Ok(payload) = serde_json::to_string(cache)
                    {
                        android::save_catalog_matches(&payload);
                    }
                })
                .await;
            }
            result
        }));
        self.catalog.match_task = Some(cx.spawn_in(window, async move |home, cx| {
            let result = request.await.ok().flatten();
            let _ = home.update(cx, |home, cx| {
                if home.catalog.match_target.as_ref() == Some(&target) {
                    if let Some(entry) = result {
                        home.media_artwork.invalidate_listing_requests(&target.id);
                        home.catalog.artwork_matches.insert(target.id, entry);
                    }
                    home.catalog.match_task = None;
                    cx.notify();
                }
            });
        }));
    }
}
