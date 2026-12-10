#[cfg(target_os = "android")]
use std::collections::HashSet;
use std::collections::{BTreeMap, HashMap};
#[cfg(target_os = "android")]
use std::sync::LazyLock;
use std::time::Instant;
#[cfg(target_os = "android")]
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "android")]
use gpui::Task;
use gpui::{Context, ImageSource, ScrollHandle, Window, px};
use screenroom_core::{
    color::AmbientPalette,
    details::{
        editorial_metadata_parts, is_valid_youtube_key, match_installed_providers,
        preferred_trailer_app, sanitize_editorial_text,
    },
    launcher::TvApp,
    navigation::Route,
};
#[cfg(target_os = "android")]
use screenroom_core::{
    navigation::Focus,
    rows::{RowSource, TmdbRowSpec},
    tv_listings::{CatalogKind, Listing},
};
use screenroom_media::tmdb::{Details, Entry, Kind};
#[cfg(target_os = "android")]
use screenroom_media::tmdb::{MatchCache, Query, RowCache, Tmdb, row_cache_key};
#[cfg(target_os = "android")]
use serde::Deserialize;
#[cfg(target_os = "android")]
use tokio::sync::Mutex;
#[cfg(target_os = "android")]
use tokio_util::task::AbortOnDropHandle;

use crate::{
    Home,
    details_view::{self, DetailsAction, DetailsModel},
};
#[cfg(target_os = "android")]
use crate::{MEDIA_RUNTIME, android, artwork::Request};

#[cfg(target_os = "android")]
static MATCH_CACHE: LazyLock<Mutex<Option<MatchCache>>> = LazyLock::new(|| Mutex::new(None));

#[cfg(target_os = "android")]
#[derive(Deserialize)]
pub(crate) struct CatalogOptions {
    pub(crate) token: String,
    pub(crate) language: String,
}

#[cfg(target_os = "android")]
static TMDB_CLIENT: std::sync::Mutex<Option<Option<Tmdb>>> = std::sync::Mutex::new(None);

#[cfg(target_os = "android")]
pub(crate) async fn tmdb_client() -> Result<Option<Tmdb>, &'static str> {
    {
        let guard = TMDB_CLIENT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = guard.as_ref() {
            return Ok(cached.clone());
        }
    }
    let options = tokio::task::spawn_blocking(|| {
        serde_json::from_str::<CatalogOptions>(&android::catalog_options().ok()?).ok()
    })
    .await
    .ok()
    .flatten()
    .ok_or("Could not read TMDB settings")?;
    let client =
        Tmdb::new(&options.token, &options.language).map_err(|_| "Could not initialize TMDB")?;
    let mut guard = TMDB_CLIENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(guard.get_or_insert(client).clone())
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
pub(crate) enum RowFetchState {
    Loaded(Instant),
    Failed(Instant),
}

#[derive(Default)]
pub struct Catalog {
    index: HashMap<String, (String, usize)>,
    pub(crate) rows: BTreeMap<String, Vec<Entry>>,
    #[cfg(target_os = "android")]
    pub(crate) row_states: HashMap<String, RowFetchState>,
    #[cfg(target_os = "android")]
    pub(crate) in_flight_rows: HashSet<String>,
    #[cfg(target_os = "android")]
    row_tasks: HashMap<String, Task<()>>,
    #[cfg(target_os = "android")]
    pruned_cache: bool,
    #[cfg(target_os = "android")]
    pub refresh_message: Option<&'static str>,
    #[cfg(target_os = "android")]
    details_task: Option<Task<()>>,
    details: Option<Details>,
    pub(crate) details_entry: Option<Entry>,
    details_listing: Option<(String, String, String)>,
    pub selected_action: usize,
    details_scroll: ScrollHandle,
    #[cfg(target_os = "linux")]
    demo_details: HashMap<String, Details>,
    #[cfg(target_os = "android")]
    match_target: Option<MatchTarget>,
    #[cfg(target_os = "android")]
    artwork_matches: HashMap<String, Entry>,
    #[cfg(target_os = "android")]
    cached_matches_loaded: bool,
    #[cfg(target_os = "android")]
    cached_matches_task: Option<Task<()>>,
    #[cfg(target_os = "android")]
    match_task: Option<Task<()>>,
}

pub(crate) fn entry_id(entry: &Entry) -> String {
    format!("tmdb:{}:{}", entry.kind.path(), entry.id)
}

impl Catalog {
    #[cfg(target_os = "linux")]
    pub fn install_demo_rows(
        &mut self,
        rows: BTreeMap<String, Vec<Entry>>,
        details: HashMap<String, Details>,
    ) {
        self.rows = rows;
        self.demo_details = details;
        self.rebuild_index();
    }

    #[cfg(target_os = "linux")]
    pub fn set_demo_row(&mut self, row_id: String, entries: Vec<Entry>) {
        self.rows.insert(row_id, entries);
        self.rebuild_index();
    }

    pub fn remove_row(&mut self, row_id: &str) {
        self.rows.remove(row_id);
        self.rebuild_index();
        #[cfg(target_os = "android")]
        {
            self.row_states.remove(row_id);
            self.in_flight_rows.remove(row_id);
            self.row_tasks.remove(row_id);
            self.pruned_cache = false;
        }
    }

    pub fn invalidate_row(&mut self, row_id: &str) {
        self.remove_row(row_id);
    }

    #[cfg(target_os = "android")]
    pub fn invalidate_rows(&mut self) {
        self.row_states.clear();
        self.in_flight_rows.clear();
        self.row_tasks.clear();
        self.pruned_cache = false;
    }

    pub fn row_entries(&self, row_id: &str) -> &[Entry] {
        self.rows.get(row_id).map_or(&[], Vec::as_slice)
    }

    #[cfg(target_os = "android")]
    pub fn matched_artwork(&self, id: &str) -> Option<&Entry> {
        self.artwork_matches.get(id)
    }

    #[cfg(target_os = "android")]
    pub fn awaiting_hero_match(&self, listing: &Listing) -> bool {
        !listing.is_youtube_like()
            && !self.artwork_matches.contains_key(&listing.id)
            && (!self.cached_matches_loaded || self.match_task.is_some())
    }

    #[cfg(target_os = "android")]
    pub fn invalidate_artwork_matches(&mut self) {
        self.artwork_matches.clear();
        self.cached_matches_loaded = false;
        self.cached_matches_task = None;
        self.match_target = None;
        self.match_task = None;
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        let (row_id, index) = self.index.get(id)?;
        self.rows.get(row_id)?.get(*index)
    }

    fn rebuild_index(&mut self) {
        self.index.clear();
        for (row_id, entries) in &self.rows {
            for (index, entry) in entries.iter().enumerate() {
                self.index
                    .entry(entry_id(entry))
                    .or_insert_with(|| (row_id.clone(), index));
            }
        }
    }

    pub fn close(&mut self) {
        #[cfg(target_os = "android")]
        {
            self.details_task = None;
        }
        self.details = None;
        self.details_entry = None;
        self.details_listing = None;
        self.selected_action = 0;
        self.details_scroll = ScrollHandle::new();
    }

    pub fn actions(
        &self,
        installed_apps: &[TvApp],
        in_watchlist: bool,
        hidden: bool,
    ) -> Vec<DetailsAction> {
        let mut actions = Vec::new();
        if let Some((id, publisher, _)) = &self.details_listing {
            actions.push(DetailsAction::ResumeListing {
                id: id.clone(),
                publisher: publisher.clone(),
            });
        }
        let stremio_installed = installed_apps.iter().any(|app| app.id == "com.stremio.one");
        let listing_is_stremio =
            self.details_listing
                .as_ref()
                .is_some_and(|(_, publisher, package)| {
                    package == "com.stremio.one" || publisher.eq_ignore_ascii_case("Stremio")
                });
        let mut added_stremio = false;
        if stremio_installed
            && !listing_is_stremio
            && self
                .details
                .as_ref()
                .is_some_and(|details| details.imdb_id.is_some())
        {
            actions.push(DetailsAction::PlayStremio);
            added_stremio = true;
        }
        if let Some(details) = &self.details {
            for (label, package) in
                match_installed_providers(&details.watch_providers, installed_apps)
            {
                // Skip duplicating the publisher if already offered as Resume or Stremio CTA.
                if self
                    .details_listing
                    .as_ref()
                    .is_some_and(|(_, pub_name, resume_package)| {
                        resume_package == &package || pub_name.eq_ignore_ascii_case(&label)
                    })
                    || (added_stremio && package == "com.stremio.one")
                {
                    continue;
                }
                actions.push(DetailsAction::LaunchProvider { label, package });
            }
            if let Some(youtube_key) = details
                .trailer_key
                .as_deref()
                .filter(|key| is_valid_youtube_key(key))
            {
                actions.push(DetailsAction::WatchTrailer {
                    youtube_key: youtube_key.to_owned(),
                });
            }
        }
        if self.details_entry.is_some() {
            actions.push(DetailsAction::ToggleWatchlist { in_watchlist });
            actions.push(DetailsAction::ToggleHide { hidden });
        }
        actions
    }

    pub fn launch_trailer(&self, youtube_key: &str, installed_apps: &[TvApp]) {
        if !is_valid_youtube_key(youtube_key) {
            return;
        }
        let preferred = preferred_trailer_app(installed_apps);
        #[cfg(target_os = "linux")]
        let url = format!("https://www.youtube.com/watch?v={youtube_key}");
        #[cfg(target_os = "android")]
        {
            let _ = preferred;
            android::launch_trailer(youtube_key);
        }
        #[cfg(target_os = "linux")]
        {
            let target = preferred.map_or("system view intent", |(label, _)| label);
            log::info!("Watch trailer via {target}: {url}");
        }
    }

    pub fn move_details_focus(
        &mut self,
        key: &str,
        installed_apps: &[TvApp],
        in_watchlist: bool,
        hidden: bool,
    ) {
        let count = self.actions(installed_apps, in_watchlist, hidden).len();
        let mut offset = self.details_scroll.offset();
        let bottom = -self.details_scroll.max_offset().y;
        match key {
            "left" => {
                self.selected_action = self.selected_action.saturating_sub(1);
            }
            "right" => {
                if count > 0 {
                    self.selected_action = (self.selected_action + 1).min(count - 1);
                }
            }
            "down" if offset.y > bottom => {
                offset.y = (offset.y - px(64.0)).max(bottom);
                self.details_scroll.set_offset(offset);
            }
            "up" if offset.y < px(0.0) => {
                offset.y = (offset.y + px(64.0)).min(px(0.0));
                self.details_scroll.set_offset(offset);
            }
            _ => {}
        }
    }

    pub fn play(&self, installed_apps: &[TvApp]) {
        if !installed_apps.iter().any(|app| app.id == "com.stremio.one") {
            return;
        }
        if let Some((entry, imdb)) = self.details_entry.as_ref().zip(
            self.details
                .as_ref()
                .and_then(|details| details.imdb_id.as_deref()),
        ) {
            #[cfg(target_os = "android")]
            android::open_stremio(entry.kind.path(), imdb);
            #[cfg(target_os = "linux")]
            log::info!("Open Stremio for {}/{imdb}", entry.kind.path());
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn element(
        &self,
        installed_apps: &[TvApp],
        in_watchlist: bool,
        hidden: bool,
        row_title: Option<&str>,
        backdrop: ImageSource,
        poster: Option<ImageSource>,
        palette: AmbientPalette,
        glow_enabled: bool,
        entrance: f32,
        window: &Window,
        cx: &Context<Home>,
    ) -> impl gpui::IntoElement {
        let actions = self.actions(installed_apps, in_watchlist, hidden);
        let selected_action = self.selected_action.min(actions.len().saturating_sub(1));
        let (eyebrow, title, metadata_parts, tagline, overview) =
            if let Some(entry) = self.details_entry.as_ref() {
                let details = self.details.as_ref();
                let eyebrow = if let Some((_, publisher, _)) = &self.details_listing {
                    format!("Continue Watching  ·  {publisher}")
                } else if let Some(row_title) = row_title.filter(|t| !t.trim().is_empty()) {
                    row_title.to_owned()
                } else {
                    match entry.kind {
                        Kind::Movie => "Movie".into(),
                        Kind::Tv => "Series".into(),
                    }
                };
                let genres = details
                    .map(|details| details.genres.as_slice())
                    .filter(|genres| !genres.is_empty())
                    .unwrap_or(entry.genres.as_slice());
                let metadata_parts = editorial_metadata_parts(
                    entry.year,
                    details.and_then(|details| {
                        details
                            .runtime_minutes
                            .map(|minutes| (minutes, details.last_episode_runtime))
                    }),
                    details.and_then(|details| details.seasons),
                    entry.kind == Kind::Tv,
                    genres,
                    entry.rating,
                );
                (
                    eyebrow,
                    entry.title.clone(),
                    metadata_parts,
                    details
                        .and_then(|details| details.tagline.as_deref())
                        .and_then(sanitize_editorial_text),
                    entry.overview.as_deref().and_then(sanitize_editorial_text),
                )
            } else {
                (String::new(), String::new(), Vec::new(), None, None)
            };
        #[cfg(target_os = "android")]
        let loading = self.details_task.is_some();
        #[cfg(not(target_os = "android"))]
        let loading = false;
        let model = DetailsModel {
            eyebrow,
            title,
            metadata_parts,
            tagline,
            overview,
            loading,
            actions,
            selected_action,
            palette,
            glow_enabled,
            entrance,
        };
        details_view::render(model, backdrop, poster, &self.details_scroll, window, cx)
    }
}

impl Home {
    pub fn details_artwork(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (ImageSource, Option<ImageSource>, AmbientPalette) {
        #[cfg(target_os = "android")]
        {
            let _ = cx;
            let Some(entry) = self.catalog.details_entry.as_ref() else {
                return (
                    self.backdrop.artwork.clone(),
                    None,
                    self.backdrop.earth_palette,
                );
            };
            let backdrop = Request::new(entry.hero_artwork(), true);
            let viewport = window.viewport_size();
            let poster = if viewport.width >= px(740.0) && viewport.height >= px(390.0) {
                Request::new(entry.poster_artwork(), true)
            } else {
                None
            };
            let backdrop_resolved = backdrop.and_then(|request| {
                if let Some((image, palette)) =
                    self.android.media_artwork.image_with_palette(&request)
                {
                    Some((ImageSource::Render(image), palette))
                } else {
                    self.request_artwork(request, window, cx);
                    None
                }
            });
            let poster = poster.and_then(|request| {
                if let Some(image) = self.android.media_artwork.image(&request) {
                    Some(ImageSource::Render(image))
                } else {
                    self.request_artwork(request, window, cx);
                    None
                }
            });
            let (backdrop_img, palette) = match backdrop_resolved {
                Some((image, palette)) => (image, palette.unwrap_or(self.backdrop.earth_palette)),
                None => (
                    self.backdrop.artwork.clone(),
                    self.android
                        .media_artwork
                        .displayed_hero_palette()
                        .unwrap_or(self.backdrop.earth_palette),
                ),
            };
            (backdrop_img, poster, palette)
        }
        #[cfg(target_os = "linux")]
        {
            let _ = cx;
            let Some(entry) = self.catalog.details_entry.as_ref() else {
                return (
                    self.backdrop.artwork.clone(),
                    None,
                    self.backdrop.earth_palette,
                );
            };
            let id = entry_id(entry);
            let (backdrop_img, palette) = self
                .backdrop
                .demo_heroes
                .get(&id)
                .cloned()
                .unwrap_or_else(|| (self.backdrop.artwork.clone(), self.backdrop.earth_palette));
            let viewport = window.viewport_size();
            let poster = (viewport.width >= px(740.0) && viewport.height >= px(390.0))
                .then(|| self.backdrop.demo_tiles.get(&id).cloned())
                .flatten();
            (backdrop_img, poster, palette)
        }
        #[cfg(not(any(target_os = "android", target_os = "linux")))]
        {
            let _ = (window, cx);
            (
                self.backdrop.artwork.clone(),
                None,
                self.backdrop.earth_palette,
            )
        }
    }

    #[cfg(target_os = "android")]
    pub fn ensure_nearby_tmdb_rows(
        &mut self,
        force: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        let focused_index = match self.navigation.focus() {
            Focus::Shelf { row, .. } => self
                .preferences
                .rows
                .iter()
                .position(|r| r.id == *row)
                .unwrap_or(0),
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings => 0,
        };

        let enabled_tmdb: Vec<(usize, String, TmdbRowSpec)> = self
            .preferences
            .rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| match &row.source {
                RowSource::Tmdb(spec) if row.enabled => Some((idx, row.id.clone(), spec.clone())),
                _ => None,
            })
            .collect();

        if enabled_tmdb.is_empty() {
            if !self.catalog.pruned_cache {
                self.catalog.pruned_cache = true;
                runtime.spawn(async move {
                    if let Some(dir) = android::tmdb_cache_dir() {
                        let _ = tokio::task::spawn_blocking(move || {
                            let _ = RowCache::prune_orphans(&dir, &HashSet::new());
                        })
                        .await;
                    }
                });
            }
            return;
        }

        let mut targets: Vec<(usize, String, TmdbRowSpec)> = enabled_tmdb
            .iter()
            .filter(|(idx, _, _)| idx.abs_diff(focused_index) <= 4)
            .cloned()
            .collect();
        if targets.is_empty() {
            targets = enabled_tmdb.iter().take(2).cloned().collect();
        }
        targets.sort_by_key(|(idx, _, _)| idx.abs_diff(focused_index));

        let all_specs: Vec<TmdbRowSpec> = enabled_tmdb.into_iter().map(|(_, _, s)| s).collect();
        let mut prune_specs = if !self.catalog.pruned_cache {
            self.catalog.pruned_cache = true;
            Some(all_specs)
        } else {
            None
        };

        for (_, row_id, spec) in targets {
            if self.catalog.in_flight_rows.len() >= 2 {
                break;
            }
            if self.catalog.in_flight_rows.contains(&row_id) {
                continue;
            }
            if !force
                && let Some(state) = self.catalog.row_states.get(&row_id)
                && match state {
                    RowFetchState::Loaded(at) => at.elapsed() < Duration::from_secs(900),
                    RowFetchState::Failed(at) => at.elapsed() < Duration::from_secs(60),
                }
            {
                continue;
            }

            let row_id_req = row_id.clone();
            let row_id_log = row_id.clone();
            let has_in_memory = self
                .catalog
                .rows
                .get(&row_id)
                .is_some_and(|entries| !entries.is_empty());
            let prune_specs = prune_specs.take();

            enum RowUpdate {
                Cached(Vec<Entry>),
                Live(Vec<Entry>),
            }

            let (updates, receiver) = async_channel::unbounded();
            let request = AbortOnDropHandle::new(runtime.spawn(async move {
                let client = tmdb_client().await?;
                let language = client.as_ref().map_or("en-US", Tmdb::language).to_owned();
                let cache_dir = android::tmdb_cache_dir();
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| "Could not read the system clock")?
                    .as_secs();
                let key = row_cache_key(&spec, &language);

                if let (Some(dir), Some(specs)) = (&cache_dir, prune_specs) {
                    let dir = dir.clone();
                    let lang = language.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let active: HashSet<String> =
                            specs.iter().map(|s| row_cache_key(s, &lang)).collect();
                        let _ = RowCache::prune_orphans(&dir, &active);
                    })
                    .await;
                }

                let mut is_fresh = false;
                if let Some(dir) = &cache_dir {
                    let dir_read = dir.clone();
                    let key_read = key.clone();
                    if let Ok(Some((entries, fresh))) = tokio::task::spawn_blocking(move || {
                        RowCache::read(&dir_read, &key_read, now)
                    })
                    .await
                    {
                        is_fresh = fresh;
                        if !has_in_memory {
                            let _ = updates.try_send(RowUpdate::Cached(entries));
                        }
                    }
                }

                if is_fresh && !force {
                    return Ok(());
                }

                let Some(client) = client else {
                    return Err("Set TMDB_ACCESS_TOKEN in the repository .env and rebuild");
                };

                let entries = client.fetch_row(&spec).await.map_err(|error| {
                    log::error!("TMDB row {row_id_log} failed: {error}");
                    "Could not refresh TMDB row"
                })?;
                let _ = updates.try_send(RowUpdate::Live(entries.clone()));

                if let Some(dir) = cache_dir {
                    let lang = language;
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = RowCache::write(&dir, &key, &lang, &entries, now);
                    })
                    .await;
                }
                Ok(())
            }));

            self.catalog.in_flight_rows.insert(row_id.clone());
            self.catalog.refresh_message = Some("Refreshing TMDB");
            let task = cx.spawn_in(window, async move |home, cx| {
                while let Ok(update) = receiver.recv().await {
                    let _ = cx.update(|window, cx| {
                        let _ = home.update(cx, |home, cx| {
                            let entries = match update {
                                RowUpdate::Cached(entries) | RowUpdate::Live(entries) => entries,
                            };
                            home.catalog.rows.insert(row_id_req.clone(), entries);
                            home.catalog.rebuild_index();
                            home.sync_shelves();
                            home.maybe_match_focused_media(window, cx);
                            cx.notify();
                        });
                    });
                }
                let outcome = request.await.unwrap_or(Err("TMDB refresh interrupted"));
                let _ = home.update(cx, |home, cx| {
                    home.catalog.in_flight_rows.remove(&row_id_req);
                    home.catalog.row_tasks.remove(&row_id_req);
                    match outcome {
                        Ok(()) => {
                            home.catalog
                                .row_states
                                .insert(row_id_req.clone(), RowFetchState::Loaded(Instant::now()));
                            if home.catalog.in_flight_rows.is_empty() {
                                home.catalog.refresh_message = None;
                            }
                        }
                        Err(message) => {
                            home.catalog
                                .row_states
                                .insert(row_id_req.clone(), RowFetchState::Failed(Instant::now()));
                            home.catalog.refresh_message = Some(message);
                        }
                    }
                    home.sync_shelves();
                    cx.notify();
                });
            });
            self.catalog.row_tasks.insert(row_id, task);
        }
    }

    pub fn open_catalog_details(
        &mut self,
        id: String,
        entry: Entry,
        listing: Option<(String, String, String)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.navigation.open(Route::Details(id.clone()));
        self.motion.route_transition = Some(Instant::now());
        self.catalog.close();
        self.catalog.details_entry = Some(entry.clone());
        self.catalog.details_listing = listing;
        self.catalog.selected_action = 0;
        #[cfg(target_os = "linux")]
        {
            let _ = window;
            self.catalog.details = self.catalog.demo_details.get(&id).cloned();
            cx.notify();
        }
        #[cfg(target_os = "android")]
        {
            cx.notify();
            let Ok(runtime) = &*MEDIA_RUNTIME else { return };
            let request = AbortOnDropHandle::new(runtime.spawn(async move {
                let client = tmdb_client().await.ok()??;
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
}

#[cfg(target_os = "android")]
#[derive(Clone, PartialEq, Eq)]
struct MatchTarget {
    id: String,
    title: String,
    kind: Option<Kind>,
    year: Option<u16>,
    tmdb_id: Option<u64>,
    imdb_id: Option<String>,
}

#[cfg(target_os = "android")]
impl MatchTarget {
    fn for_listing(listing: &Listing) -> Option<Self> {
        (!listing.is_youtube_like()).then(|| Self {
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

#[cfg(target_os = "android")]
static MATCH_SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(target_os = "android")]
pub(crate) fn reset_match_cache() {
    if let Ok(mut guard) = MATCH_CACHE.try_lock() {
        *guard = Some(MatchCache::default());
        return;
    }
    if let Ok(runtime) = &*MEDIA_RUNTIME {
        runtime.spawn(async {
            *MATCH_CACHE.lock().await = Some(MatchCache::default());
        });
    }
}

#[cfg(target_os = "android")]
async fn ensure_match_cache() {
    {
        let cache = MATCH_CACHE.lock().await;
        if cache.is_some() {
            return;
        }
    }
    let saved = tokio::task::spawn_blocking(|| {
        android::read_catalog_matches()
            .and_then(|value| serde_json::from_str::<MatchCache>(&value).ok())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    let mut cache = MATCH_CACHE.lock().await;
    cache.get_or_insert(saved);
}

#[cfg(target_os = "android")]
impl Home {
    fn load_cached_artwork_matches(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.catalog.cached_matches_task.is_some() {
            return;
        }
        let targets: Vec<_> = self
            .listings
            .entries
            .values()
            .filter_map(MatchTarget::for_listing)
            .collect();
        let (false, Ok(runtime)) = (targets.is_empty(), &*MEDIA_RUNTIME) else {
            self.catalog.cached_matches_loaded = true;
            return;
        };
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let Some(client) = tmdb_client().await.ok().flatten() else {
                return HashMap::new();
            };
            ensure_match_cache().await;
            let cache = MATCH_CACHE.lock().await;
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
                            .cached_entry(&target.query(), client.language(), now)?;
                    Some((target.id, entry.clone()))
                })
                .collect()
        }));
        self.catalog.cached_matches_task = Some(cx.spawn_in(window, async move |home, cx| {
            let matches = request.await.unwrap_or_default();
            let _ = cx.update(|window, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.android.media_artwork.invalidate_requests();
                    home.catalog.artwork_matches = matches;
                    home.catalog.cached_matches_loaded = true;
                    home.catalog.cached_matches_task = None;
                    home.maybe_match_focused_media(window, cx);
                    cx.notify();
                });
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
                .entries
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
            let client = tmdb_client().await.ok()??;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            let query = request_target.query();
            ensure_match_cache().await;
            {
                let cache = MATCH_CACHE.lock().await;
                if let Some(cached) = cache
                    .as_ref()
                    .and_then(|cache| cache.lookup(&query, client.language(), now))
                {
                    return cached;
                }
            }
            let result = client.fetch_match(&query).await.ok()?;
            let payload = {
                let mut guard = MATCH_CACHE.lock().await;
                let cache = guard.as_mut()?;
                cache.record(&query, client.language(), now, result.clone());
                serde_json::to_string(cache).ok()
            };
            if let Some(payload) = payload {
                // Run detached so focus changes cannot cancel a pending disk save
                // after the in-memory cache was mutated.
                tokio::task::spawn_blocking(move || {
                    let _save_guard = MATCH_SAVE_LOCK
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    android::save_catalog_matches(&payload);
                });
            }
            result
        }));
        self.catalog.match_task = Some(cx.spawn_in(window, async move |home, cx| {
            let result = request.await.ok().flatten();
            let _ = home.update(cx, |home, cx| {
                if home.catalog.match_target.as_ref() == Some(&target) {
                    if let Some(entry) = result {
                        home.android
                            .media_artwork
                            .invalidate_listing_requests(&target.id);
                        home.catalog.artwork_matches.insert(target.id, entry);
                    }
                    home.catalog.match_task = None;
                    cx.notify();
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_details(trailer_key: Option<&str>) -> Details {
        Details {
            runtime_minutes: Some(120),
            last_episode_runtime: false,
            seasons: None,
            tagline: None,
            genres: vec!["Sci-Fi".into()],
            imdb_id: Some("tt15239678".into()),
            watch_providers: vec!["Netflix".into(), "Stremio".into()],
            trailer_key: trailer_key.map(str::to_owned),
        }
    }

    #[test]
    fn details_actions_gate_stremio_deduplicate_resume_and_include_valid_trailer() {
        let mut catalog = Catalog {
            details: Some(sample_details(Some("Way9Dexny3w"))),
            details_entry: Some(Entry {
                kind: Kind::Movie,
                id: 693134,
                title: "Dune: Part Two".into(),
                overview: None,
                backdrop_path: None,
                card_backdrop_path: None,
                poster_path: None,
                rating: None,
                year: Some(2024),
                genres: Vec::new(),
            }),
            details_listing: Some((
                "tv:stremio:1".into(),
                "Stremio".into(),
                "com.stremio.one".into(),
            )),
            ..Catalog::default()
        };
        let apps_with_stremio = vec![
            TvApp {
                id: "com.stremio.one".into(),
                label: "Stremio".into(),
            },
            TvApp {
                id: "com.netflix.ninja".into(),
                label: "Netflix".into(),
            },
        ];
        // Resume in Stremio is already present, so PlayStremio is not duplicated.
        assert_eq!(
            catalog.actions(&apps_with_stremio, false, false),
            vec![
                DetailsAction::ResumeListing {
                    id: "tv:stremio:1".into(),
                    publisher: "Stremio".into(),
                },
                DetailsAction::LaunchProvider {
                    label: "Netflix".into(),
                    package: "com.netflix.ninja".into(),
                },
                DetailsAction::WatchTrailer {
                    youtube_key: "Way9Dexny3w".into(),
                },
                DetailsAction::ToggleWatchlist {
                    in_watchlist: false,
                },
                DetailsAction::ToggleHide { hidden: false },
            ]
        );

        // Without Stremio installed, TMDB details fall back to installed providers + trailer.
        catalog.details_listing = None;
        let apps_without_stremio = vec![TvApp {
            id: "com.netflix.ninja".into(),
            label: "Netflix".into(),
        }];
        assert_eq!(
            catalog.actions(&apps_without_stremio, true, false),
            vec![
                DetailsAction::LaunchProvider {
                    label: "Netflix".into(),
                    package: "com.netflix.ninja".into(),
                },
                DetailsAction::WatchTrailer {
                    youtube_key: "Way9Dexny3w".into(),
                },
                DetailsAction::ToggleWatchlist { in_watchlist: true },
                DetailsAction::ToggleHide { hidden: false },
            ]
        );

        // A resumed listing and a TMDB offer for the same installed app share one CTA.
        catalog.details_listing = Some((
            "tv:netflix:1".into(),
            "Netflix".into(),
            "com.netflix.ninja".into(),
        ));
        assert_eq!(
            catalog.actions(&apps_without_stremio, false, true),
            vec![
                DetailsAction::ResumeListing {
                    id: "tv:netflix:1".into(),
                    publisher: "Netflix".into(),
                },
                DetailsAction::WatchTrailer {
                    youtube_key: "Way9Dexny3w".into(),
                },
                DetailsAction::ToggleWatchlist {
                    in_watchlist: false,
                },
                DetailsAction::ToggleHide { hidden: true },
            ]
        );
        catalog.details_listing = None;

        // Invalid trailer keys are filtered out.
        catalog.details = Some(sample_details(Some("invalid")));
        assert_eq!(
            catalog.actions(&apps_without_stremio, false, false),
            vec![
                DetailsAction::LaunchProvider {
                    label: "Netflix".into(),
                    package: "com.netflix.ninja".into(),
                },
                DetailsAction::ToggleWatchlist {
                    in_watchlist: false,
                },
                DetailsAction::ToggleHide { hidden: false },
            ]
        );
    }
}
