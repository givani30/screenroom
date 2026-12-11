use std::collections::BTreeSet;
use std::time::Instant;

#[cfg(target_os = "android")]
use gpui::ObjectFit;
use gpui::{
    Context, Focusable, FontWeight, KeyDownEvent, ScrollHandle, Window, div, img, point,
    prelude::*, px, rems, rgb, rgba,
};
use gpui_kit::component::input::Input;
use screenroom_core::{
    color::AmbientPalette,
    launcher::TvApp,
    library::{MediaKey, WatchlistItem},
    navigation::Route,
    tv_listings::Listing,
};
use screenroom_media::tmdb::Entry;
#[cfg(target_os = "android")]
use tokio_util::task::AbortOnDropHandle;

use crate::{Home, modals::modal_button, settings, shelves::focus_ring};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SearchSelection {
    pub(crate) group: usize,
    pub(crate) item: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum SearchContextAction {
    ViewDetails {
        entry: Entry,
        listing: Option<(String, String, String)>,
    },
    LaunchListing {
        id: String,
        publisher: String,
    },
    LaunchWatchlistChannel {
        item: WatchlistItem,
    },
    ToggleWatchlist {
        in_watchlist: bool,
        item: Option<WatchlistItem>,
        key: MediaKey,
    },
    ToggleHide {
        hidden: bool,
        key: MediaKey,
    },
}

impl SearchContextAction {
    fn label(&self) -> String {
        match self {
            Self::ViewDetails { .. } => "View details".into(),
            Self::LaunchListing { publisher, .. } => format!("Watch in {publisher}"),
            Self::LaunchWatchlistChannel { item } => match item {
                WatchlistItem::Channel { publisher, .. } => format!("Watch in {publisher}"),
                WatchlistItem::Tmdb { .. } => "View details".into(),
            },
            Self::ToggleWatchlist {
                in_watchlist: true, ..
            } => "Remove from Watchlist".into(),
            Self::ToggleWatchlist {
                in_watchlist: false,
                ..
            } => "Add to Watchlist".into(),
            Self::ToggleHide { hidden: true, .. } => "Unhide".into(),
            Self::ToggleHide { hidden: false, .. } => "Hide".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SearchContextMenu {
    pub(crate) title: String,
    pub(crate) actions: Vec<SearchContextAction>,
    pub(crate) selected: usize,
}

/// Key of the animated scroll spring driving `#global-search-results`.
/// Shared by `retarget_scroll` and every place that resets the list scroll.
pub(crate) const SEARCH_SCROLL_SPRING: &str = "search-results";

#[derive(Default)]
pub(crate) struct SearchState {
    pub(crate) query: String,
    pub(crate) tmdb_results: Vec<Entry>,
    pub(crate) tmdb_loading: bool,
    pub(crate) tmdb_error: Option<String>,
    pub(crate) tmdb_task: Option<gpui::Task<()>>,
    pub(crate) selected: Option<SearchSelection>,
    pub(crate) context_menu: Option<SearchContextMenu>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) cached_groups: Vec<SearchGroup>,
    pub(crate) cache_valid: bool,
}

impl SearchState {
    /// One D-pad step through the result grid; `selected` updates in place
    /// and the result reports where keyboard focus belongs. `columns` is the
    /// number of cards per wrapped visual row (see `layout::search_columns`).
    pub(crate) fn move_selection(&mut self, direction: &str, columns: usize) -> SearchMove {
        let lengths: Vec<usize> = self.cached_groups.iter().map(|g| g.items.len()).collect();
        let next = move_search_selection(self.selected, &lengths, direction, columns);
        self.selected = next;
        if next.is_some() {
            SearchMove::Results
        } else {
            SearchMove::Input
        }
    }

    /// Escape from the search input: select the first result of the first
    /// group, if any results are visible.
    pub(crate) fn enter_grid_from_input(&mut self, columns: usize) {
        let lengths: Vec<usize> = self.cached_groups.iter().map(|g| g.items.len()).collect();
        self.selected = move_search_selection(None, &lengths, "down", columns);
    }

    /// The currently selected result, cloned out of the group cache.
    pub(crate) fn selected_item(&self) -> Option<SearchResultItem> {
        let sel = self.selected?;
        self.cached_groups
            .get(sel.group)?
            .items
            .get(sel.item)
            .cloned()
    }

    /// Drop the selection and return the list scroll to the top, for a fresh
    /// query: the previous results' offset must not carry into (or leave an
    /// in-flight spring offset for) the new result set.
    pub(crate) fn reset_scroll_for_new_query(&mut self) {
        self.selected = None;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
    }

    /// Clamp `selected` into the current group cache: a rebuild while the
    /// user has already selected into the results (async TMDB hits arriving
    /// after local ones, results shrinking) can leave the stored selection
    /// out of bounds, which must not panic or silently drop focus.
    pub(crate) fn clamp_selection(&mut self) {
        let lengths: Vec<usize> = self.cached_groups.iter().map(|g| g.items.len()).collect();
        if let Some(sel) = self.selected.take() {
            self.selected = clamp_search_selection(sel, &lengths);
        }
    }
}

/// Where keyboard focus belongs after `SearchState` moves the selection.
pub(crate) enum SearchMove {
    /// A result is selected; the results grid owns keyboard focus.
    Results,
    /// No result is selected; the search input owns focus.
    Input,
}

#[derive(Clone)]
pub(crate) enum SearchResultItem {
    Tmdb {
        entry: Entry,
        in_watchlist: bool,
        hidden: bool,
    },
    Channel {
        key: MediaKey,
        title: String,
        subtitle: String,
        // Boxed: `Listing`/`WatchlistItem` dwarf the other variants and this
        // item is cloned for every selection change.
        listing: Option<Box<Listing>>,
        watchlist_item: Option<Box<WatchlistItem>>,
        in_watchlist: bool,
        hidden: bool,
    },
    App {
        app: TvApp,
    },
}

pub(crate) struct SearchGroup {
    pub(crate) title: &'static str,
    pub(crate) items: Vec<SearchResultItem>,
}

pub(crate) fn collect_search_groups(
    query: &str,
    tmdb_results: &[Entry],
    preferences: &crate::preferences::Preferences,
    listings: &std::collections::BTreeMap<String, Listing>,
    matching_apps: Vec<TvApp>,
    is_package_installed: impl Fn(&str) -> bool,
) -> Vec<SearchGroup> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let needle = trimmed.to_ascii_lowercase();
    let mut groups = Vec::new();

    if !tmdb_results.is_empty() {
        let items = tmdb_results
            .iter()
            .cloned()
            .map(|entry| {
                let key = MediaKey::tmdb(crate::kind_to_catalog(entry.kind), entry.id);
                SearchResultItem::Tmdb {
                    in_watchlist: preferences.is_in_watchlist(&key),
                    hidden: preferences.is_media_hidden(&key),
                    entry,
                }
            })
            .collect();
        groups.push(SearchGroup {
            title: "MOVIES & TV",
            items,
        });
    }

    let mut channel_items = Vec::new();
    let mut seen_keys = BTreeSet::new();

    for wl in preferences.visible_watchlist(&is_package_installed) {
        let title_match = wl.title().to_ascii_lowercase().contains(&needle);
        let pub_match = match wl {
            WatchlistItem::Channel { publisher, .. } => {
                publisher.to_ascii_lowercase().contains(&needle)
            }
            WatchlistItem::Tmdb { .. } => false,
        };
        if !title_match && !pub_match {
            continue;
        }
        let key = wl.media_key();
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        let subtitle = match wl {
            WatchlistItem::Tmdb { year, .. } => {
                year.map_or_else(|| "Watchlist".into(), |y| format!("Watchlist · {y}"))
            }
            WatchlistItem::Channel { publisher, .. } => format!("Watchlist · {publisher}"),
        };
        channel_items.push(SearchResultItem::Channel {
            key,
            title: wl.title().to_owned(),
            subtitle,
            listing: None,
            watchlist_item: Some(Box::new(wl.clone())),
            in_watchlist: true,
            hidden: false,
        });
    }

    for listing in listings.values() {
        let title_match = listing.title.to_ascii_lowercase().contains(&needle);
        let pub_match = listing.publisher.to_ascii_lowercase().contains(&needle);
        if !title_match && !pub_match {
            continue;
        }
        let key = MediaKey::from_listing(listing, None);
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        let in_watchlist = preferences.is_listing_in_watchlist(listing, None);
        let hidden = preferences.is_listing_media_hidden(listing, None);
        let subtitle = if listing.is_watch_next() {
            format!("Continue Watching · {}", listing.publisher)
        } else if let Some(ch) = listing.channel_name.as_deref() {
            format!("{} · {ch}", listing.publisher)
        } else {
            listing.publisher.clone()
        };
        channel_items.push(SearchResultItem::Channel {
            key,
            title: listing.title.clone(),
            subtitle,
            listing: Some(Box::new(listing.clone())),
            watchlist_item: None,
            in_watchlist,
            hidden,
        });
    }

    if !channel_items.is_empty() {
        groups.push(SearchGroup {
            title: "WATCHLIST, CONTINUE WATCHING & CHANNELS",
            items: channel_items,
        });
    }

    if !matching_apps.is_empty() {
        groups.push(SearchGroup {
            title: "INSTALLED APPS",
            items: matching_apps
                .into_iter()
                .map(|app| SearchResultItem::App { app })
                .collect(),
        });
    }

    groups
}

/// Clamp a selection into the current group lengths after the result grid
/// was rebuilt: async TMDB results can arrive while the user has already
/// selected into the local results, shifting group indices and lengths and
/// leaving the stored selection out of bounds.
///
/// The group index clamps to the last group (and the item to its last item)
/// so focus stays on the grid instead of being silently dropped. Returns
/// `None` only when there is nothing to focus.
pub(crate) fn clamp_search_selection(
    sel: SearchSelection,
    group_lengths: &[usize],
) -> Option<SearchSelection> {
    if group_lengths.is_empty() {
        return None;
    }
    let mut group = sel.group.min(group_lengths.len() - 1);
    // `collect_search_groups` never pushes empty groups, but fall back to the
    // nearest non-empty group above rather than landing on an empty one.
    while group_lengths[group] == 0 {
        if group == 0 {
            return None;
        }
        group -= 1;
    }
    Some(SearchSelection {
        group,
        item: sel.item.min(group_lengths[group] - 1),
    })
}

/// One D-pad step over the results grid. Each group wraps its items into
/// visual rows of `columns` cards, so up/down moves within the group's rows
/// first and only crosses into the neighbouring group at its edges, keeping
/// column alignment like the rest of the app's grids.
///
/// `current` is clamped into `group_lengths` first, so a selection left
/// out of bounds by a grid rebuild can neither panic nor silently drop
/// keyboard focus.
pub(crate) fn move_search_selection(
    current: Option<SearchSelection>,
    group_lengths: &[usize],
    direction: &str,
    columns: usize,
) -> Option<SearchSelection> {
    let columns = columns.max(1);
    let current = current.and_then(|sel| clamp_search_selection(sel, group_lengths));
    if group_lengths.is_empty() {
        return None;
    }
    match (current, direction) {
        (None, "down") => Some(SearchSelection { group: 0, item: 0 }),
        (None, _) => None,
        (Some(sel), "left") => Some(SearchSelection {
            group: sel.group,
            item: sel.item.saturating_sub(1),
        }),
        (Some(sel), "right") => {
            let len = group_lengths.get(sel.group).copied().unwrap_or(1);
            Some(SearchSelection {
                group: sel.group,
                item: (sel.item + 1).min(len.saturating_sub(1)),
            })
        }
        (Some(sel), "up") => {
            let col = sel.item % columns;
            if sel.item >= columns {
                Some(SearchSelection {
                    group: sel.group,
                    item: sel.item - columns,
                })
            } else if sel.group > 0 && group_lengths[sel.group - 1] > 0 {
                let prev_len = group_lengths[sel.group - 1];
                let last_row_start = (prev_len - 1) / columns * columns;
                Some(SearchSelection {
                    group: sel.group - 1,
                    item: (last_row_start + col).min(prev_len - 1),
                })
            } else {
                None
            }
        }
        (Some(sel), "down") => {
            let len = group_lengths.get(sel.group).copied().unwrap_or(1);
            let col = sel.item % columns;
            let next_row = (sel.item / columns + 1) * columns;
            if next_row < len {
                // Matches `drawer_neighbor`: a short last row is reachable
                // by clamping to its final item instead of skipping it, so
                // every item of the group (and of the last group) can be
                // reached by Down.
                Some(SearchSelection {
                    group: sel.group,
                    item: (sel.item + columns).min(len - 1),
                })
            } else if sel.group + 1 < group_lengths.len() {
                let next_len = group_lengths[sel.group + 1];
                Some(SearchSelection {
                    group: sel.group + 1,
                    item: col.min(next_len.saturating_sub(1)),
                })
            } else {
                Some(sel)
            }
        }
        (Some(sel), _) => Some(sel),
    }
}

/// Index of the visual row holding `selected` among the direct children of
/// the flattened `#global-search-results` list: `leading` status/error rows
/// followed, per group, by one header and one row per `columns`-sized chunk
/// of items — see the render in `render_search`.
pub(crate) fn search_scroll_child_index(
    selected: SearchSelection,
    group_lengths: &[usize],
    columns: usize,
    leading: usize,
) -> usize {
    let columns = columns.max(1);
    let rows_before: usize = group_lengths
        .iter()
        .take(selected.group)
        .map(|len| 1 + len.div_ceil(columns))
        .sum();
    leading + rows_before + 1 + selected.item / columns
}

/// Tile-artwork URL candidates for a channel-shaped search result, used by
/// `search_artwork_request`: listing artwork when the hit came from the TV
/// listings, otherwise the watchlist item's tile artwork (TMDB hits via the
/// shared tile hierarchy, channel hits via their own artwork fields).
/// Watchlist-only hits previously rendered text-only.
// Only `search_artwork_request` (Android) consumes this outside tests.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn channel_artwork_candidates(
    listing: Option<&Listing>,
    watchlist_item: Option<&WatchlistItem>,
) -> Vec<String> {
    if let Some(listing) = listing {
        return listing
            .hero_artwork
            .iter()
            .cloned()
            .chain(listing.artwork.clone())
            .collect();
    }
    match watchlist_item {
        Some(WatchlistItem::Tmdb { .. }) => {
            screenroom_media::tmdb::watchlist_tile_artwork(watchlist_item.unwrap())
                .into_iter()
                .collect()
        }
        Some(WatchlistItem::Channel {
            artwork,
            hero_artwork,
            ..
        }) => artwork
            .clone()
            .into_iter()
            .chain(hero_artwork.iter().cloned())
            .collect(),
        None => Vec::new(),
    }
}

/// Tile-artwork candidates for a search result, following the same
/// banner-then-poster hierarchy the TMDB rows use. Apps keep their icon
/// pipeline; channels fall back to their listing artwork.
#[cfg(target_os = "android")]
fn search_artwork_request(item: &SearchResultItem) -> Option<crate::artwork::Request> {
    match item {
        SearchResultItem::Tmdb { entry, .. } => crate::artwork::Request::new(
            entry
                .tile_artwork()
                .into_iter()
                .chain(entry.poster_artwork()),
            false,
        ),
        SearchResultItem::Channel {
            listing,
            watchlist_item,
            ..
        } => {
            let candidates =
                channel_artwork_candidates(listing.as_deref(), watchlist_item.as_deref());
            crate::artwork::Request::new(candidates, false)
        }
        SearchResultItem::App { .. } => None,
    }
}

impl Home {
    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.global_search.tmdb_task = None;
        self.global_search.query.clear();
        self.global_search.tmdb_results.clear();
        self.global_search.tmdb_loading = false;
        self.global_search.tmdb_error = None;
        self.invalidate_search_cache();
        self.global_search.selected = None;
        self.cancel_long_press();
        self.press.cancel();
        self.global_search.context_menu = None;
        self.reset_search_scroll();
        self.global_search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.navigation.open(Route::Search);
        self.motion.route_transition = Some(Instant::now());
        self.global_search_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(crate) fn on_global_search_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if *self.global_search_input.read(cx).text() == *self.global_search.query {
            return;
        }
        let query = self.global_search_input.read(cx).value().to_string();
        self.global_search.query = query.clone();
        // A new query replaces the whole result list: drop any in-flight
        // scroll spring and return to the top, or a stale offset (or the
        // spring animating towards it) leaves the new results scrolled off.
        self.reset_search_scroll();
        self.cancel_long_press();
        self.press.cancel();
        self.global_search.context_menu = None;
        self.global_search.tmdb_task = None;
        self.global_search.tmdb_error = None;
        self.invalidate_search_cache();

        let trimmed = query.trim().to_owned();
        if trimmed.chars().count() < 2 {
            self.global_search.tmdb_results.clear();
            self.global_search.tmdb_loading = false;
            cx.notify();
            return;
        }

        #[cfg(not(target_os = "android"))]
        {
            let _ = window;
            let needle = trimmed.to_ascii_lowercase();
            let mut seen = BTreeSet::new();
            let mut hits = Vec::new();
            for entries in self.catalog.rows.values() {
                for entry in entries {
                    let key = (crate::kind_to_catalog(entry.kind), entry.id);
                    if !seen.insert(key) {
                        continue;
                    }
                    let title_hit = entry.title.to_ascii_lowercase().contains(&needle);
                    let overview_hit = entry
                        .overview
                        .as_deref()
                        .is_some_and(|o| o.to_ascii_lowercase().contains(&needle));
                    if title_hit || overview_hit {
                        hits.push(entry.clone());
                    }
                }
            }
            self.global_search.tmdb_results = hits;
            self.global_search.tmdb_loading = false;
            cx.notify();
        }

        #[cfg(target_os = "android")]
        {
            self.global_search.tmdb_loading = true;
            let query_for_task = trimmed;
            self.global_search.tmdb_task = Some(cx.spawn_in(window, async move |home, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(260))
                    .await;
                let result = if let Ok(runtime) = &*crate::MEDIA_RUNTIME {
                    let q = query_for_task.clone();
                    // AbortOnDropHandle: dropping the outer task (a new
                    // keystroke replaced it, or search closed) aborts the
                    // in-flight TMDB request on the shared media runtime
                    // instead of leaving it running to completion.
                    let request = AbortOnDropHandle::new(runtime.spawn(async move {
                        let client = crate::catalog::tmdb_client()
                            .await
                            .map_err(str::to_owned)?
                            .ok_or_else(|| "TMDB access token is not configured".to_owned())?;
                        client
                            .search_multi(&q, 12)
                            .await
                            .map_err(|e| format!("TMDB search failed: {e}"))
                    }));
                    request
                        .await
                        .unwrap_or_else(|_| Err("TMDB search interrupted".to_owned()))
                } else {
                    Err("Media runtime unavailable".to_owned())
                };
                let _ = home.update(cx, |home, cx| {
                    if home.global_search.query.trim() == query_for_task {
                        home.global_search.tmdb_loading = false;
                        home.global_search.tmdb_task = None;
                        match result {
                            Ok(entries) => {
                                home.global_search.tmdb_results = entries;
                                home.global_search.tmdb_error = None;
                            }
                            Err(err) => {
                                home.global_search.tmdb_error = Some(err);
                            }
                        }
                        home.invalidate_search_cache();
                        cx.notify();
                    }
                });
            }));
            cx.notify();
        }
    }

    pub(crate) fn invalidate_search_cache(&mut self) {
        self.global_search.cache_valid = false;
    }

    pub(crate) fn ensure_search_groups(&mut self, cx: &Context<Self>) -> &[SearchGroup] {
        if !self.global_search.cache_valid {
            let query = self.global_search_input.read(cx).value();
            let apps: Vec<TvApp> = self.launcher.matching_apps(&query).cloned().collect();
            self.global_search.cached_groups = collect_search_groups(
                &query,
                &self.global_search.tmdb_results,
                &self.preferences,
                &self.listings.entries,
                apps,
                |pkg| self.launcher.app(pkg).is_some(),
            );
            self.global_search.cache_valid = true;
            // The rebuild may have shifted or shrunk the groups under a
            // selection the user already made (async TMDB results, cached
            // local results): keep the selection on the grid.
            self.global_search.clamp_selection();
        }
        &self.global_search.cached_groups
    }

    fn selected_search_item(&mut self, cx: &Context<Self>) -> Option<SearchResultItem> {
        self.global_search.selected.as_ref()?;
        self.ensure_search_groups(cx);
        self.global_search.selected_item()
    }

    fn activate_search_item(
        &mut self,
        item: SearchResultItem,
        long_press: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if long_press {
            let menu = match &item {
                SearchResultItem::Tmdb {
                    entry,
                    in_watchlist,
                    hidden,
                } => {
                    let key = MediaKey::tmdb(crate::kind_to_catalog(entry.kind), entry.id);
                    SearchContextMenu {
                        title: entry.title.clone(),
                        actions: vec![
                            SearchContextAction::ViewDetails {
                                entry: entry.clone(),
                                listing: None,
                            },
                            SearchContextAction::ToggleWatchlist {
                                in_watchlist: *in_watchlist,
                                item: (!in_watchlist).then(|| {
                                    crate::watchlist_item_from_entry(entry, crate::now_unix_secs())
                                }),
                                key: key.clone(),
                            },
                            SearchContextAction::ToggleHide {
                                hidden: *hidden,
                                key,
                            },
                        ],
                        selected: 0,
                    }
                }
                SearchResultItem::Channel {
                    key,
                    title,
                    listing,
                    watchlist_item,
                    in_watchlist,
                    hidden,
                    ..
                } => {
                    let mut actions = Vec::new();
                    if let Some(listing) = listing {
                        actions.push(SearchContextAction::LaunchListing {
                            id: listing.id.clone(),
                            publisher: listing.publisher.clone(),
                        });
                        actions.push(SearchContextAction::ToggleWatchlist {
                            in_watchlist: *in_watchlist,
                            item: (!in_watchlist).then(|| {
                                WatchlistItem::from_listing(listing, crate::now_unix_secs(), None)
                            }),
                            key: key.clone(),
                        });
                    } else if let Some(wl) = watchlist_item {
                        if let Some((_, entry)) = self.resolve_watchlist_tmdb_entry(wl) {
                            actions.push(SearchContextAction::ViewDetails {
                                entry,
                                listing: None,
                            });
                        } else {
                            actions.push(SearchContextAction::LaunchWatchlistChannel {
                                item: (**wl).clone(),
                            });
                        }
                        actions.push(SearchContextAction::ToggleWatchlist {
                            in_watchlist: *in_watchlist,
                            item: None,
                            key: key.clone(),
                        });
                    }
                    actions.push(SearchContextAction::ToggleHide {
                        hidden: *hidden,
                        key: key.clone(),
                    });
                    SearchContextMenu {
                        title: title.clone(),
                        actions,
                        selected: 0,
                    }
                }
                SearchResultItem::App { app } => {
                    #[cfg(target_os = "android")]
                    crate::android::launch_app(&app.id);
                    #[cfg(not(target_os = "android"))]
                    log::info!("Launch app from search: {} ({})", app.label, app.id);
                    return;
                }
            };
            self.global_search.context_menu = Some(menu);
            cx.notify();
            return;
        }

        match item {
            SearchResultItem::Tmdb { entry, .. } => {
                let id = crate::catalog::entry_id(&entry);
                self.open_catalog_details(id, entry, None, window, cx);
            }
            SearchResultItem::Channel {
                listing,
                watchlist_item,
                ..
            } => {
                if let Some(_listing) = listing {
                    #[cfg(target_os = "android")]
                    crate::android::launch_listing(&_listing);
                    #[cfg(not(target_os = "android"))]
                    log::info!("Launch listing from search: {}", _listing.title);
                } else if let Some(wl) = watchlist_item {
                    let wl = &*wl;
                    if let Some((tmdb_id, entry)) = self.resolve_watchlist_tmdb_entry(wl) {
                        self.open_catalog_details(tmdb_id, entry, None, window, cx);
                    } else if let WatchlistItem::Channel {
                        package,
                        intent: _intent,
                        title: _title,
                        ..
                    } = &wl
                    {
                        #[cfg(target_os = "android")]
                        if _intent.is_some()
                            && let Some(l) = crate::listing_from_watchlist_channel(&wl)
                        {
                            crate::android::launch_listing(&l);
                        } else {
                            crate::android::launch_app(package);
                        }
                        #[cfg(not(target_os = "android"))]
                        {
                            let _ = package;
                            log::info!(
                                "Launch watchlist channel from search: {_title} ({package})"
                            );
                        }
                    }
                }
            }
            SearchResultItem::App { app } => {
                #[cfg(target_os = "android")]
                crate::android::launch_app(&app.id);
                #[cfg(not(target_os = "android"))]
                log::info!("Launch app from search: {} ({})", app.label, app.id);
            }
        }
    }

    pub(crate) fn activate_search_context_action(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.global_search.context_menu.take() else {
            return;
        };
        let Some(action) = menu.actions.into_iter().nth(index) else {
            cx.notify();
            return;
        };
        match action {
            SearchContextAction::ViewDetails { entry, listing } => {
                let id = crate::catalog::entry_id(&entry);
                self.open_catalog_details(id, entry, listing, window, cx);
            }
            SearchContextAction::LaunchListing { id, .. } => {
                if let Some(_listing) = self.listings.entries.get(&id) {
                    #[cfg(target_os = "android")]
                    crate::android::launch_listing(_listing);
                    #[cfg(not(target_os = "android"))]
                    log::info!("Launch listing from search context: {id}");
                }
            }
            SearchContextAction::LaunchWatchlistChannel { item } => {
                if let WatchlistItem::Channel {
                    package,
                    intent: _intent,
                    title: _title,
                    ..
                } = &item
                {
                    #[cfg(target_os = "android")]
                    if _intent.is_some()
                        && let Some(l) = crate::listing_from_watchlist_channel(&item)
                    {
                        crate::android::launch_listing(&l);
                    } else {
                        crate::android::launch_app(package);
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        let _ = package;
                        log::info!("Launch channel from search context: {_title}");
                    }
                }
            }
            SearchContextAction::ToggleWatchlist {
                in_watchlist,
                item,
                key,
            } => {
                if in_watchlist {
                    self.preferences.remove_from_watchlist(&key);
                } else if let Some(item) = item {
                    self.preferences.add_to_watchlist(item);
                }
                self.apply_library(window, cx);
            }
            SearchContextAction::ToggleHide { hidden, key } => {
                if hidden {
                    self.preferences.unhide_media(&key);
                } else {
                    self.preferences.hide_media(key);
                }
                self.apply_library(window, cx);
            }
        }
        cx.notify();
    }

    /// Columns of wrapped result cards for the current viewport and density.
    pub(crate) fn search_columns(&self, window: &Window) -> usize {
        crate::layout::search_columns(
            window.viewport_size().width.as_f32(),
            window.rem_size().as_f32(),
        )
    }

    /// Kill any in-flight results scroll spring and return the list to the
    /// top, used when the query changes or focus returns to the search input.
    fn reset_search_scroll(&mut self) {
        self.motion.scroll_springs.remove(SEARCH_SCROLL_SPRING);
        self.global_search.reset_scroll_for_new_query();
    }

    /// Keep the selected card's row fully visible in the results list after
    /// D-pad movement, scrolling `#global-search-results` by the least amount
    /// that shows the row with a margin so the focus ring never clips at the
    /// viewport edge. Follows the animated scroll spring the rest of the
    /// shell uses; `search_scroll_child_index` maps the selection to the row.
    fn scroll_search_selection_into_view(&mut self, columns: usize) {
        let handle = self.global_search.scroll.clone();
        let Some(selected) = self.global_search.selected else {
            // Back at the search input: show the top of the list.
            self.reset_search_scroll();
            return;
        };
        if selected.group == 0 && selected.item < columns {
            // Row 0 of the first group: return to the very top so the first
            // group header stays visible above the row.
            self.retarget_scroll(SEARCH_SCROLL_SPRING, handle, point(px(0.0), px(0.0)));
            return;
        }
        let lengths: Vec<usize> = self
            .global_search
            .cached_groups
            .iter()
            .map(|group| group.items.len())
            .collect();
        let leading = self.global_search.tmdb_loading as usize
            + self.global_search.tmdb_error.is_some() as usize;
        let index = search_scroll_child_index(selected, &lengths, columns, leading);
        let bounds = handle.bounds();
        let offset = handle.offset();
        let margin = px(36.0);
        let to = handle.bounds_for_item(index).map(|child| {
            let y = crate::layout::focus_axis_offset(
                bounds.top(),
                bounds.bottom(),
                child.top(),
                child.bottom(),
                child.size.height,
                offset.y,
                margin,
            );
            // gpui scroll offset: content shifts by +offset, so scrolling
            // down decreases y. Clamp to the scrollable range so the row
            // stays fully in view and the list never overshoots its ends.
            let max_y = handle.max_offset().y.max(px(0.0));
            point(px(0.0), y.clamp(-max_y, px(0.0)))
        });
        match to {
            Some(to) => self.retarget_scroll(SEARCH_SCROLL_SPRING, handle, to),
            // The row has not been laid out yet; fall back to the handle's
            // immediate prepaint scroll.
            None => handle.scroll_to_item(index),
        }
    }

    /// Queue tile-artwork requests for every search result so the cards can
    /// pick up posters/backdrops as they finish loading. Idempotent: cached
    /// requests (including failed ones) are not re-queued.
    #[cfg(target_os = "android")]
    pub(crate) fn prime_search_artwork(&mut self, window: &Window, cx: &mut Context<Self>) {
        let requests: Vec<crate::artwork::Request> = self
            .global_search
            .cached_groups
            .iter()
            .flat_map(|group| group.items.iter())
            .filter_map(search_artwork_request)
            .collect();
        for request in requests {
            if !self.android.media_artwork.contains(&request) {
                self.request_artwork(request, window, cx);
            }
        }
    }

    pub(crate) fn search_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        if let Some(menu) = &mut self.global_search.context_menu {
            match key {
                "up" => menu.selected = menu.selected.saturating_sub(1),
                "down" => {
                    if !menu.actions.is_empty() {
                        menu.selected = (menu.selected + 1).min(menu.actions.len() - 1);
                    }
                }
                "enter" => {
                    let selected = menu.selected;
                    self.activate_search_context_action(selected, window, cx);
                }
                "escape" => {
                    self.global_search.context_menu = None;
                }
                _ => return true,
            }
            cx.notify();
            return true;
        }

        let input_focused = self
            .global_search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);

        if input_focused && key != "down" && key != "escape" {
            return false;
        }

        // Android IMEs commit composed text without an `InputEvent::Change`,
        // so leaving the field (Down/Back) must sync the query for the TMDB
        // task and the live query gate to see what the user typed.
        if input_focused
            && matches!(key, "down" | "escape")
            && self.global_search_input.read(cx).value() != self.global_search.query
        {
            self.on_global_search_change(window, cx);
        }

        match key {
            "escape" => {
                self.cancel_long_press();
                self.press.cancel();
                if input_focused {
                    self.ensure_search_groups(cx);
                    let columns = self.search_columns(window);
                    self.global_search.enter_grid_from_input(columns);
                    self.scroll_search_selection_into_view(columns);
                    self.keyboard_focus.focus(window, cx);
                } else {
                    self.global_search.tmdb_task = None;
                    self.navigation.back();
                    self.scroll_to_focus();
                    self.keyboard_focus.focus(window, cx);
                    if self.navigation.route() == &Route::Home {
                        self.maybe_match_focused_media(window, cx);
                    }
                }
                cx.notify();
                true
            }
            "up" | "down" | "left" | "right" => {
                self.cancel_long_press();
                self.press.cancel();
                self.ensure_search_groups(cx);
                let columns = self.search_columns(window);
                match self.global_search.move_selection(key, columns) {
                    SearchMove::Results => self.keyboard_focus.focus(window, cx),
                    SearchMove::Input => self
                        .global_search_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx),
                }
                self.scroll_search_selection_into_view(columns);
                cx.notify();
                true
            }
            "enter" => {
                if !event.is_held
                    && self.press.begin(crate::PressTarget::Search)
                    && let Some(item) = self.selected_search_item(cx)
                {
                    self.schedule_long_press(window, cx, move |home, window, cx| {
                        if home.press.fire_long_press(&crate::PressTarget::Search)
                            && home.navigation.route() == &Route::Search
                        {
                            home.activate_search_item(item, true, window, cx);
                        }
                    });
                }
                true
            }
            _ => !input_focused,
        }
    }

    pub(crate) fn search_key_up(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(item) = self.selected_search_item(cx) {
            self.activate_search_item(item, false, window, cx);
        } else {
            self.global_search_input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
            cx.notify();
        }
        true
    }

    pub(crate) fn render_search(
        &mut self,
        window: &mut Window,
        live_accent: [f32; 3],
        live_glow: [f32; 3],
        route_entrance: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let accent = AmbientPalette::to_rgb_u32(live_accent);
        let _ = self.ensure_search_groups(cx);
        // Queue tile-artwork requests before the render tree borrows the
        // groups; lookups below are read-only peeks into the image cache.
        #[cfg(target_os = "android")]
        self.prime_search_artwork(window, cx);
        let columns = self.search_columns(window);
        let groups = &self.global_search.cached_groups;
        // Gate on the live field value: Android IME text can reach the input
        // without an `InputEvent::Change`, leaving `global_search.query` stale
        // until a commit path syncs it.
        let query_trimmed = self.global_search_input.read(cx).value().trim().to_owned();

        let body = if query_trimmed.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(div().text_size(rems(0.95)).text_color(rgb(0x9ca6b6)).child(
                    "Type or speak to search movies, TV shows, Watchlist, channels, and apps.",
                ))
                .into_any_element()
        } else if groups.is_empty() && self.global_search.tmdb_loading {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(rems(0.95))
                        .text_color(rgb(0x9ca6b6))
                        .child("Searching TMDB…"),
                )
                .into_any_element()
        } else if groups.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div().text_size(rems(0.95)).text_color(rgb(0x9ca6b6)).child(
                        self.global_search
                            .tmdb_error
                            .clone()
                            .unwrap_or_else(|| format!("No results for \"{query_trimmed}\".")),
                    ),
                )
                .into_any_element()
        } else {
            div()
                .id("global-search-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.global_search.scroll)
                .flex()
                .flex_col()
                // The direct children are flattened into one list — status
                // rows, then per group a header and one row per chunk — so
                // the scroll handle can target the selected card's row (see
                // `search_scroll_child_index`). Spacing matches the previous
                // nested layout: the container gap is the header-to-row
                // 0.55rem, rows add 0.2rem above (0.75rem between rows) and
                // headers add 0.55rem above unless first (1.1rem between
                // groups).
                .gap(rems(0.55))
                .when(self.global_search.tmdb_loading, |col| {
                    col.child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(rgb(0x9ca6b6))
                            .child("Searching TMDB…"),
                    )
                })
                .when_some(self.global_search.tmdb_error.as_ref(), |col, err| {
                    // An error row below the status row shares the group
                    // boundary spacing.
                    col.child(
                        div()
                            .when(self.global_search.tmdb_loading, |err| err.mt(rems(0.55)))
                            .text_size(rems(0.8125))
                            .text_color(rgb(0xe8a898))
                            .child(err.clone()),
                    )
                })
                .children({
                    // Build the flattened children eagerly: one header per
                    // group, then one row per chunk of `columns` cards, so
                    // the visual grid matches the 2D navigation model and
                    // the scroll handle can target the selected row.
                    let first_header =
                        !self.global_search.tmdb_loading && self.global_search.tmdb_error.is_none();
                    let mut children = Vec::new();
                    for (g_idx, group) in groups.iter().enumerate() {
                        let mut header = div()
                            .text_size(rems(0.75))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(accent))
                            .child(group.title);
                        if !(first_header && g_idx == 0) {
                            header = header.mt(rems(0.55));
                        }
                        children.push(header.into_any_element());
                        for (row, row_items) in group.items.chunks(columns).enumerate() {
                            let row_start = row * columns;
                            let mut row_div = div().flex().gap(rems(0.75));
                            for (i_in_row, item) in row_items.iter().enumerate() {
                                let i_idx = row_start + i_in_row;
                                let focused = self.global_search.selected
                                    == Some(SearchSelection {
                                        group: g_idx,
                                        item: i_idx,
                                    });
                                let card_el = self.render_search_card(item, focused, accent);
                                let label = match item {
                                    SearchResultItem::Tmdb { entry, .. } => entry.title.clone(),
                                    SearchResultItem::Channel { title, .. } => title.clone(),
                                    SearchResultItem::App { app } => app.label.clone(),
                                };
                                let item_for_click = item.clone();
                                row_div = row_div.child(
                                    div()
                                        .id(format!("search:{g_idx}:{i_idx}:{label}"))
                                        .role(gpui::Role::Button)
                                        .aria_label(label)
                                        .when(focused, |b| b.aria_active_descendant())
                                        .child(card_el)
                                        .on_click(cx.listener(move |home, _, window, cx| {
                                            home.global_search.selected = Some(SearchSelection {
                                                group: g_idx,
                                                item: i_idx,
                                            });
                                            home.activate_search_item(
                                                item_for_click.clone(),
                                                false,
                                                window,
                                                cx,
                                            );
                                        })),
                                );
                            }
                            if row > 0 {
                                row_div = row_div.mt(rems(0.2));
                            }
                            children.push(row_div.into_any_element());
                        }
                    }
                    children
                })
                .into_any_element()
        };

        let panel = settings::panel_surface(live_glow, self.preferences.glow, route_entrance)
            .flex()
            .flex_col()
            .gap(rems(1.1))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(rems(1.5))
                    .child(settings::panel_heading("Search"))
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(rgb(0x9ca6b6))
                            .child("Back to return  ·  Hold Select for options"),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(rems(36.0))
                    .child(Input::new(&self.global_search_input).cleanable(true)),
            )
            .child(body);

        if let Some(menu) = &self.global_search.context_menu {
            panel.child(
                settings::modal_scrim(1.0).child(
                    settings::modal_dialog_frame(24.0, 1.0)
                        .child(
                            div()
                                .text_size(rems(1.375))
                                .font_family(crate::theme::SERIF_FONT)
                                .text_color(rgb(0xf4f2ee))
                                .child(menu.title.clone()),
                        )
                        .children(menu.actions.iter().enumerate().map(|(idx, action)| {
                            let focused = idx == menu.selected;
                            let label = action.label();
                            modal_button(
                                label.clone(),
                                focused,
                                div()
                                    .w_full()
                                    .px(rems(0.95))
                                    .py(rems(0.65))
                                    .rounded(rems(0.5))
                                    .border_1()
                                    .border_color(rgba(if focused {
                                        0xeef3fbdd
                                    } else {
                                        0xffffff14
                                    }))
                                    .bg(if focused {
                                        rgba(0x283244f2)
                                    } else {
                                        rgba(0x161c26cc)
                                    })
                                    .text_size(rems(0.9))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf4f2ee))
                                    .child(label),
                                cx,
                                move |home, window, cx| {
                                    home.activate_search_context_action(idx, window, cx);
                                },
                            )
                        })),
                ),
            )
        } else {
            panel
        }
    }

    fn render_search_card(&self, item: &SearchResultItem, focused: bool, accent: u32) -> gpui::Div {
        let (title, subtitle, in_watchlist, hidden, app_icon) = match item {
            SearchResultItem::Tmdb {
                entry,
                in_watchlist,
                hidden,
            } => {
                let kind_label = match entry.kind {
                    screenroom_media::tmdb::Kind::Movie => "Movie",
                    screenroom_media::tmdb::Kind::Tv => "Series",
                };
                let sub = entry
                    .year
                    .map_or_else(|| kind_label.to_owned(), |y| format!("{kind_label} · {y}"));
                (entry.title.clone(), sub, *in_watchlist, *hidden, None)
            }
            SearchResultItem::Channel {
                title,
                subtitle,
                in_watchlist,
                hidden,
                ..
            } => (
                title.clone(),
                subtitle.clone(),
                *in_watchlist,
                *hidden,
                None,
            ),
            SearchResultItem::App { app } => (
                app.label.clone(),
                "App".to_owned(),
                false,
                false,
                self.app_artwork.get(&app.id).map(|a| a.image.clone()),
            ),
        };

        // Visual card: TMDB/listing artwork in a media-card tile, falling
        // back to the text card below while artwork loads or when absent.
        #[cfg(target_os = "android")]
        if let Some(image) = search_artwork_request(item)
            .and_then(|request| self.android.media_artwork.peek_image(&request))
        {
            return div()
                .relative()
                .flex_none()
                .w(rems(crate::layout::SEARCH_CARD_WIDTH_REM))
                .h(rems(crate::layout::card_height_rem(
                    crate::layout::SEARCH_CARD_WIDTH_REM,
                )))
                .rounded(rems(crate::layout::CARD_CORNER_RADIUS_REM))
                .overflow_hidden()
                .bg(rgb(0x181d26))
                .child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                // The RenderImage already carries the bottom gradient
                // scrim baked in by `tile_bake::bake_media_tile_bgra`;
                // painting another one here double-darkens the card.
                .when(in_watchlist || hidden, |card| {
                    card.child(
                        div()
                            .absolute()
                            .top(rems(0.45))
                            .left(rems(0.5))
                            .flex()
                            .gap(rems(0.35))
                            .when(in_watchlist, |badges| {
                                badges.child(search_badge("Watchlist", accent, true))
                            })
                            .when(hidden, |badges| {
                                badges.child(search_badge("Hidden", 0x9ca6b6, false))
                            }),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .bottom(rems(0.55))
                        .left(rems(0.625))
                        .right(rems(0.625))
                        .flex()
                        .flex_col()
                        .gap(rems(0.15))
                        .child(
                            div()
                                .truncate()
                                .text_size(rems(0.875))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xf0e9de))
                                .child(title),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(rems(0.7))
                                .text_color(rgb(0x9ca6b6))
                                .child(subtitle),
                        ),
                )
                .when(focused, |card| {
                    card.child(focus_ring(crate::layout::CARD_CORNER_RADIUS_REM, 1.0))
                });
        }

        let face = div()
            .w(rems(crate::layout::SEARCH_CARD_WIDTH_REM))
            .min_h(rems(4.5))
            .p(rems(0.85))
            .rounded(rems(0.625))
            .border_1()
            .border_color(rgba(if focused { 0xeef3fbdd } else { 0xffffff14 }))
            .bg(if focused {
                rgba(0x242e3ee8)
            } else {
                rgba(0x141a24cc)
            })
            .flex()
            .items_center()
            .gap(rems(0.75))
            .when_some(app_icon, |card, icon| {
                card.child(img(icon).size(rems(2.1)).flex_none())
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(rems(0.22))
                    .child(
                        div()
                            .truncate()
                            .text_size(rems(0.9))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if focused { 0xf8f6f2 } else { 0xe4e9f2 }))
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(rems(0.75))
                            .text_color(rgb(0x9ca6b6))
                            .child(subtitle),
                    )
                    .when(in_watchlist || hidden, |col| {
                        col.child(
                            div()
                                .flex()
                                .gap(rems(0.35))
                                .pt(rems(0.15))
                                .when(in_watchlist, |badges| {
                                    badges.child(search_badge("Watchlist", accent, true))
                                })
                                .when(hidden, |badges| {
                                    badges.child(search_badge("Hidden", 0x9ca6b6, false))
                                }),
                        )
                    }),
            );

        face.when(focused, |card| card.child(focus_ring(0.625, 1.0)))
    }
}

fn search_badge(label: &str, color: u32, highlighted: bool) -> gpui::Div {
    div()
        .px(rems(0.45))
        .py(rems(0.1))
        .rounded_full()
        .border_1()
        .border_color(rgba(if highlighted { 0xffffff28 } else { 0xffffff18 }))
        .bg(if highlighted {
            rgba(0xffffff1a)
        } else {
            rgba(0x0b0f16aa)
        })
        .text_size(rems(0.6875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use screenroom_core::rows::ChannelKey;
    use screenroom_core::tv_listings::{CatalogKind, ListingSource};
    use screenroom_media::tmdb::Kind;

    #[test]
    fn search_groups_include_hidden_items_and_deduplicate_watchlist_listings() {
        let mut prefs = crate::preferences::Preferences::default();
        prefs.hide_media(MediaKey::tmdb(CatalogKind::Movie, 693134));

        let listing = Listing {
            id: "tv:smarttube:1".into(),
            package: "org.smarttube.stable".into(),
            publisher: "SmartTube".into(),
            source: ListingSource::Channel(ChannelKey::by_display_name(
                "org.smarttube.stable",
                "Recommended",
            )),
            channel_name: Some("Recommended".into()),
            title: "Dune Soundtrack".into(),
            artwork: None,
            description: None,
            intent: Some("https://youtu.be/Way9Dexny3w".into()),
            played: None,
            progress: None,
            hero_artwork: Vec::new(),
            catalog_kind: None,
            release_year: None,
            season: None,
            episode: None,
            episode_title: None,
            content_rating: None,
        };
        prefs.add_to_watchlist(WatchlistItem::from_listing(&listing, 100, None));

        let mut listings = std::collections::BTreeMap::new();
        listings.insert(listing.id.clone(), listing);

        let tmdb_results = vec![Entry {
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
        }];
        let apps = vec![TvApp {
            id: "com.dune.app".into(),
            label: "Dune Player".into(),
        }];

        let groups =
            collect_search_groups("dune", &tmdb_results, &prefs, &listings, apps, |_| true);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].title, "MOVIES & TV");
        assert!(matches!(
            &groups[0].items[0],
            SearchResultItem::Tmdb { hidden: true, .. }
        ));
        assert_eq!(groups[1].title, "WATCHLIST, CONTINUE WATCHING & CHANNELS");
        // Deduplicated: Watchlist + Listing share the same YouTube MediaKey.
        assert_eq!(groups[1].items.len(), 1);
        assert_eq!(groups[2].title, "INSTALLED APPS");
    }

    #[test]
    fn search_dpad_navigation_moves_between_input_and_groups() {
        let lengths = [7, 4];
        let columns = 3;
        assert_eq!(move_search_selection(None, &lengths, "up", columns), None);
        let first = move_search_selection(None, &lengths, "down", columns);
        assert_eq!(first, Some(SearchSelection { group: 0, item: 0 }));

        // Right walks the first visual row, then down drops a full row of
        // three within the same group.
        let right = move_search_selection(first, &lengths, "right", columns);
        assert_eq!(right, Some(SearchSelection { group: 0, item: 1 }));
        let down = move_search_selection(right, &lengths, "down", columns);
        assert_eq!(down, Some(SearchSelection { group: 0, item: 4 }));

        // Row 2 only holds item 6 (column 0), so Down from (0,4) clamps
        // into the short last row (drawer semantics) instead of skipping
        // it, and Down from (0,6) crosses into the next group at the same
        // column.
        let down = move_search_selection(down, &lengths, "down", columns);
        assert_eq!(down, Some(SearchSelection { group: 0, item: 6 }));
        let down = move_search_selection(down, &lengths, "down", columns);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 0 }));

        // Up walks back into the previous group's short last row, clamped to
        // its length, then up the full rows and finally to the input.
        let up = move_search_selection(down, &lengths, "up", columns);
        assert_eq!(up, Some(SearchSelection { group: 0, item: 6 }));
        let up = move_search_selection(up, &lengths, "up", columns);
        assert_eq!(up, Some(SearchSelection { group: 0, item: 3 }));
        let up = move_search_selection(up, &lengths, "up", columns);
        assert_eq!(up, Some(SearchSelection { group: 0, item: 0 }));
        assert_eq!(move_search_selection(up, &lengths, "up", columns), None);

        // Down at the last group: (1,0) still has a short last row below,
        // so Down clamps to its last item; from there Down stays put.
        let down = move_search_selection(down, &lengths, "down", columns);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 3 }));
        assert_eq!(
            move_search_selection(down, &lengths, "down", columns),
            Some(SearchSelection { group: 1, item: 3 })
        );
        let right = move_search_selection(
            Some(SearchSelection { group: 1, item: 0 }),
            &lengths,
            "right",
            columns,
        );
        assert_eq!(right, Some(SearchSelection { group: 1, item: 1 }));
        let right = move_search_selection(right, &lengths, "right", columns);
        assert_eq!(right, Some(SearchSelection { group: 1, item: 2 }));
        assert_eq!(
            move_search_selection(right, &lengths, "right", columns),
            Some(SearchSelection { group: 1, item: 3 })
        );
    }

    #[test]
    fn search_dpad_down_reaches_short_last_row_of_last_group() {
        // 4 results in a 3-column grid as the only (last) group: the last
        // row holds one card. Down from columns 1 and 2 must reach it
        // instead of skipping it, and the last item must be reachable by
        // Down alone.
        let lengths = [4];
        let columns = 3;
        let down = move_search_selection(
            Some(SearchSelection { group: 0, item: 1 }),
            &lengths,
            "down",
            columns,
        );
        assert_eq!(down, Some(SearchSelection { group: 0, item: 3 }));
        let down = move_search_selection(
            Some(SearchSelection { group: 0, item: 2 }),
            &lengths,
            "down",
            columns,
        );
        assert_eq!(down, Some(SearchSelection { group: 0, item: 3 }));
        // No group below: the last item stays put.
        assert_eq!(
            move_search_selection(down, &lengths, "down", columns),
            Some(SearchSelection { group: 0, item: 3 })
        );

        // With a group below, Down clamps into the short last row first and
        // only crosses groups once that row is exhausted.
        let lengths = [4, 5];
        let down = move_search_selection(
            Some(SearchSelection { group: 0, item: 1 }),
            &lengths,
            "down",
            columns,
        );
        assert_eq!(down, Some(SearchSelection { group: 0, item: 3 }));
        let down = move_search_selection(down, &lengths, "down", columns);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 0 }));
        let down = move_search_selection(down, &lengths, "down", columns);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 3 }));
        // No group below: the short last row's end stays put, and its final
        // card is one Right away.
        assert_eq!(
            move_search_selection(down, &lengths, "down", columns),
            Some(SearchSelection { group: 1, item: 3 })
        );
        let right = move_search_selection(down, &lengths, "right", columns);
        assert_eq!(right, Some(SearchSelection { group: 1, item: 4 }));
    }

    #[test]
    fn search_state_resets_selection_and_scroll_for_new_query() {
        let mut state = SearchState::default();
        state.selected = Some(SearchSelection { group: 1, item: 4 });
        state.scroll.set_offset(point(px(0.0), px(-240.0)));

        state.reset_scroll_for_new_query();

        assert_eq!(state.selected, None);
        assert_eq!(state.scroll.offset(), point(px(0.0), px(0.0)));
    }

    #[test]
    fn search_dpad_navigation_handles_single_column_groups() {
        let lengths = [2, 3];
        // A one-column grid behaves like the per-item row list it renders.
        let first = move_search_selection(None, &lengths, "down", 1);
        assert_eq!(first, Some(SearchSelection { group: 0, item: 0 }));
        let down = move_search_selection(first, &lengths, "down", 1);
        assert_eq!(down, Some(SearchSelection { group: 0, item: 1 }));
        let down = move_search_selection(down, &lengths, "down", 1);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 0 }));
        let down = move_search_selection(down, &lengths, "down", 1);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 1 }));
        let down = move_search_selection(down, &lengths, "down", 1);
        assert_eq!(down, Some(SearchSelection { group: 1, item: 2 }));
        assert_eq!(
            move_search_selection(down, &lengths, "down", 1),
            Some(SearchSelection { group: 1, item: 2 })
        );
        let up = move_search_selection(down, &lengths, "up", 1);
        assert_eq!(up, Some(SearchSelection { group: 1, item: 1 }));
        let up = move_search_selection(up, &lengths, "up", 1);
        assert_eq!(up, Some(SearchSelection { group: 1, item: 0 }));
        let up = move_search_selection(up, &lengths, "up", 1);
        assert_eq!(up, Some(SearchSelection { group: 0, item: 1 }));
        let up = move_search_selection(up, &lengths, "up", 1);
        assert_eq!(up, Some(SearchSelection { group: 0, item: 0 }));
        assert_eq!(move_search_selection(up, &lengths, "up", 1), None);
    }

    #[test]
    fn search_state_clamps_selection_after_grid_rebuild() {
        fn app_item(id: &str) -> SearchResultItem {
            SearchResultItem::App {
                app: TvApp {
                    id: id.into(),
                    label: id.into(),
                },
            }
        }

        let mut state = SearchState::default();
        state.cached_groups = vec![
            SearchGroup {
                title: "A",
                items: vec![app_item("a1"), app_item("a2")],
            },
            SearchGroup {
                title: "B",
                items: vec![app_item("b1"), app_item("b2"), app_item("b3")],
            },
        ];
        state.selected = Some(SearchSelection { group: 1, item: 2 });

        // Async TMDB results arrive after the user selected into the local
        // results and rebuild the grid to a single shorter group: the stale
        // selection must clamp into the grid, not panic or silently vanish.
        state.cached_groups = vec![SearchGroup {
            title: "MOVIES & TV",
            items: vec![app_item("a1")],
        }];
        state.clamp_selection();
        assert_eq!(state.selected, Some(SearchSelection { group: 0, item: 0 }));

        // Item out of bounds within a still-existing group keeps its row.
        state.cached_groups = vec![SearchGroup {
            title: "MOVIES & TV",
            items: vec![app_item("a1"), app_item("a2"), app_item("a3")],
        }];
        state.selected = Some(SearchSelection { group: 0, item: 9 });
        state.clamp_selection();
        assert_eq!(state.selected, Some(SearchSelection { group: 0, item: 2 }));

        // An in-bounds selection survives a rebuild untouched.
        state.selected = Some(SearchSelection { group: 0, item: 1 });
        state.clamp_selection();
        assert_eq!(state.selected, Some(SearchSelection { group: 0, item: 1 }));

        // Rebuilding to an empty result set has nothing to focus.
        state.cached_groups.clear();
        state.clamp_selection();
        assert_eq!(state.selected, None);
    }

    #[test]
    fn search_dpad_navigation_bounds_checks_stale_selection() {
        let lengths = [7, 2];
        let columns = 3;

        // Group index out of bounds (grid shrank above the selection):
        // Up used to index `group_lengths[sel.group - 1]` and panic. It must
        // clamp into the last group instead.
        let stale_group = Some(SearchSelection { group: 5, item: 0 });
        assert_eq!(
            move_search_selection(stale_group, &lengths, "up", columns),
            Some(SearchSelection { group: 0, item: 6 })
        );
        // Same for Down: clamp into the grid instead of panicking.
        assert_eq!(
            move_search_selection(stale_group, &lengths, "down", columns),
            Some(SearchSelection { group: 1, item: 0 })
        );

        // Item out of bounds used to move further out and silently lose
        // focus (Left saturated into the void). It must clamp first so the
        // step keeps focus on the grid.
        let stale_item = Some(SearchSelection { group: 0, item: 9 });
        assert_eq!(
            move_search_selection(stale_item, &lengths, "left", columns),
            Some(SearchSelection { group: 0, item: 5 })
        );
        assert_eq!(
            move_search_selection(stale_item, &lengths, "up", columns),
            Some(SearchSelection { group: 0, item: 3 })
        );

        // Empty grid: a stale selection has nothing to focus.
        assert_eq!(
            move_search_selection(stale_item, &[], "left", columns),
            None
        );
    }

    #[test]
    fn watchlist_search_hits_produce_tile_artwork_candidates() {
        // TMDB watchlist hit (no listing): the shared watchlist tile helper
        // resolves its banner-then-poster hierarchy to the best candidate.
        let tmdb_item = WatchlistItem::Tmdb {
            kind: CatalogKind::Movie,
            tmdb_id: 693134,
            title: "Dune: Part Two".into(),
            year: Some(2024),
            backdrop_path: None,
            card_backdrop_path: Some("/card.jpg".into()),
            poster_path: Some("/poster.jpg".into()),
            overview: None,
            saved_at: 100,
        };
        let candidates = channel_artwork_candidates(None, Some(&tmdb_item));
        assert_eq!(
            candidates,
            vec!["https://image.tmdb.org/t/p/w780/card.jpg".to_owned()]
        );

        // Channel watchlist hit: own artwork then hero artwork, matching the
        // tile order used for watchlist rows elsewhere.
        let channel_item = WatchlistItem::Channel {
            key: MediaKey::from_listing(
                &Listing {
                    id: "tv:plex:1".into(),
                    package: "tv.plex".into(),
                    publisher: "Plex".into(),
                    source: ListingSource::Channel(ChannelKey::by_display_name("tv.plex", "Live")),
                    channel_name: None,
                    title: "Plex Live".into(),
                    artwork: None,
                    description: None,
                    intent: None,
                    played: None,
                    progress: None,
                    hero_artwork: Vec::new(),
                    catalog_kind: None,
                    release_year: None,
                    season: None,
                    episode: None,
                    episode_title: None,
                    content_rating: None,
                },
                None,
            ),
            title: "Plex Live".into(),
            publisher: "Plex".into(),
            package: "tv.plex".into(),
            intent: None,
            artwork: Some("https://example.com/art.png".into()),
            hero_artwork: vec!["https://example.com/hero.png".into()],
            description: None,
            saved_at: 100,
            matched_tmdb_kind: None,
            matched_tmdb_id: None,
        };
        let candidates = channel_artwork_candidates(None, Some(&channel_item));
        assert_eq!(
            candidates,
            vec![
                "https://example.com/art.png".to_owned(),
                "https://example.com/hero.png".to_owned(),
            ]
        );

        // Neither listing nor watchlist item: no candidates.
        assert!(channel_artwork_candidates(None, None).is_empty());
    }

    #[test]
    fn search_scroll_child_index_maps_selection_to_flattened_row() {
        // Groups of 7 and 4 items at 3 columns: 3 visual rows, then 2. The
        // flattened child list is [header0, row0, row1, row2, header1,
        // row0, row1].
        let lengths = [7, 4];
        let columns = 3;
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 0, item: 0 }, &lengths, columns, 0),
            1
        );
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 0, item: 4 }, &lengths, columns, 0),
            2
        );
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 0, item: 6 }, &lengths, columns, 0),
            3
        );
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 1, item: 0 }, &lengths, columns, 0),
            5
        );
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 1, item: 3 }, &lengths, columns, 0),
            6
        );

        // A "Searching TMDB…" status row shifts every row down by one.
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 1, item: 3 }, &lengths, columns, 1),
            7
        );

        // One-column groups give every item its own row after the header.
        assert_eq!(
            search_scroll_child_index(SearchSelection { group: 1, item: 2 }, &[2, 3], 1, 0),
            6
        );
    }

    #[gpui::test]
    fn ime_preedit_syncs_via_observe_in_and_ignores_blink_ticks(cx: &mut gpui::TestAppContext) {
        use gpui::{Entity, EntityInputHandler, Render, Subscription};
        use gpui_kit::component::input::InputState;

        struct PreeditHarness {
            input: Entity<InputState>,
            synced_query: String,
            sync_count: usize,
            _observer: Subscription,
        }

        impl Render for PreeditHarness {
            fn render(
                &mut self,
                _window: &mut gpui::Window,
                _cx: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                gpui::div()
            }
        }

        cx.update(gpui_kit::init);
        let (harness, cx) = cx.add_window_view(|window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx));
            let observer =
                cx.observe_in(&input, window, |this: &mut PreeditHarness, input, _, cx| {
                    if *input.read(cx).text() == *this.synced_query {
                        return;
                    }
                    this.synced_query = input.read(cx).value().to_string();
                    this.sync_count += 1;
                });
            PreeditHarness {
                input,
                synced_query: String::new(),
                sync_count: 0,
                _observer: observer,
            }
        });

        let input = cx.update_entity(&harness, |h, _| h.input.clone());

        // Simulate Android Leanback IME composing text without InputEvent::Change.
        harness.update_in(cx, |_, window, cx| {
            input.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "du", Some(2..2), window, cx);
            });
        });
        cx.run_until_parked();
        cx.update_entity(&harness, |h, _| {
            assert_eq!(h.synced_query, "du");
            assert_eq!(h.sync_count, 1);
        });

        // Plain notify (e.g., cursor blink tick) must not re-sync or allocate.
        harness.update_in(cx, |_, _, cx| {
            input.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        cx.update_entity(&harness, |h, _| {
            assert_eq!(h.synced_query, "du");
            assert_eq!(h.sync_count, 1);
        });

        // Continuing IME composition updates the synced query.
        harness.update_in(cx, |_, window, cx| {
            input.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "dune", Some(4..4), window, cx);
            });
        });
        cx.run_until_parked();
        cx.update_entity(&harness, |h, _| {
            assert_eq!(h.synced_query, "dune");
            assert_eq!(h.sync_count, 2);
        });

        // Clearing preedit syncs back to empty.
        harness.update_in(cx, |_, window, cx| {
            input.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "", None, window, cx);
            });
        });
        cx.run_until_parked();
        cx.update_entity(&harness, |h, _| {
            assert_eq!(h.synced_query, "");
            assert_eq!(h.sync_count, 3);
        });
    }
}
