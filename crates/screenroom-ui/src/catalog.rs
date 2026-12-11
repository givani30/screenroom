use std::collections::{BTreeMap, HashMap, HashSet};
#[cfg(target_os = "android")]
use std::sync::LazyLock;
use std::time::{Duration, Instant};
#[cfg(target_os = "android")]
use std::time::{SystemTime, UNIX_EPOCH};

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
    rows::RowSource,
    tv_listings::{CatalogKind, Listing},
};
// Also compiled for Linux `cargo test`, which exercises the pure row-pass
// helpers below against real row-cache fixtures.
#[cfg(any(target_os = "android", test))]
use screenroom_core::rows::TmdbRowSpec;
use screenroom_media::tmdb::{Details, Entry, Kind, RowPage};
#[cfg(target_os = "android")]
use screenroom_media::tmdb::{MatchCache, Query, Tmdb};
#[cfg(any(target_os = "android", test))]
use screenroom_media::tmdb::{RowCache, row_cache_key};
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

// Only consulted by the Android-gated `ensure_nearby_tmdb_rows` and by unit
// tests, so Linux builds would otherwise flag it as dead code.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(crate) enum RowFetchState {
    Loaded(Instant),
    Failed(Instant),
}

/// How long a successfully loaded row is considered fresh.
#[allow(dead_code)]
const ROW_FRESH_DURATION: Duration = Duration::from_secs(900);

/// How long a row waits after a failed fetch before it may retry.
#[allow(dead_code)]
const ROW_FAILED_RETRY_COOLDOWN: Duration = Duration::from_secs(60);

/// The work a row needs on one pass of `ensure_nearby_tmdb_rows`.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowFetchPlan {
    /// Nothing to do: the row is fresh and no prefetch is due, or a failed
    /// row is still inside its retry cooldown.
    Skip,
    /// Fetch `page`: 1 refreshes the row (and its disk cache), >1 appends a
    /// trailing prefetch page.
    Fetch(u32),
}

/// Makes the single prefetch decision for a row on one pass.
///
/// A due trailing prefetch wins while the row is fresh; stale or forced
/// refreshes reload page 1 so the disk cache is updated instead of appending
/// further pages; a failed row always backs off for
/// `ROW_FAILED_RETRY_COOLDOWN` unless the refresh is forced.
#[allow(dead_code)]
fn plan_row_fetch(
    force: bool,
    trailing_page: Option<u32>,
    state: Option<RowFetchState>,
    now: Instant,
) -> RowFetchPlan {
    if force {
        return RowFetchPlan::Fetch(1);
    }
    match state {
        Some(RowFetchState::Failed(at)) if now.duration_since(at) < ROW_FAILED_RETRY_COOLDOWN => {
            RowFetchPlan::Skip
        }
        Some(RowFetchState::Loaded(at)) if now.duration_since(at) < ROW_FRESH_DURATION => {
            trailing_page.map_or(RowFetchPlan::Skip, RowFetchPlan::Fetch)
        }
        _ => RowFetchPlan::Fetch(1),
    }
}

/// How many TMDB rows one pass of `ensure_nearby_tmdb_rows` may have in
/// flight at once.
#[cfg(any(target_os = "android", test))]
const MAX_IN_FLIGHT_TMDB_ROWS: usize = 2;

/// The rows one pass of `ensure_nearby_tmdb_rows` starts.
///
/// `nearby` is the enabled TMDB rows within the focus window, already sorted
/// by focus distance, and `plans` holds the per-row prefetch decision for
/// this pass. Rows whose plan is `Skip` (fresh, or in the failed-retry
/// cooldown) are passed over without consuming a slot; rows already in
/// flight are skipped too but still hold a slot. The pass walks `nearby` in
/// order and stops once the cap is reached. Rows the cap defers are picked
/// up by the next pass: when an in-flight row completes, the completion
/// path re-invokes the pass in drain mode, which starts page-1 rows only
/// and never chains another trailing prefetch, without any focus change.
#[cfg(any(target_os = "android", test))]
fn rows_to_start(
    nearby: &[(usize, String, TmdbRowSpec)],
    plans: &HashMap<String, RowFetchPlan>,
    in_flight: &HashSet<String>,
    max_concurrent: usize,
) -> Vec<(usize, String, TmdbRowSpec, RowFetchPlan)> {
    let mut start = Vec::new();
    for (idx, row_id, spec) in nearby {
        if start.len() + in_flight.len() >= max_concurrent {
            break;
        }
        if in_flight.contains(row_id) {
            continue;
        }
        let Some(&plan) = plans.get(row_id) else {
            continue;
        };
        if plan == RowFetchPlan::Skip {
            continue;
        }
        start.push((*idx, row_id.clone(), spec.clone(), plan));
    }
    start
}

/// The disk-cache prune decision for one pass of `ensure_nearby_tmdb_rows`.
///
/// Pruning only happens once per session (the first pass with preferences
/// loaded), against the cache keys of the enabled rows. Before the Android
/// settings snapshot arrives the enabled set would come from
/// `Preferences::default()` alone, so pruning then would delete every
/// custom row's cache as an orphan.
#[cfg(any(target_os = "android", test))]
fn row_cache_prune_specs(
    loaded_preferences: bool,
    pruned_cache: bool,
    enabled_specs: &[TmdbRowSpec],
) -> Option<Vec<TmdbRowSpec>> {
    if !loaded_preferences || pruned_cache {
        return None;
    }
    Some(enabled_specs.to_vec())
}

/// Whether a row's in-memory entries should suppress the disk-cache update a
/// fetch just read for it. Only a row whose fetch state is `Loaded` suppresses
/// it: after `invalidate_rows` (restore, reset, cache clear) stale entries can
/// linger and a previously failed row has no usable entries, so in both cases
/// a fresh disk cache must still re-emit the row.
#[cfg(any(target_os = "android", test))]
fn row_suppresses_cached_update(row_states: &HashMap<String, RowFetchState>, row_id: &str) -> bool {
    matches!(row_states.get(row_id), Some(RowFetchState::Loaded(_)))
}

/// Which pass of `ensure_nearby_tmdb_rows` is running.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowPassKind {
    /// A user-facing pass (focus change, window activation, settings
    /// refresh): trailing prefetches are allowed for the focused row.
    Focus,
    /// The row-completion drain: rows the concurrency cap deferred start
    /// here. Only rows still needing their page-1 fetch may start — a
    /// trailing prefetch is never chained from a row completion, or focus
    /// parked at a shelf's trailing edge would loop page after page (the
    /// pagination storm) with no user input.
    Drain,
}

/// The trailing prefetch decision for one row on one pass: only a
/// user-facing pass may chase a trailing prefetch, and only for the row the
/// focus sits on.
#[cfg(any(target_os = "android", test))]
fn pass_trailing_page(kind: RowPassKind, is_focus_row: bool, due: Option<u32>) -> Option<u32> {
    match kind {
        RowPassKind::Focus if is_focus_row => due,
        _ => None,
    }
}

/// Per-row pagination state for infinite scrolling of TMDB shelves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RowPageState {
    /// Number of TMDB pages fetched and merged into the row so far.
    pub(crate) loaded_pages: u32,
    /// Whether the last fetched page indicated more pages are available.
    pub(crate) has_more: bool,
}

#[derive(Default)]
pub struct Catalog {
    index: HashMap<String, (String, usize)>,
    pub(crate) rows: BTreeMap<String, Vec<Entry>>,
    /// Pagination state per row id; present once a row has been loaded
    /// through the paginated fetch path.
    pub(crate) row_pages: HashMap<String, RowPageState>,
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
        self.row_pages.remove(row_id);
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

    /// Drops every row's entries and fetch state so the next pass rebuilds
    /// the catalog from scratch. Restore-from-backup and reset-to-default
    /// call this: a reused row id whose disk cache is still fresh must not
    /// keep showing pre-restore entries, and rows the restore removed must
    /// leave `rows`/`index` immediately instead of lingering as orphans.
    #[cfg(any(target_os = "android", test))]
    pub fn invalidate_rows(&mut self) {
        self.rows.clear();
        self.index.clear();
        self.row_pages.clear();
        #[cfg(target_os = "android")]
        {
            self.row_states.clear();
            self.in_flight_rows.clear();
            self.row_tasks.clear();
            self.pruned_cache = false;
        }
    }

    pub fn row_entries(&self, row_id: &str) -> &[Entry] {
        self.rows.get(row_id).map_or(&[], Vec::as_slice)
    }

    // The pagination methods below are only called from the Android-gated
    // `ensure_nearby_tmdb_rows` and from unit tests, so Linux builds would
    // otherwise flag them as dead code.
    /// The next page a row should fetch, if a load may start: some page was
    /// loaded, the last page reported more available, the per-shelf page cap
    /// has not been reached, and none is in flight.
    /// Concurrency is governed by `in_flight_rows`; this only gates duplicates.
    #[allow(dead_code)]
    pub(crate) fn next_pending_page(&self, row_id: &str) -> Option<u32> {
        let state = self.row_pages.get(row_id)?;
        if !state.has_more {
            return None;
        }
        if state.loaded_pages >= Self::MAX_PAGES_PER_ROW {
            return None;
        }
        Some(state.loaded_pages.saturating_add(1))
    }

    /// Focus within this many cards of a shelf's end triggers a next-page fetch.
    #[allow(dead_code)]
    const TRAILING_PREFETCH_CARDS: usize = 5;

    /// The most pages one shelf may fetch. Trending and Discover rows report
    /// hundreds of pages, so without a cap a shelf could keep fetching as long
    /// as it keeps growing; 10 pages (200 entries) is far past any realistic
    /// scroll depth on TV.
    #[allow(dead_code)]
    const MAX_PAGES_PER_ROW: u32 = 10;

    /// Returns the page to prefetch for a row whose focus sits within
    /// `TRAILING_PREFETCH_CARDS` of the loaded entries' end, or `None` when
    /// nothing needs fetching: focus is not near the trailing edge, the row
    /// is exhausted, or a load is already in flight.
    #[allow(dead_code)]
    pub(crate) fn trailing_prefetch_page(
        &self,
        row_id: &str,
        focus_item: Option<&str>,
    ) -> Option<u32> {
        let entries = self.rows.get(row_id)?;
        let item = focus_item?;
        let position = entries.iter().position(|entry| entry_id(entry) == item)?;
        if entries.len() - position > Self::TRAILING_PREFETCH_CARDS {
            return None;
        }
        self.next_pending_page(row_id)
    }

    /// Records pagination metadata for a page that was fetched outside the
    /// append path (e.g. a cached initial load with unknown page count).
    #[allow(dead_code)]
    pub(crate) fn note_page_loaded(&mut self, row_id: &str, page: u32, total_pages: Option<u32>) {
        let state = self.row_pages.entry(row_id.to_owned()).or_default();
        state.loaded_pages = state.loaded_pages.max(page.max(1));
        state.has_more = total_pages.is_none_or(|total| page.max(1) < total);
    }

    /// Merges a fetched row page into the catalog: page 1 replaces the row
    /// (matching the initial fetch semantics); later pages append entries not
    /// already present, deduplicating by `(kind, id)` without allocating.
    /// Returns how many entries were newly added.
    #[allow(dead_code)]
    pub(crate) fn apply_row_page(&mut self, row_id: &str, page: RowPage) -> usize {
        if page.page <= 1 {
            let count = page.entries.len();
            self.rows.insert(row_id.to_owned(), page.entries);
            self.rebuild_index();
            // A page-1 response replaces the row, so pagination restarts at
            // page 1: keeping the previous max (e.g. after a freshness
            // refresh of a scrolled shelf) would make the next trailing
            // prefetch skip pages 2..N — and once MAX_PAGES_PER_ROW had been
            // reached, pagination could never resume.
            let state = self.row_pages.entry(row_id.to_owned()).or_default();
            state.loaded_pages = 1;
            state.has_more = 1 < page.total_pages;
            return count;
        }
        let mut seen: HashSet<(Kind, u64)> = self
            .rows
            .get(row_id)
            .map(|entries| entries.iter().map(|entry| (entry.kind, entry.id)).collect())
            .unwrap_or_default();
        let mut fresh = Vec::new();
        for entry in page.entries {
            if seen.insert((entry.kind, entry.id)) {
                fresh.push(entry);
            }
        }
        let added = fresh.len();
        let start = self.rows.entry(row_id.to_owned()).or_default().len();
        self.rows
            .get_mut(row_id)
            .expect("row seeded above")
            .extend(fresh);
        // Appends never reorder existing entries, so the index can be
        // extended incrementally instead of rebuilding every row.
        for (offset, entry) in self.rows[row_id][start..].iter().enumerate() {
            self.index
                .entry(entry_id(entry))
                .or_insert_with(|| (row_id.to_owned(), start + offset));
        }
        self.note_page_loaded(row_id, page.page, Some(page.total_pages));
        if page.page > 1 && added == 0 {
            // A trailing page that yielded nothing new (every entry already
            // present, filtered, or hidden) means the row is exhausted for
            // pagination purposes, even while TMDB still reports pages.
            // Stopping here keeps focus at the trailing edge from chaining
            // page after page with no user input.
            if let Some(state) = self.row_pages.get_mut(row_id) {
                state.has_more = false;
            }
        }
        added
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
        self.run_tmdb_row_pass(force, RowPassKind::Focus, window, cx)
    }

    /// The row-completion drain: rows the concurrency cap deferred start
    /// here without a focus change. Page-1 rows only — no trailing prefetch
    /// is chained from the row that just finished (the pagination storm).
    #[cfg(target_os = "android")]
    fn drain_deferred_tmdb_rows(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.run_tmdb_row_pass(false, RowPassKind::Drain, window, cx)
    }

    #[cfg(target_os = "android")]
    fn run_tmdb_row_pass(
        &mut self,
        force: bool,
        pass_kind: RowPassKind,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // The pass reads `self.preferences`, which stays `Preferences::default()`
        // until the Android settings snapshot arrives. Running before that
        // would prune every custom TMDB row's disk cache as an orphan (the
        // active key set would only contain the default rows) and refetch
        // default rows the user removed. `refresh_apps` re-invokes the pass
        // once the snapshot loads.
        if !self.android.loaded_preferences {
            return;
        }
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        let (focus_row, focus_item) = match self.navigation.focus() {
            Focus::Shelf { row, item } => (Some(row.clone()), item.clone()),
            _ => (None, None),
        };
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
        let mut prune_specs = row_cache_prune_specs(
            self.android.loaded_preferences,
            self.catalog.pruned_cache,
            &all_specs,
        );
        if prune_specs.is_some() {
            self.catalog.pruned_cache = true;
        }

        // One prefetch decision per row per pass: trailing loads fetch the
        // pending page, stale or forced refreshes reload page 1, and failed
        // rows back off for the retry cooldown unless forced. The completion
        // drain never chases a trailing prefetch.
        let plans: HashMap<String, RowFetchPlan> = targets
            .iter()
            .map(|(_, row_id, _)| {
                let is_focus_row = focus_row.as_deref() == Some(row_id.as_str());
                let due_trailing = if is_focus_row {
                    self.catalog
                        .trailing_prefetch_page(row_id, focus_item.as_deref())
                } else {
                    None
                };
                let trailing_page = pass_trailing_page(pass_kind, is_focus_row, due_trailing);
                (
                    row_id.clone(),
                    plan_row_fetch(
                        force,
                        trailing_page,
                        self.catalog.row_states.get(row_id).copied(),
                        Instant::now(),
                    ),
                )
            })
            .collect();

        for (_, row_id, spec, plan) in rows_to_start(
            &targets,
            &plans,
            &self.catalog.in_flight_rows,
            MAX_IN_FLIGHT_TMDB_ROWS,
        ) {
            let RowFetchPlan::Fetch(prefetch_page) = plan else {
                continue;
            };

            let row_id_req = row_id.clone();
            let row_id_log = row_id.clone();
            // Keyed on the fetch state, not the in-memory entries: an
            // invalidated row (restore/reset) must accept a fresh disk-cache
            // update even though stale entries may still be loaded.
            let suppress_cached_update =
                row_suppresses_cached_update(&self.catalog.row_states, &row_id);
            let prune_specs = prune_specs.take();

            enum RowUpdate {
                Cached(Vec<Entry>),
                Live(RowPage),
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
                        if !suppress_cached_update {
                            let _ = updates.try_send(RowUpdate::Cached(entries));
                        }
                    }
                }

                // A fresh disk cache only short-circuits initial (page 1)
                // loads. Trailing prefetches always continue to the network:
                // the cache stores page 1, which says nothing about later
                // pages.
                if is_fresh && !force && prefetch_page <= 1 {
                    return Ok(());
                }

                let Some(client) = client else {
                    return Err("Set TMDB_ACCESS_TOKEN in the repository .env and rebuild");
                };

                let page = client
                    .fetch_row_page(&spec, prefetch_page)
                    .await
                    .map_err(|error| {
                        log::error!("TMDB row {row_id_log} failed: {error}");
                        "Could not refresh TMDB row"
                    })?;
                let _ = updates.try_send(RowUpdate::Live(page.clone()));

                // Only page-1 fetches refresh the disk cache: it stores the
                // initial batch that seeds cold starts.
                if let (Some(dir), 1) = (cache_dir, prefetch_page) {
                    let lang = language;
                    let entries = page.entries;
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
                            match update {
                                RowUpdate::Cached(entries) => {
                                    // The disk cache stores the initial page
                                    // batch; its total page count is unknown.
                                    home.catalog.rows.insert(row_id_req.clone(), entries);
                                    home.catalog.rebuild_index();
                                    home.catalog.note_page_loaded(&row_id_req, 1, None);
                                }
                                RowUpdate::Live(page) => {
                                    home.catalog.apply_row_page(&row_id_req, page);
                                }
                            }
                            home.sync_shelves();
                            home.maybe_match_focused_media(window, cx);
                            cx.notify();
                        });
                    });
                }
                let outcome = request.await.unwrap_or(Err("TMDB refresh interrupted"));
                let _ = cx.update(|window, cx| {
                    let _ = home.update(cx, |home, cx| {
                        home.catalog.in_flight_rows.remove(&row_id_req);
                        home.catalog.row_tasks.remove(&row_id_req);
                        match outcome {
                            Ok(()) => {
                                home.catalog.row_states.insert(
                                    row_id_req.clone(),
                                    RowFetchState::Loaded(Instant::now()),
                                );
                                if home.catalog.in_flight_rows.is_empty() {
                                    home.catalog.refresh_message = None;
                                }
                            }
                            Err(message) => {
                                home.catalog.in_flight_rows.remove(&row_id_req);
                                home.catalog.row_states.insert(
                                    row_id_req.clone(),
                                    RowFetchState::Failed(Instant::now()),
                                );
                                home.catalog.refresh_message = Some(message);
                            }
                        }
                        home.sync_shelves();
                        // The finished row freed a concurrency slot. Drain
                        // the remaining nearby rows so shelves the cap
                        // deferred start without waiting for a focus change.
                        // The drain starts page-1 rows only: it must not
                        // chain another trailing prefetch on the row that
                        // just finished (the pagination storm).
                        home.drain_deferred_tmdb_rows(window, cx);
                        cx.notify();
                    });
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

/// Highest match-cache revision handed to the disk save guarded by
/// `MATCH_SAVE_LOCK`. A detached save whose revision is not newer than this
/// is skipped, so a slow save cannot overwrite a newer snapshot with an
/// older one. Reset together with the in-memory cache, whose revision
/// counter restarts from zero.
#[cfg(target_os = "android")]
static MATCH_SAVE_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "android")]
pub(crate) fn reset_match_cache() {
    MATCH_SAVE_REVISION.store(0, std::sync::atomic::Ordering::Release);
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
                let revision = cache.revision();
                serde_json::to_string(cache)
                    .ok()
                    .map(|payload| (payload, revision))
            };
            if let Some((payload, revision)) = payload {
                // Run detached so focus changes cannot cancel a pending disk save
                // after the in-memory cache was mutated.
                tokio::task::spawn_blocking(move || {
                    let _save_guard = MATCH_SAVE_LOCK
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    // Claim the revision before writing: the write itself runs
                    // under the same lock, so a save that is not newer than one
                    // already claimed (or completed) is dropped instead of
                    // overwriting a newer snapshot with an older one.
                    if MATCH_SAVE_REVISION.fetch_max(revision, std::sync::atomic::Ordering::AcqRel)
                        >= revision
                    {
                        return;
                    }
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

    fn sample_page(page: u32, total_pages: u32, ids: &[u64]) -> RowPage {
        RowPage {
            page,
            total_pages,
            entries: ids
                .into_iter()
                .map(|&id| Entry {
                    kind: Kind::Movie,
                    id,
                    title: format!("Movie {id}"),
                    overview: None,
                    backdrop_path: None,
                    card_backdrop_path: None,
                    poster_path: None,
                    rating: None,
                    year: None,
                    genres: Vec::new(),
                })
                .collect(),
        }
    }

    fn entry_ids(catalog: &Catalog, row_id: &str) -> Vec<u64> {
        catalog
            .row_entries(row_id)
            .iter()
            .map(|entry| entry.id)
            .collect()
    }

    #[test]
    fn initial_page_replaces_and_later_pages_append_deduplicated() {
        let mut catalog = Catalog::default();

        // Page 1 replaces any prior contents of the row.
        assert_eq!(
            catalog.apply_row_page("row", sample_page(1, 3, &[1, 2, 3])),
            3
        );
        assert_eq!(entry_ids(&catalog, "row"), vec![1, 2, 3]);
        let state = catalog.row_pages["row"];
        assert_eq!(state.loaded_pages, 1);
        assert!(state.has_more);

        // Page 2 appends only entries not already present.
        assert_eq!(
            catalog.apply_row_page("row", sample_page(2, 3, &[3, 4, 5])),
            2
        );
        assert_eq!(entry_ids(&catalog, "row"), vec![1, 2, 3, 4, 5]);
        let state = catalog.row_pages["row"];
        assert_eq!(state.loaded_pages, 2);
        assert!(state.has_more);

        // The final page clears has_more.
        assert_eq!(catalog.apply_row_page("row", sample_page(3, 3, &[6])), 1);
        assert!(!catalog.row_pages["row"].has_more);
        assert_eq!(entry_ids(&catalog, "row"), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn remove_row_drops_pagination_state() {
        let mut catalog = Catalog::default();
        catalog.apply_row_page("row", sample_page(1, 3, &[1, 2]));
        assert!(catalog.row_pages.contains_key("row"));

        catalog.remove_row("row");
        assert!(catalog.row_pages.is_empty());
        assert!(catalog.row_entries("row").is_empty());
    }

    #[test]
    fn next_pending_page_advances_with_loaded_pages() {
        let mut catalog = Catalog::default();
        assert_eq!(catalog.next_pending_page("row"), None);

        catalog.apply_row_page("row", sample_page(1, 3, &[1]));
        assert_eq!(catalog.next_pending_page("row"), Some(2));

        catalog.apply_row_page("row", sample_page(2, 3, &[4, 5]));
        assert_eq!(catalog.next_pending_page("row"), Some(3));

        // The last page reports no more pages.
        catalog.apply_row_page("row", sample_page(3, 3, &[6]));
        assert_eq!(catalog.next_pending_page("row"), None);
    }

    #[test]
    fn note_page_loaded_records_unknown_totals_optimistically() {
        let mut catalog = Catalog::default();
        catalog.note_page_loaded("row", 1, None);
        let state = catalog.row_pages["row"];
        assert_eq!(state.loaded_pages, 1);
        // Unknown totals are optimistic: more pages may exist.
        assert!(state.has_more);
    }

    #[test]
    fn expired_freshness_row_refreshes_page_1_not_page_2() {
        let mut catalog = Catalog::default();
        catalog.apply_row_page("row", sample_page(1, 3, &[1, 2, 3, 4, 5, 6]));
        // The shadowed rebinding the old code performed appended this page
        // even on stale refreshes; the decision helper must not consult it.
        assert_eq!(catalog.next_pending_page("row"), Some(2));

        let now = Instant::now();
        let stale = RowFetchState::Loaded(now - (ROW_FRESH_DURATION + Duration::from_secs(1)));
        // A stale row reloads page 1 (which refreshes the disk cache) instead
        // of appending the next page.
        assert_eq!(
            plan_row_fetch(false, catalog.next_pending_page("row"), Some(stale), now),
            RowFetchPlan::Fetch(1)
        );

        // A fresh row with no trailing prefetch due is skipped entirely.
        let fresh = RowFetchState::Loaded(now - Duration::from_secs(60));
        assert_eq!(
            plan_row_fetch(false, None, Some(fresh), now),
            RowFetchPlan::Skip
        );

        // A row never fetched before starts at page 1.
        assert_eq!(
            plan_row_fetch(false, None, None, now),
            RowFetchPlan::Fetch(1)
        );

        // Forced refreshes also reload page 1.
        assert_eq!(
            plan_row_fetch(true, catalog.next_pending_page("row"), Some(fresh), now),
            RowFetchPlan::Fetch(1)
        );
    }

    #[test]
    fn fresh_row_with_trailing_focus_fetches_pending_page() {
        let mut catalog = Catalog::default();
        catalog.apply_row_page("row", sample_page(1, 3, &[1, 2, 3, 4, 5, 6]));
        // Focus on the last entry: within the trailing prefetch window.
        let focus = entry_id(&catalog.row_entries("row")[5]);
        let trailing = catalog.trailing_prefetch_page("row", Some(&focus));
        assert_eq!(trailing, Some(2));

        // While the row is fresh, the due trailing prefetch is fetched even
        // though the freshness guard would skip a plain refresh.
        let now = Instant::now();
        let fresh = RowFetchState::Loaded(now - Duration::from_secs(60));
        assert_eq!(
            plan_row_fetch(false, trailing, Some(fresh), now),
            RowFetchPlan::Fetch(2)
        );
    }

    #[test]
    fn failed_row_backs_off_for_60s_even_with_trailing_prefetch_due() {
        let now = Instant::now();

        // Offline with focus near the trailing edge: the trailing prefetch is
        // due, but a recent failure must not retry on every D-pad keypress.
        let recent = RowFetchState::Failed(now - Duration::from_secs(59));
        assert_eq!(
            plan_row_fetch(false, Some(2), Some(recent), now),
            RowFetchPlan::Skip
        );
        assert_eq!(
            plan_row_fetch(false, None, Some(recent), now),
            RowFetchPlan::Skip
        );

        // After the cooldown the row retries, back at page 1.
        let cooled = RowFetchState::Failed(now - Duration::from_secs(61));
        assert_eq!(
            plan_row_fetch(false, Some(2), Some(cooled), now),
            RowFetchPlan::Fetch(1)
        );

        // Force bypasses the backoff.
        assert_eq!(
            plan_row_fetch(true, Some(2), Some(recent), now),
            RowFetchPlan::Fetch(1)
        );
    }

    #[test]
    fn trailing_page_with_no_new_entries_stops_the_chain() {
        let mut catalog = Catalog::default();
        // TMDB reports 500 pages for Trending/Discover.
        catalog.apply_row_page("row", sample_page(1, 500, &[1, 2, 3]));
        assert!(catalog.row_pages["row"].has_more);
        assert_eq!(catalog.next_pending_page("row"), Some(2));

        // A trailing page whose entries are all duplicates (already present,
        // filtered, or hidden) adds nothing: the row is exhausted for
        // pagination purposes, even though total_pages is still 500.
        assert_eq!(
            catalog.apply_row_page("row", sample_page(2, 500, &[1, 2, 3])),
            0
        );
        assert!(!catalog.row_pages["row"].has_more);
        assert_eq!(catalog.next_pending_page("row"), None);
        // With focus on the last entry, no further prefetch is due either.
        let focus = entry_id(catalog.row_entries("row").last().expect("row kept page 1"));
        assert_eq!(catalog.trailing_prefetch_page("row", Some(&focus)), None);
    }

    #[test]
    fn page_cap_limits_prefetches_per_shelf() {
        let mut catalog = Catalog::default();
        // TMDB reports 500 pages, and every page adds fresh entries so the
        // zero-new-entries stop never fires. The per-shelf cap must end the
        // chain instead.
        for page in 1..=Catalog::MAX_PAGES_PER_ROW {
            let ids: Vec<u64> = (0..20).map(|i| page as u64 * 100 + i).collect();
            assert_eq!(
                catalog.apply_row_page("row", sample_page(page, 500, &ids)),
                ids.len()
            );
            let next = if page < Catalog::MAX_PAGES_PER_ROW {
                Some(page + 1)
            } else {
                None
            };
            assert_eq!(catalog.next_pending_page("row"), next);
        }
        // At the cap, trailing focus on the last entry is due no more pages.
        let focus = entry_id(
            catalog
                .row_entries("row")
                .last()
                .expect("capped row kept entries"),
        );
        assert_eq!(catalog.trailing_prefetch_page("row", Some(&focus)), None);
    }

    #[test]
    fn completion_drain_only_starts_page_1_rows() {
        let now = Instant::now();
        let fresh = RowFetchState::Loaded(now - Duration::from_secs(60));
        let stale = RowFetchState::Loaded(now - (ROW_FRESH_DURATION + Duration::from_secs(1)));

        // A user-facing pass may chase the focused row's trailing prefetch.
        assert_eq!(
            pass_trailing_page(RowPassKind::Focus, true, Some(2)),
            Some(2)
        );
        // The completion drain never does: not on the row that just finished,
        // not on any other row.
        assert_eq!(pass_trailing_page(RowPassKind::Drain, true, Some(2)), None);
        assert_eq!(pass_trailing_page(RowPassKind::Drain, false, Some(2)), None);
        assert_eq!(pass_trailing_page(RowPassKind::Focus, false, Some(2)), None);

        // So a drain pass over a fresh row with a due trailing prefetch — the
        // exact shape of the pagination storm — starts nothing.
        assert_eq!(
            plan_row_fetch(
                false,
                pass_trailing_page(RowPassKind::Drain, true, Some(2)),
                Some(fresh),
                now
            ),
            RowFetchPlan::Skip
        );
        // While rows that still need their page-1 fetch (never loaded, stale,
        // failed past its cooldown) do start — the deferred-row drain still
        // works.
        assert_eq!(
            plan_row_fetch(
                false,
                pass_trailing_page(RowPassKind::Drain, true, None),
                None,
                now
            ),
            RowFetchPlan::Fetch(1)
        );
        assert_eq!(
            plan_row_fetch(
                false,
                pass_trailing_page(RowPassKind::Drain, true, None),
                Some(stale),
                now
            ),
            RowFetchPlan::Fetch(1)
        );
    }

    #[test]
    fn invalidate_rows_clears_rows_index_and_accepts_fresh_cache() {
        let mut catalog = Catalog::default();
        catalog.apply_row_page("row", sample_page(1, 500, &[1, 2, 3]));
        catalog.apply_row_page("row", sample_page(2, 500, &[4]));
        let kept = entry_id(&catalog.row_entries("row")[0]);
        assert!(catalog.entry(&kept).is_some());
        assert!(catalog.row_pages.contains_key("row"));

        // Restore/reset drop the entries too, not just the fetch state:
        // removed row ids must not linger as orphans in rows/index.
        catalog.invalidate_rows();
        assert!(catalog.row_entries("row").is_empty());
        assert!(catalog.index.is_empty());
        assert!(catalog.entry(&kept).is_none());
        assert!(catalog.row_pages.is_empty());

        // With the fetch state gone, a reused row id whose disk cache is
        // still fresh accepts the update: RowUpdate::Cached is re-emitted
        // (the row is not suppressed), replacing the stale pre-restore
        // entries on the next pass.
        let invalidated: HashMap<String, RowFetchState> = HashMap::new();
        assert!(!row_suppresses_cached_update(&invalidated, "row"));
        // A row that was loaded normally keeps suppressing the cached update
        // (its in-memory entries are already current).
        let loaded = HashMap::from([("row".to_string(), RowFetchState::Loaded(Instant::now()))]);
        assert!(row_suppresses_cached_update(&loaded, "row"));
    }

    #[test]
    fn page_one_refresh_resets_pagination_progress() {
        let mut catalog = Catalog::default();
        catalog.apply_row_page("row", sample_page(1, 500, &[1, 2, 3]));
        catalog.apply_row_page("row", sample_page(2, 500, &[4]));
        assert_eq!(catalog.next_pending_page("row"), Some(3));

        // A freshness refresh replaces the row with the page-1 snapshot:
        // pagination must restart from scratch, or the next prefetch would
        // resume from the old page counter and skip pages 2..N.
        catalog.apply_row_page("row", sample_page(1, 500, &[1, 2, 3]));
        assert_eq!(entry_ids(&catalog, "row"), vec![1, 2, 3]);
        assert_eq!(catalog.next_pending_page("row"), Some(2));

        // With the pre-refresh state (loaded_pages already at the max), the
        // next prefetch used to come back empty and pagination died.
        assert_eq!(
            catalog.apply_row_page("row", sample_page(2, 500, &[4, 5])),
            2
        );
        assert_eq!(entry_ids(&catalog, "row"), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn failed_row_accepts_fresh_cache_data() {
        let mut catalog = Catalog::default();
        // A row that already failed its fetch still accepts fresh disk-cache
        // data on retry: suppressing it would leave the row empty until the
        // next full refresh.
        let failed = HashMap::from([("row".to_string(), RowFetchState::Failed(Instant::now()))]);
        assert!(!row_suppresses_cached_update(&failed, "row"));
        assert!(catalog.row_entries("row").is_empty());
    }

    fn sample_nearby_rows(count: usize) -> Vec<(usize, String, TmdbRowSpec)> {
        use screenroom_core::rows::TmdbPreset;
        (0..count)
            .map(|idx| {
                let mut spec = TmdbRowSpec::default();
                spec.preset = match idx % 4 {
                    0 => TmdbPreset::Trending,
                    1 => TmdbPreset::Popular,
                    2 => TmdbPreset::TopRated,
                    _ => TmdbPreset::Upcoming,
                };
                (idx, format!("tmdb-row-{idx}"), spec)
            })
            .collect()
    }

    #[test]
    fn in_flight_cap_defers_rows_and_completion_drains_them() {
        // Four nearby TMDB rows, two concurrency slots, no focus change: the
        // first pass starts the two closest rows only.
        let nearby = sample_nearby_rows(4);
        let fetch_all = |count: usize| {
            (0..count)
                .map(|idx| (format!("tmdb-row-{idx}"), RowFetchPlan::Fetch(1)))
                .collect::<HashMap<_, _>>()
        };
        let started_ids = |started: &[(usize, String, TmdbRowSpec, RowFetchPlan)]| -> Vec<String> {
            started
                .iter()
                .map(|(_, id, _, _)| id.clone())
                .collect::<Vec<_>>()
        };
        let mut in_flight = HashSet::new();
        let mut fetched = Vec::new();

        let started = rows_to_start(&nearby, &fetch_all(4), &in_flight, MAX_IN_FLIGHT_TMDB_ROWS);
        assert_eq!(started_ids(&started), vec!["tmdb-row-0", "tmdb-row-1"]);
        for (_, id, _, _) in &started {
            fetched.push(id.clone());
            in_flight.insert(id.clone());
        }

        // Row 0 finishes (loaded, fresh): its completion path removes it
        // from the in-flight set and re-invokes the pass. The fresh row is
        // skipped without consuming a slot, so the next deferred row starts.
        in_flight.remove("tmdb-row-0");
        let mut plans = fetch_all(4);
        plans.insert("tmdb-row-0".into(), RowFetchPlan::Skip);
        let started = rows_to_start(&nearby, &plans, &in_flight, MAX_IN_FLIGHT_TMDB_ROWS);
        assert_eq!(started_ids(&started), vec!["tmdb-row-2"]);
        for (_, id, _, _) in &started {
            fetched.push(id.clone());
            in_flight.insert(id.clone());
        }

        // Row 1 also finishes fresh: the drain starts the last deferred row.
        in_flight.remove("tmdb-row-1");
        plans.insert("tmdb-row-1".into(), RowFetchPlan::Skip);
        let started = rows_to_start(&nearby, &plans, &in_flight, MAX_IN_FLIGHT_TMDB_ROWS);
        assert_eq!(started_ids(&started), vec!["tmdb-row-3"]);
        for (_, id, _, _) in &started {
            fetched.push(id.clone());
            in_flight.insert(id.clone());
        }

        // All four rows fetched without any focus change.
        assert_eq!(fetched.len(), 4);
        assert_eq!(
            {
                let mut v = fetched.clone();
                v.sort();
                v
            },
            vec![
                "tmdb-row-0".to_string(),
                "tmdb-row-1".to_string(),
                "tmdb-row-2".to_string(),
                "tmdb-row-3".to_string()
            ]
        );

        // A final pass with everything loaded fresh starts nothing new.
        let mut settled = fetch_all(4);
        for idx in 0..4 {
            settled.insert(format!("tmdb-row-{idx}"), RowFetchPlan::Skip);
        }
        in_flight.remove("tmdb-row-3");
        assert!(rows_to_start(&nearby, &settled, &in_flight, MAX_IN_FLIGHT_TMDB_ROWS).is_empty());
        // A row in the failed-retry cooldown is likewise skipped, and rows
        // in flight always consume their slot against the cap.
        assert!(rows_to_start(&nearby, &settled, &in_flight, MAX_IN_FLIGHT_TMDB_ROWS).is_empty());
        let two_in_flight: HashSet<String> =
            ["tmdb-row-0".to_string(), "tmdb-row-1".to_string()].into();
        assert!(
            rows_to_start(
                &nearby,
                &fetch_all(4),
                &two_in_flight,
                MAX_IN_FLIGHT_TMDB_ROWS
            )
            .is_empty()
        );
    }

    #[test]
    fn prune_waits_for_preferences_and_then_spares_custom_rows() {
        use screenroom_core::rows::TmdbPreset;

        let dir = std::env::temp_dir().join(format!(
            "screenroom-prune-test-{}-{}",
            std::process::id(),
            ROW_FRESH_DURATION.as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create cache dir");

        let entries = vec![Entry {
            kind: Kind::Movie,
            id: 42,
            title: "Cached".into(),
            overview: None,
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: None,
            year: None,
            genres: Vec::new(),
        }];
        let now = 1_700_000_000u64;
        let trending = TmdbRowSpec::trending_movies();
        let mut custom = TmdbRowSpec::default();
        custom.preset = TmdbPreset::TopRated;
        let specs = vec![trending.clone(), custom.clone()];
        let trending_key = row_cache_key(&trending, "en-US");
        let custom_key = row_cache_key(&custom, "en-US");
        RowCache::write(&dir, &trending_key, "en-US", &entries, now).expect("write trending cache");
        RowCache::write(&dir, &custom_key, "en-US", &entries, now).expect("write custom cache");
        // A cache file no enabled row references anymore.
        RowCache::write(&dir, "orphan-key", "en-US", &entries, now).expect("write orphan cache");

        // Cold start, preferences not loaded yet: the pass must defer the
        // prune entirely, so no cache file — custom rows included — is
        // touched. (Pruning now would run against only the default rows'
        // keys and delete the custom row's cache as an orphan.)
        let decision = row_cache_prune_specs(false, false, &[TmdbRowSpec::trending_movies()]);
        assert_eq!(decision, None::<Vec<TmdbRowSpec>>);
        assert!(dir.join(format!("{custom_key}.json")).exists());
        assert!(dir.join("orphan-key.json").exists());

        // Preferences loaded, first pass: prune against the enabled rows'
        // keys — the custom row is active, so its cache survives while the
        // orphan is cleared.
        let decision = row_cache_prune_specs(true, false, &specs);
        let keys: HashSet<String> = match decision {
            Some(specs) => specs
                .iter()
                .map(|spec| row_cache_key(spec, "en-US"))
                .collect(),
            None => panic!("first pass with loaded preferences must prune"),
        };
        assert_eq!(
            keys,
            HashSet::from([trending_key.clone(), custom_key.clone()])
        );
        assert_eq!(RowCache::prune_orphans(&dir, &keys).unwrap(), 1);
        assert!(dir.join(format!("{custom_key}.json")).exists());
        assert!(dir.join(format!("{trending_key}.json")).exists());
        assert!(!dir.join("orphan-key.json").exists());

        // Pruning runs once per session: later passes defer.
        assert_eq!(
            row_cache_prune_specs(true, true, &specs),
            None::<Vec<TmdbRowSpec>>
        );

        // The user removed every TMDB row: the enabled set is empty and the
        // pass prunes with no active keys, clearing the orphans.
        let decision = row_cache_prune_specs(true, false, &[]);
        let keys = match decision {
            Some(specs) => specs
                .iter()
                .map(|spec| row_cache_key(spec, "en-US"))
                .collect::<HashSet<_>>(),
            None => panic!("pruned_cache reset by row removal must allow a prune"),
        };
        assert!(keys.is_empty());
        assert_eq!(RowCache::prune_orphans(&dir, &keys).unwrap(), 2);
        assert!(!dir.join(format!("{custom_key}.json")).exists());

        std::fs::remove_dir_all(&dir).ok();
    }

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
