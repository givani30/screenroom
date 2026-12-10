use std::time::Instant;

use gpui::{Context, KeyDownEvent, Window, div, prelude::*, rems, rgb};
use screenroom_core::{
    color::AmbientPalette,
    launcher::{AppAction, app_actions},
    library::{MediaKey, WatchlistItem},
    navigation::{Focus, Route},
};

use crate::{Home, PressTarget, settings};

#[derive(Clone, Debug)]
pub(crate) enum MediaContextAction {
    Resume {
        id: String,
        publisher: String,
        is_continue: bool,
    },
    LaunchWatchlistChannel {
        id: String,
        publisher: String,
    },
    ViewDetails {
        id: String,
    },
    ToggleWatchlist {
        in_watchlist: bool,
        // Boxed: `WatchlistItem` dwarfs the other variants and this action is
        // cloned into every context-menu render.
        item: Option<Box<WatchlistItem>>,
        key: MediaKey,
    },
    ToggleHide {
        hidden: bool,
        key: MediaKey,
    },
    HideFromContinueWatching {
        id: String,
        played: Option<i64>,
    },
}

impl MediaContextAction {
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Resume {
                publisher,
                is_continue: true,
                ..
            } => format!("Resume in {publisher}"),
            Self::Resume {
                publisher,
                is_continue: false,
                ..
            } => format!("Watch in {publisher}"),
            Self::LaunchWatchlistChannel { publisher, .. } => format!("Watch in {publisher}"),
            Self::ViewDetails { .. } => "View details".into(),
            Self::ToggleWatchlist {
                in_watchlist: true, ..
            } => "Remove from Watchlist".into(),
            Self::ToggleWatchlist {
                in_watchlist: false,
                ..
            } => "Add to Watchlist".into(),
            Self::ToggleHide { hidden: true, .. } => "Unhide".into(),
            Self::ToggleHide { hidden: false, .. } => "Hide".into(),
            Self::HideFromContinueWatching { .. } => "Remove from Continue Watching".into(),
        }
    }
}

#[derive(Default)]
pub(crate) enum OverlayState {
    #[default]
    None,
    AppActions {
        selected: usize,
    },
    ContextActions {
        selected: usize,
    },
}

pub(crate) fn modal_button(
    label: impl Into<gpui::SharedString>,
    focused: bool,
    contents: impl IntoElement,
    cx: &Context<Home>,
    activate: impl Fn(&mut Home, &mut Window, &mut Context<Home>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let label = label.into();
    div()
        .id(label.clone())
        .flex_none()
        .role(gpui::Role::Button)
        .aria_label(label)
        .when(focused, |button| button.aria_active_descendant())
        .child(contents)
        .on_click(cx.listener(move |home, _, window, cx| activate(home, window, cx)))
}

impl Home {
    pub(crate) fn open_app_actions(&mut self, id: String, cx: &mut Context<Self>) {
        self.navigation.open(Route::AppActions(id));
        self.motion.route_transition = Some(Instant::now());
        self.overlay = OverlayState::AppActions { selected: 0 };
        cx.notify();
    }

    pub(crate) fn open_context_actions(&mut self, origin: Focus, cx: &mut Context<Self>) {
        self.navigation.open(Route::ContextActions(origin));
        self.motion.route_transition = Some(Instant::now());
        self.overlay = OverlayState::ContextActions { selected: 0 };
        cx.notify();
    }

    pub(crate) fn media_context_actions(&self, origin: &Focus) -> Vec<MediaContextAction> {
        let Focus::Shelf {
            row,
            item: Some(id),
        } = origin
        else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if let Some(wl_item) = self.watchlist_item_by_id(id) {
            let key = wl_item.media_key();
            match wl_item {
                WatchlistItem::Tmdb { .. } => {
                    actions.push(MediaContextAction::ViewDetails { id: id.clone() });
                }
                WatchlistItem::Channel { publisher, .. } => {
                    actions.push(MediaContextAction::LaunchWatchlistChannel {
                        id: id.clone(),
                        publisher: publisher.clone(),
                    });
                    if wl_item.tmdb_ref().is_some() {
                        actions.push(MediaContextAction::ViewDetails { id: id.clone() });
                    }
                }
            }
            actions.push(MediaContextAction::ToggleWatchlist {
                in_watchlist: true,
                item: None,
                key: key.clone(),
            });
            actions.push(MediaContextAction::ToggleHide { hidden: false, key });
            return actions;
        }
        if let Some(listing) = self.listings.entries.get(id) {
            let is_continue = self.shelves.row_metadata.get(row).is_some_and(|meta| {
                matches!(
                    meta.kind,
                    crate::ShelfRowKind::WatchNext
                        | crate::ShelfRowKind::AppChannel { is_continue: true }
                )
            });
            actions.push(MediaContextAction::Resume {
                id: id.clone(),
                publisher: listing.publisher.clone(),
                is_continue,
            });
            #[cfg(target_os = "android")]
            if self.catalog.matched_artwork(id).is_some() {
                actions.push(MediaContextAction::ViewDetails { id: id.clone() });
            }
            if is_continue {
                actions.push(MediaContextAction::HideFromContinueWatching {
                    id: id.clone(),
                    played: listing.played,
                });
            } else {
                #[cfg(target_os = "android")]
                let matched_tmdb = self
                    .catalog
                    .matched_artwork(id)
                    .map(|e| (crate::kind_to_catalog(e.kind), e.id));
                #[cfg(not(target_os = "android"))]
                let matched_tmdb = None;
                let key = MediaKey::from_listing(listing, matched_tmdb);
                let in_watchlist = self
                    .preferences
                    .is_listing_in_watchlist(listing, matched_tmdb);
                let hidden = self
                    .preferences
                    .is_listing_media_hidden(listing, matched_tmdb);
                actions.push(MediaContextAction::ToggleWatchlist {
                    in_watchlist,
                    item: (!in_watchlist).then(|| {
                        Box::new(WatchlistItem::from_listing(
                            listing,
                            crate::now_unix_secs(),
                            matched_tmdb,
                        ))
                    }),
                    key: key.clone(),
                });
                actions.push(MediaContextAction::ToggleHide { hidden, key });
            }
            return actions;
        }
        if let Some(entry) = self.catalog.entry(id) {
            actions.push(MediaContextAction::ViewDetails { id: id.clone() });
            let key = MediaKey::tmdb(crate::kind_to_catalog(entry.kind), entry.id);
            let in_watchlist = self.preferences.is_in_watchlist(&key);
            let hidden = self.preferences.is_media_hidden(&key);
            actions.push(MediaContextAction::ToggleWatchlist {
                in_watchlist,
                item: (!in_watchlist).then(|| {
                    Box::new(crate::watchlist_item_from_entry(
                        entry,
                        crate::now_unix_secs(),
                    ))
                }),
                key: key.clone(),
            });
            actions.push(MediaContextAction::ToggleHide { hidden, key });
        }
        actions
    }

    pub(crate) fn activate_media_context_action(
        &mut self,
        origin: &Focus,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let actions = self.media_context_actions(origin);
        let Some(action) = actions.get(index).cloned() else {
            self.overlay = OverlayState::None;
            self.navigation.back();
            self.maybe_match_focused_media(window, cx);
            cx.notify();
            return;
        };
        self.overlay = OverlayState::None;
        self.navigation.back();
        match action {
            MediaContextAction::Resume { id, .. } => {
                if let Some(_listing) = self.listings.entries.get(&id) {
                    #[cfg(target_os = "android")]
                    crate::android::launch_listing(_listing);
                    #[cfg(target_os = "linux")]
                    log::info!("Resume fixture listing {id}");
                }
                self.maybe_match_focused_media(window, cx);
            }
            MediaContextAction::LaunchWatchlistChannel { id, .. } => {
                if let Some(wl_item) = self.watchlist_item_by_id(&id).cloned()
                    && let WatchlistItem::Channel {
                        package,
                        intent: _intent,
                        title: _title,
                        ..
                    } = &wl_item
                {
                    #[cfg(target_os = "android")]
                    if _intent.is_some()
                        && let Some(listing) = crate::listing_from_watchlist_channel(&wl_item)
                    {
                        crate::android::launch_listing(&listing);
                    } else {
                        crate::android::launch_app(package);
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        let _ = package;
                        log::info!("Launch watchlist channel item {_title} ({package})");
                    }
                }
                self.maybe_match_focused_media(window, cx);
            }
            MediaContextAction::ViewDetails { id } => {
                if let Some(entry) = self.catalog.entry(&id).cloned() {
                    self.open_catalog_details(id, entry, None, window, cx);
                } else if let Some(wl_item) = self.watchlist_item_by_id(&id).cloned()
                    && let Some((tmdb_id, entry)) = self.resolve_watchlist_tmdb_entry(&wl_item)
                {
                    self.open_catalog_details(tmdb_id, entry, None, window, cx);
                } else {
                    #[cfg(target_os = "android")]
                    if let Some(entry) = self.catalog.matched_artwork(&id).cloned() {
                        let listing = self.listings.entries.get(&id).map(|item| {
                            (
                                item.id.clone(),
                                item.publisher.clone(),
                                item.package.clone(),
                            )
                        });
                        self.open_catalog_details(id, entry, listing, window, cx);
                    }
                }
            }
            MediaContextAction::ToggleWatchlist {
                in_watchlist,
                item,
                key,
            } => {
                if in_watchlist {
                    self.preferences.remove_from_watchlist(&key);
                } else if let Some(item) = item {
                    self.preferences.add_to_watchlist(*item);
                }
                self.apply_library(window, cx);
                self.maybe_match_focused_media(window, cx);
            }
            MediaContextAction::ToggleHide { hidden, key } => {
                if hidden {
                    self.preferences.unhide_media(&key);
                } else {
                    self.preferences.hide_media(key);
                }
                self.apply_library(window, cx);
                self.maybe_match_focused_media(window, cx);
            }
            MediaContextAction::HideFromContinueWatching { id, played } => {
                self.preferences.hide_listing(id, played);
                self.apply_preferences(window, cx);
                self.maybe_match_focused_media(window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn overlay_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        if let Route::AppActions(id) = self.navigation.route() {
            match key {
                "up" | "down" => {
                    let last = app_actions(self.launcher.is_pinned(id)).len() - 1;
                    let selected = match &self.overlay {
                        OverlayState::AppActions { selected } => *selected,
                        _ => 0,
                    };
                    let next = if key == "up" {
                        selected.saturating_sub(1)
                    } else {
                        (selected + 1).min(last)
                    };
                    self.overlay = OverlayState::AppActions { selected: next };
                    self.press.cancel();
                }
                "enter" => {
                    if !event.is_held {
                        self.press
                            .ensure(PressTarget::Home(self.navigation.focus().clone()));
                    }
                }
                "escape" => {
                    self.press.cancel();
                    self.overlay = OverlayState::None;
                    self.navigation.back();
                    self.scroll_to_focus();
                    if self.navigation.route() == &Route::Home {
                        self.maybe_match_focused_media(window, cx);
                    }
                }
                _ => return true,
            }
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        if let Route::ContextActions(origin) = self.navigation.route().clone() {
            let options = self.media_context_actions(&origin);
            match key {
                "up" | "down" if !options.is_empty() => {
                    let last = options.len() - 1;
                    let selected = match &self.overlay {
                        OverlayState::ContextActions { selected } => *selected,
                        _ => 0,
                    };
                    let next = if key == "up" {
                        selected.saturating_sub(1)
                    } else {
                        (selected + 1).min(last)
                    };
                    self.overlay = OverlayState::ContextActions { selected: next };
                    self.press.cancel();
                }
                "enter" => {
                    if !event.is_held {
                        self.press
                            .ensure(PressTarget::Home(self.navigation.focus().clone()));
                    }
                }
                "escape" => {
                    self.press.cancel();
                    self.overlay = OverlayState::None;
                    self.navigation.back();
                    self.scroll_to_focus();
                    if self.navigation.route() == &Route::Home {
                        self.maybe_match_focused_media(window, cx);
                    }
                }
                _ => return true,
            }
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        false
    }

    pub(crate) fn activate_overlay_pressed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Route::AppActions(id) = self.navigation.route() {
            if matches!(self.press.release(), Some(PressTarget::Home(_)))
                && self.launcher.app(id).is_some()
            {
                let id = id.clone();
                let pinned = self.launcher.is_pinned(&id);
                let selected = match &self.overlay {
                    OverlayState::AppActions { selected } => *selected,
                    _ => 0,
                };
                if app_actions(pinned)
                    .get(selected)
                    .is_some_and(|action| *action == AppAction::Move)
                {
                    self.navigation.back();
                    self.overlay = OverlayState::None;
                    self.open_settings(
                        screenroom_core::settings::SettingsSection::Favorites,
                        true,
                        cx,
                    );
                    self.enter_favorites_move_mode(&id, cx);
                    cx.notify();
                    cx.stop_propagation();
                    return true;
                }
                self.overlay = OverlayState::None;
                self.navigation.back();
                self.launcher.set_pinned(&id, !pinned);
                self.save_favorites(cx);
                self.scroll_to_focus();
                if self.navigation.route() == &Route::Home {
                    self.maybe_match_focused_media(window, cx);
                }
                cx.notify();
            }
            cx.stop_propagation();
            return true;
        }
        if let Route::ContextActions(origin) = self.navigation.route().clone() {
            if matches!(self.press.release(), Some(PressTarget::Home(_))) {
                let index = match &self.overlay {
                    OverlayState::ContextActions { selected } => *selected,
                    _ => 0,
                };
                self.activate_media_context_action(&origin, index, window, cx);
            }
            cx.stop_propagation();
            return true;
        }
        false
    }

    pub(crate) fn render_overlay(
        &self,
        live_accent: [f32; 3],
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        match self.navigation.route() {
            Route::AppActions(id) => {
                let selected = match &self.overlay {
                    OverlayState::AppActions { selected } => *selected,
                    _ => 0,
                };
                let pinned = self.launcher.is_pinned(id);
                let options: Vec<&str> = app_actions(pinned)
                    .iter()
                    .map(|action| action.label(pinned))
                    .collect();
                let title = self
                    .launcher
                    .app(id)
                    .map_or("App unavailable", |app| app.label.as_str())
                    .to_owned();
                Some(
                    settings::modal_scrim(route_entrance).child(
                        settings::modal_dialog_frame(24.0, route_entrance)
                            .child(
                                div()
                                    .pb(rems(0.25))
                                    .flex()
                                    .flex_col()
                                    .gap(rems(0.15))
                                    .child(
                                        div()
                                            .text_size(rems(0.7))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(AmbientPalette::to_rgb_u32(
                                                live_accent,
                                            )))
                                            .child("APP OPTIONS"),
                                    )
                                    .child(settings::panel_heading(&title)),
                            )
                            .when(self.launcher.app(id).is_some(), |panel| {
                                panel.children(options.iter().enumerate().map(|(index, label)| {
                                    let focused = index == selected;
                                    modal_button(
                                        *label,
                                        focused,
                                        settings::dialog_action_row(label, focused, None),
                                        cx,
                                        move |home, window, cx| {
                                            if matches!(
                                                home.navigation.route(),
                                                Route::AppActions(_)
                                            ) {
                                                home.overlay =
                                                    OverlayState::AppActions { selected: index };
                                                home.press.ensure(PressTarget::Home(
                                                    home.navigation.focus().clone(),
                                                ));
                                                home.activate_pressed(window, cx);
                                            }
                                        },
                                    )
                                }))
                            }),
                    ),
                )
            }
            Route::ContextActions(origin) => {
                let selected = match &self.overlay {
                    OverlayState::ContextActions { selected } => *selected,
                    _ => 0,
                };
                let origin = origin.clone();
                let options = self.media_context_actions(&origin);
                let (eyebrow, title) = match &origin {
                    Focus::Shelf { item: Some(id), .. } => {
                        if let Some(listing) = self.listings.entries.get(id) {
                            (listing.publisher.to_uppercase(), listing.title.clone())
                        } else if let Some(item) = self.watchlist_item_by_id(id) {
                            let eyebrow = match item {
                                WatchlistItem::Channel { publisher, .. } => {
                                    publisher.to_uppercase()
                                }
                                WatchlistItem::Tmdb { .. } => "WATCHLIST".to_owned(),
                            };
                            (eyebrow, item.title().to_owned())
                        } else {
                            let t = self
                                .catalog
                                .entry(id)
                                .map(|entry| entry.title.clone())
                                .unwrap_or_else(|| id.clone());
                            ("OPTIONS".into(), t)
                        }
                    }
                    _ => ("OPTIONS".into(), "Media".into()),
                };
                Some(
                    settings::modal_scrim(route_entrance).child(
                        settings::modal_dialog_frame(26.0, route_entrance)
                            .child(
                                div()
                                    .pb(rems(0.25))
                                    .flex()
                                    .flex_col()
                                    .gap(rems(0.15))
                                    .child(
                                        div()
                                            .text_size(rems(0.7))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(AmbientPalette::to_rgb_u32(
                                                live_accent,
                                            )))
                                            .child(eyebrow),
                                    )
                                    .child(settings::panel_heading(&title)),
                            )
                            .children(options.iter().enumerate().map(|(index, action)| {
                                let focused = index == selected;
                                let label = action.label();
                                let origin = origin.clone();
                                modal_button(
                                    label.clone(),
                                    focused,
                                    settings::dialog_action_row(&label, focused, None),
                                    cx,
                                    move |home, window, cx| {
                                        home.activate_media_context_action(
                                            &origin, index, window, cx,
                                        );
                                    },
                                )
                            })),
                    ),
                )
            }
            _ => None,
        }
    }
}
