use std::collections::BTreeSet;
use std::time::Instant;

use gpui::{
    Context, Focusable, FontWeight, KeyDownEvent, ScrollHandle, Window, div, img, prelude::*, rems,
    rgb, rgba,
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
    /// One D-pad step through the result groups; `selected` updates in place
    /// and the result reports where keyboard focus belongs.
    pub(crate) fn move_selection(&mut self, direction: &str) -> SearchMove {
        let lengths: Vec<usize> = self.cached_groups.iter().map(|g| g.items.len()).collect();
        let next = move_search_selection(self.selected, &lengths, direction);
        self.selected = next;
        if next.is_some() {
            SearchMove::Results
        } else {
            SearchMove::Input
        }
    }

    /// Escape from the search input: select the first result of the first
    /// group, if any results are visible.
    pub(crate) fn enter_grid_from_input(&mut self) {
        let lengths: Vec<usize> = self.cached_groups.iter().map(|g| g.items.len()).collect();
        self.selected = move_search_selection(None, &lengths, "down");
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

pub(crate) fn move_search_selection(
    current: Option<SearchSelection>,
    group_lengths: &[usize],
    direction: &str,
) -> Option<SearchSelection> {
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
            if sel.group == 0 {
                None
            } else {
                let prev_group = sel.group - 1;
                let prev_len = group_lengths[prev_group];
                Some(SearchSelection {
                    group: prev_group,
                    item: sel.item.min(prev_len.saturating_sub(1)),
                })
            }
        }
        (Some(sel), "down") => {
            let next_group = sel.group + 1;
            if next_group < group_lengths.len() {
                let next_len = group_lengths[next_group];
                Some(SearchSelection {
                    group: next_group,
                    item: sel.item.min(next_len.saturating_sub(1)),
                })
            } else {
                Some(sel)
            }
        }
        (Some(sel), _) => Some(sel),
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
        self.global_search.scroll.scroll_to_item(0);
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
        let query = self.global_search_input.read(cx).value().to_string();
        if query == self.global_search.query {
            return;
        }
        self.global_search.query = query.clone();
        self.global_search.selected = None;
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
                    runtime
                        .spawn(async move {
                            let client = crate::catalog::tmdb_client()
                                .await
                                .map_err(str::to_owned)?
                                .ok_or_else(|| "TMDB access token is not configured".to_owned())?;
                            client
                                .search_multi(&q, 12)
                                .await
                                .map_err(|e| format!("TMDB search failed: {e}"))
                        })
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
                    self.global_search.enter_grid_from_input();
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
                match self.global_search.move_selection(key) {
                    SearchMove::Results => self.keyboard_focus.focus(window, cx),
                    SearchMove::Input => self
                        .global_search_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx),
                }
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
        live_accent: [f32; 3],
        live_glow: [f32; 3],
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let accent = AmbientPalette::to_rgb_u32(live_accent);
        let _ = self.ensure_search_groups(cx);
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
                .gap(rems(1.1))
                .when(self.global_search.tmdb_loading, |col| {
                    col.child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(rgb(0x9ca6b6))
                            .child("Searching TMDB…"),
                    )
                })
                .when_some(self.global_search.tmdb_error.as_ref(), |col, err| {
                    col.child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(rgb(0xe8a898))
                            .child(err.clone()),
                    )
                })
                .children(groups.iter().enumerate().map(|(g_idx, group)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(rems(0.55))
                        .child(
                            div()
                                .text_size(rems(0.75))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child(group.title),
                        )
                        .child(div().flex().flex_wrap().gap(rems(0.75)).children(
                            group.items.iter().enumerate().map(|(i_idx, item)| {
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
                                    }))
                            }),
                        ))
                }))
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

        let face = div()
            .w(rems(15.5))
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
        let lengths = [3, 2];
        assert_eq!(move_search_selection(None, &lengths, "up"), None);
        let first = move_search_selection(None, &lengths, "down");
        assert_eq!(first, Some(SearchSelection { group: 0, item: 0 }));

        let right = move_search_selection(first, &lengths, "right");
        assert_eq!(right, Some(SearchSelection { group: 0, item: 1 }));
        let down = move_search_selection(right, &lengths, "down");
        assert_eq!(down, Some(SearchSelection { group: 1, item: 1 }));
        let up = move_search_selection(down, &lengths, "up");
        assert_eq!(up, Some(SearchSelection { group: 0, item: 1 }));
        assert_eq!(move_search_selection(up, &lengths, "up"), None);
    }
}
