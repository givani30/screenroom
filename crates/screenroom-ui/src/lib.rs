use std::{borrow::Cow, collections::BTreeMap, sync::Arc, time::Instant};

use gpui::{
    App, BoxShadow, Context, Entity, FocusHandle, Focusable, Hsla, Image, ImageFormat, ImageSource,
    KeyDownEvent, KeyUpEvent, ObjectFit, Pixels, Point, Render, ScrollHandle, Subscription, Window,
    WindowOptions, div, img, linear_color_stop, linear_gradient, point, prelude::*, px, rems, rgb,
    rgba,
};
use gpui_kit::component::{
    Root, Theme, ThemeMode,
    input::{Input, InputEvent, InputState},
};
use screenroom_core::color::AmbientPalette;
use screenroom_core::launcher::{AppAction, FavoriteOrder, Launcher, app_actions};
use screenroom_core::motion::{ColorLerp, MotionTokens, Spring1D, Spring2D, ease_out_cubic};
use screenroom_core::navigation::{Direction, Focus, HomeNavigation, Route, Shelf};
use screenroom_core::tv_listings::Listing;
#[cfg(target_os = "android")]
use screenroom_core::tv_listings::ShelfKind;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod artwork;
#[cfg(target_os = "android")]
mod catalog;
#[cfg(target_os = "linux")]
mod demo;
mod details_view;
mod hero;
mod hero_stage;
mod settings;
mod tile_bake;
#[cfg(target_os = "android")]
mod tmdb_token;

/// Shared async runtime for media artwork and catalog requests.
#[cfg(target_os = "android")]
pub(crate) static MEDIA_RUNTIME: std::sync::LazyLock<
    Result<tokio::runtime::Runtime, std::io::Error>,
> = std::sync::LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
});

struct AppArtwork {
    image: Arc<Image>,
    banner: bool,
}

fn same_image(left: &Option<ImageSource>, right: &Option<ImageSource>) -> bool {
    match (left, right) {
        (Some(ImageSource::Image(left)), Some(ImageSource::Image(right))) => {
            Arc::ptr_eq(left, right)
        }
        (Some(ImageSource::Render(left)), Some(ImageSource::Render(right))) => left.id == right.id,
        (None, None) => true,
        _ => false,
    }
}

/// Continuously retargetable scroll spring attached to a shelf or vertical list.
struct ScrollSpring {
    handle: ScrollHandle,
    spring: Spring2D,
}

/// Continuously retargetable focus elevation spring for a single Home target.
struct FocusElevation {
    focus: Focus,
    spring: Spring1D,
}

#[derive(Clone, Debug)]
enum MediaContextAction {
    Resume {
        id: String,
        publisher: &'static str,
        is_continue: bool,
    },
    ViewDetails {
        id: String,
    },
    HideFromContinueWatching {
        id: String,
        played: Option<i64>,
    },
}

impl MediaContextAction {
    fn label(&self) -> String {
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
            Self::ViewDetails { .. } => "View details".into(),
            Self::HideFromContinueWatching { .. } => "Remove from Continue Watching".into(),
        }
    }
}

struct Clock {
    use_24_hours: bool,
    label: gpui::SharedString,
    _timer: gpui::Task<()>,
}

impl Clock {
    fn new(cx: &mut Context<Self>) -> Self {
        use chrono::Timelike as _;

        let timer = cx.spawn(async move |clock, cx| {
            loop {
                let seconds = 60 - u64::from(chrono::Local::now().second());
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(seconds))
                    .await;
                if clock
                    .update(cx, |clock, cx| clock.update_label(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            use_24_hours: true,
            label: Self::label(true),
            _timer: timer,
        }
    }

    fn label(use_24_hours: bool) -> gpui::SharedString {
        chrono::Local::now()
            .format(if use_24_hours { "%H:%M" } else { "%-I:%M %p" })
            .to_string()
            .into()
    }

    fn update_label(&mut self, cx: &mut Context<Self>) {
        let label = Self::label(self.use_24_hours);
        if label != self.label {
            self.label = label;
            cx.notify();
        }
    }
}

impl Render for Clock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(self.label.clone())
    }
}

struct Home {
    keyboard_focus: FocusHandle,
    navigation: HomeNavigation,
    shelves: Vec<Shelf>,
    scroll: ScrollHandle,
    scroll_springs: BTreeMap<String, ScrollSpring>,
    shelf_viewport: Option<gpui::Size<gpui::Pixels>>,
    focus_springs: Vec<FocusElevation>,
    earth_palette: AmbientPalette,
    ambient_accent: ColorLerp,
    ambient_shadow: ColorLerp,
    #[cfg(target_os = "android")]
    artwork: ImageSource,
    hero_backdrop: Entity<hero::HeroBackdrop>,
    hero_stage: Entity<hero_stage::HeroStage>,
    #[cfg(target_os = "linux")]
    demo_heroes: BTreeMap<String, (ImageSource, AmbientPalette)>,
    #[cfg(target_os = "linux")]
    demo_tiles: BTreeMap<String, ImageSource>,
    #[cfg(target_os = "linux")]
    demo_catalog: BTreeMap<String, demo::DemoCatalogItem>,
    #[cfg(target_os = "linux")]
    demo_catalog_shelves: Vec<Shelf>,
    #[cfg(target_os = "android")]
    media_artwork: artwork::MediaArtwork,
    preferences: settings::Preferences,
    settings_select: settings::Control,
    settings_scroll: ScrollHandle,
    clock: Entity<Clock>,
    select_press: Option<(Instant, Focus)>,
    long_press_task: Option<gpui::Task<()>>,
    suppress_enter_until_up: bool,
    search: Entity<InputState>,
    launcher: Launcher,
    app_artwork: BTreeMap<String, AppArtwork>,
    drawer_selection: Option<String>,
    drawer_press: Option<(Instant, String)>,
    app_action: usize,
    context_action: usize,
    route_transition: Option<Instant>,
    #[cfg(target_os = "linux")]
    demo_details_action: usize,
    #[cfg(target_os = "linux")]
    demo_details_scroll: ScrollHandle,
    moving: Option<FavoriteOrder>,
    move_scroll: ScrollHandle,
    drawer_scroll: ScrollHandle,
    horizontal_scroll: BTreeMap<String, ScrollHandle>,
    shelf_cards: BTreeMap<String, BTreeMap<String, CachedShelfCard>>,
    shelf_card_frame: u64,
    listings: BTreeMap<String, Listing>,
    listing_shelves: Vec<Shelf>,
    #[cfg(target_os = "android")]
    loaded_preferences: bool,
    #[cfg(target_os = "android")]
    refresh: Option<gpui::Task<()>>,
    #[cfg(target_os = "android")]
    listings_refresh: Option<gpui::Task<()>>,
    #[cfg(target_os = "android")]
    catalog: catalog::Catalog,
    #[cfg(target_os = "android")]
    token_panel: tmdb_token::TokenPanel,
    #[cfg(target_os = "android")]
    home_status: Option<android::HomeStatus>,
    #[cfg(target_os = "android")]
    home_status_task: Option<gpui::Task<()>>,
    #[cfg(target_os = "android")]
    _host_events: gpui::Task<()>,
    _search_events: Subscription,
    _activation: Subscription,
}

impl Home {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shelves = vec![Shelf {
            id: "favorites".into(),
            items: Vec::new(),
            visible: true,
            show_empty_target: true,
        }];
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find installed apps"));
        let search_events = cx.subscribe_in(&search, window, |home, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                home.drawer_selection = None;
                home.drawer_press = None;
            }
            if matches!(event, InputEvent::PressEnter { .. }) && home.drawer_open() {
                home.drawer_selection = None;
                home.drawer_press = None;
                home.move_drawer_focus(Direction::Down, window, cx);
            }
            #[cfg(target_os = "android")]
            match event {
                InputEvent::Focus => gpui_mobile::show_keyboard(),
                InputEvent::Blur => gpui_mobile::hide_keyboard(),
                _ => {}
            }
            cx.notify();
        });
        let activation = cx.observe_window_activation(window, |home, window, _cx| {
            if !window.is_window_active() {
                home.cancel_long_press();
                home.suppress_enter_until_up = false;
                home.select_press = None;
                home.drawer_press = None;
            } else {
                #[cfg(target_os = "android")]
                {
                    if !home.loaded_preferences && home.refresh.is_none() {
                        home.refresh_apps(window, _cx);
                    }
                    home.refresh_listings(window, _cx);
                    home.refresh_catalog(window, _cx);
                }
            }
        });
        #[cfg(target_os = "android")]
        let host_events = cx.spawn_in(window, async move |home, cx| {
            let events = android::host_events();
            while let Ok(event) = events.recv().await {
                if cx
                    .update(|window, cx| {
                        let _ = home.update(cx, |home, cx| match event {
                            android::HostEvent::Home => {
                                home.catalog.close();
                                home.close_tmdb_token(window, cx);
                                home.navigation.home();
                                home.cancel_long_press();
                                home.suppress_enter_until_up = false;
                                home.select_press = None;
                                home.drawer_press = None;
                                home.keyboard_focus.focus(window, cx);
                                home.scroll_to_focus();
                                cx.notify();
                            }
                            android::HostEvent::AllApps => home.toggle_all_apps(window, cx),
                            android::HostEvent::PackagesChanged => home.refresh_apps(window, cx),
                            android::HostEvent::ListingsChanged => {
                                home.refresh_listings(window, cx)
                            }
                        });
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let earth_bytes =
            include_bytes!("../../../screenroom/app/src/main/res/drawable-nodpi/backdrop.jpg");
        #[cfg(target_os = "android")]
        let (fallback_artwork, earth_palette) = artwork::decode_earth(earth_bytes)
            .map(|(image, palette)| (ImageSource::Render(image), palette))
            .unwrap_or_else(|| {
                (
                    ImageSource::Image(Arc::new(Image::from_bytes(
                        ImageFormat::Jpeg,
                        earth_bytes.to_vec(),
                    ))),
                    AmbientPalette::neutral(),
                )
            });
        #[cfg(not(target_os = "android"))]
        let (fallback_artwork, earth_palette) = (
            ImageSource::Image(Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                earth_bytes.to_vec(),
            ))),
            AmbientPalette {
                accent: [0.48, 0.66, 0.86],
                glow_tint: [0.07, 0.12, 0.21],
                shadow: [0.02, 0.04, 0.08],
            },
        );
        let hero_backdrop =
            cx.new(|_| hero::HeroBackdrop::new(fallback_artwork.clone(), earth_palette));
        let hero_stage = cx.new(|_| hero_stage::HeroStage::new());
        let mut home = Self {
            keyboard_focus: cx.focus_handle(),
            navigation: HomeNavigation::new(shelves.clone()),
            shelves,
            scroll: ScrollHandle::new(),
            scroll_springs: BTreeMap::new(),
            shelf_viewport: None,
            focus_springs: Vec::new(),
            earth_palette,
            ambient_accent: ColorLerp::new(earth_palette.accent, MotionTokens::AMBIENT_COLOR),
            ambient_shadow: ColorLerp::new(earth_palette.shadow, MotionTokens::AMBIENT_COLOR),
            #[cfg(target_os = "android")]
            artwork: fallback_artwork.clone(),
            hero_backdrop,
            hero_stage,
            #[cfg(target_os = "linux")]
            demo_heroes: BTreeMap::new(),
            #[cfg(target_os = "linux")]
            demo_tiles: BTreeMap::new(),
            #[cfg(target_os = "linux")]
            demo_catalog: BTreeMap::new(),
            #[cfg(target_os = "linux")]
            demo_catalog_shelves: Vec::new(),
            #[cfg(target_os = "android")]
            media_artwork: artwork::MediaArtwork::default(),
            preferences: settings::Preferences::default(),
            settings_select: settings::Control::Favorites,
            settings_scroll: ScrollHandle::new(),
            clock: cx.new(Clock::new),
            select_press: None,
            long_press_task: None,
            suppress_enter_until_up: false,
            search,
            launcher: Launcher::default(),
            app_artwork: BTreeMap::new(),
            drawer_selection: None,
            drawer_press: None,
            app_action: 0,
            context_action: 0,
            route_transition: None,
            #[cfg(target_os = "linux")]
            demo_details_action: 0,
            #[cfg(target_os = "linux")]
            demo_details_scroll: ScrollHandle::new(),
            moving: None,
            move_scroll: ScrollHandle::new(),
            drawer_scroll: ScrollHandle::new(),
            horizontal_scroll: BTreeMap::new(),
            shelf_cards: BTreeMap::new(),
            shelf_card_frame: 0,
            listings: BTreeMap::new(),
            listing_shelves: Vec::new(),
            #[cfg(target_os = "android")]
            loaded_preferences: false,
            #[cfg(target_os = "android")]
            refresh: None,
            #[cfg(target_os = "android")]
            listings_refresh: None,
            #[cfg(target_os = "android")]
            catalog: catalog::Catalog::default(),
            #[cfg(target_os = "android")]
            token_panel: tmdb_token::TokenPanel::new(window, cx),
            #[cfg(target_os = "android")]
            home_status: None,
            #[cfg(target_os = "android")]
            home_status_task: None,
            #[cfg(target_os = "android")]
            _host_events: host_events,
            _search_events: search_events,
            _activation: activation,
        };
        #[cfg(target_os = "android")]
        {
            home.refresh_apps(window, cx);
            home.refresh_listings(window, cx);
            home.refresh_catalog(window, cx);
            if android::consume_pending_all_apps() {
                home.open_drawer(Route::AppDrawer, window, cx);
            }
        }
        #[cfg(target_os = "linux")]
        {
            use screenroom_core::launcher::TvApp;
            home.launcher.replace_apps(
                [
                    ("prime", "Prime Video"),
                    ("screenroom", "Screenroom"),
                    ("screenroom-preview", "Screenroom Preview"),
                    ("music", "Music"),
                    ("photos", "Photos"),
                    ("videos", "Videos"),
                ]
                .map(|(id, label)| TvApp {
                    id: id.into(),
                    label: label.into(),
                })
                .to_vec(),
            );
            demo::install(&mut home);
        }
        home.sync_shelves();
        home
    }

    #[cfg(target_os = "android")]
    fn refresh_apps(&mut self, window: &Window, cx: &mut Context<Self>) {
        let snapshot = cx
            .background_executor()
            .spawn(async { android::launcher_snapshot() });
        self.refresh = Some(
            cx.spawn_in(window, async move |home, cx| match snapshot.await {
                Ok(snapshot) => {
                    let _ = home.update(cx, |home, cx| {
                        home.refresh = None;
                        home.launcher.replace_apps(snapshot.apps);
                        home.app_artwork = snapshot.artwork;
                        if !home.loaded_preferences {
                            let favorites = snapshot.favorites.unwrap_or_else(default_favorites);
                            home.launcher.restore_favorites(favorites);
                            home.preferences = snapshot.settings;
                            home.loaded_preferences = true;
                        }
                        home.sync_shelves();
                        cx.notify();
                    });
                }
                Err(error) => {
                    let _ = home.update(cx, |home, _| home.refresh = None);
                    log::error!("Could not refresh installed apps: {error}");
                }
            }),
        );
    }

    #[cfg(target_os = "android")]
    fn refresh_listings(&mut self, window: &Window, cx: &mut Context<Self>) {
        let query = cx
            .background_executor()
            .spawn(async { android::tv_listings() });
        self.listings_refresh = Some(cx.spawn_in(
            window,
            async move |home, cx| match query.await {
                Ok(result) => {
                    let _ = home.update(cx, |home, cx| {
                        let listings = match result {
                            android::ListingsResult::Available(listings) => listings,
                            android::ListingsResult::PermissionDenied => Vec::new(),
                        };
                        if home.replace_listings(listings) {
                            home.sync_shelves();
                            cx.notify();
                        }
                    });
                }
                Err(error) => log::warn!("TV listings unavailable: {error}"),
            },
        ));
    }

    #[cfg(target_os = "android")]
    fn replace_listings(&mut self, listings: Vec<Listing>) -> bool {
        let shelves = [
            (ShelfKind::Stremio, "stremio"),
            (ShelfKind::WatchNext, "watch-next"),
            (ShelfKind::Recommended, "recommended"),
        ]
        .into_iter()
        .filter_map(|(kind, id)| {
            let items = listings
                .iter()
                .filter(|listing| listing.shelf == kind)
                .map(|listing| listing.id.clone())
                .collect::<Vec<_>>();
            (!items.is_empty()).then_some(Shelf {
                id: id.into(),
                items,
                visible: true,
                show_empty_target: false,
            })
        })
        .collect();
        let listings = listings
            .into_iter()
            .map(|listing| (listing.id.clone(), listing))
            .collect();
        if self.listings == listings && self.listing_shelves == shelves {
            return false;
        }
        self.listings = listings;
        self.listing_shelves = shelves;
        self.catalog.invalidate_artwork_matches();
        true
    }

    fn sync_shelves(&mut self) {
        #[cfg(target_os = "android")]
        self.media_artwork.invalidate_requests();
        let favorites = Shelf {
            id: "favorites".into(),
            items: self
                .launcher
                .visible_favorites()
                .map(|app| app.id.clone())
                .collect(),
            visible: true,
            show_empty_target: true,
        };
        let watch_next = self
            .listing_shelves
            .iter()
            .find(|row| row.id == "watch-next");
        let mut watched = watch_next
            .into_iter()
            .flat_map(|row| row.items.iter())
            .filter_map(|id| {
                self.listings
                    .get(id)
                    .filter(|item| !self.preferences.is_listing_hidden(&item.id, item.played))
                    .and_then(|item| item.played.map(|time| (id, time)))
            })
            .collect::<Vec<_>>();
        watched.sort_by_key(|(_, time)| std::cmp::Reverse(*time));
        let watched = (!watched.is_empty()).then(|| Shelf {
            id: "watch-next".into(),
            items: watched.into_iter().map(|(id, _)| id.clone()).collect(),
            visible: true,
            show_empty_target: false,
        });
        let discovery = self
            .listing_shelves
            .iter()
            .filter(|row| row.id == "recommended")
            .cloned();
        #[cfg(target_os = "android")]
        let discovery = discovery.chain(self.catalog.shelves());
        #[cfg(target_os = "linux")]
        let discovery = discovery.chain(self.demo_catalog_shelves.iter().cloned());
        let discovery = discovery.collect::<Vec<_>>();
        let discovery = self
            .preferences
            .discovery()
            .into_iter()
            .filter(|name| !self.preferences.hidden_rows.contains(*name))
            .filter_map(|name| {
                let id = match name {
                    "Trending Movies" => "trending-movies",
                    "Trending TV" => "trending-tv",
                    _ => "recommended",
                };
                discovery.iter().find(|row| row.id == id).cloned()
            });
        let stremio = self.listing_shelves.iter().filter(|row| row.id == "stremio").filter_map(|row| {
            let items: Vec<String> = row
                .items
                .iter()
                .filter(|id| {
                    self.listings.get(*id).is_some_and(|item| {
                        !self.preferences.is_listing_hidden(&item.id, item.played)
                    })
                })
                .cloned()
                .collect();
            (!items.is_empty()).then(|| Shelf {
                id: row.id.clone(),
                items,
                visible: row.visible,
                show_empty_target: row.show_empty_target,
            })
        });
        self.shelves = stremio
            .chain(watched)
            .filter(|_| !self.preferences.hidden_rows.contains(settings::WATCH))
            .chain([favorites])
            .chain(discovery)
            .collect();
        self.horizontal_scroll
            .retain(|id, _| self.shelves.iter().any(|row| &row.id == id));
        for shelf in &self.shelves {
            self.horizontal_scroll.entry(shelf.id.clone()).or_default();
        }
        self.navigation.replace_shelves(self.shelves.clone());
        self.scroll_to_focus();
    }

    fn save_favorites(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        {
            self.loaded_preferences = true;
            android::save_favorites(self.launcher.favorite_ids());
        }
        self.sync_shelves();
        cx.notify();
    }

    fn drawer_open(&self) -> bool {
        matches!(
            self.navigation.route(),
            Route::AppDrawer | Route::EditFavorites
        )
    }

    fn open_drawer(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer_press = None;
        self.drawer_scroll.scroll_to_item(0);
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.drawer_selection = self
            .launcher
            .matching_apps("")
            .next()
            .map(|app| app.id.clone());
        self.navigation.open(route);
        self.route_transition = Some(Instant::now());
        cx.notify();
    }

    fn drawer_columns(&self, window: &Window) -> usize {
        if self.navigation.route() == &Route::EditFavorites {
            return 1;
        }
        let rem = window.rem_size().as_f32();
        let available = window.viewport_size().width.as_f32() - rem * 5.5;
        ((available + rem * 0.95) / (rem * 9.8)).floor().max(1.0) as usize
    }

    fn move_drawer_focus(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.search.read(cx).value();
        let apps: Vec<_> = self.launcher.matching_apps(&query).collect();
        let index = self
            .drawer_selection
            .as_deref()
            .and_then(|id| apps.iter().position(|app| app.id == id));
        let columns = self.drawer_columns(window);
        let next = drawer_neighbor(index, direction, columns, apps.len());
        self.drawer_selection = next.map(|index| apps[index].id.clone());
        if let Some(index) = next {
            self.keyboard_focus.focus(window, cx);
            self.drawer_scroll.scroll_to_item(index / columns);
        } else {
            self.search.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn activate_drawer_selection(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.drawer_selection.clone() else {
            return;
        };
        let query = self.search.read(cx).value();
        if !self.launcher.matches(&query, &id) {
            return;
        }
        if self.navigation.route() == &Route::EditFavorites {
            self.navigation.open(Route::AppActions(id));
            self.route_transition = Some(Instant::now());
            self.app_action = 0;
            cx.notify();
        } else {
            #[cfg(target_os = "android")]
            android::launch_app(&id);
            #[cfg(target_os = "linux")]
            log::info!("Launch fixture app {id}");
        }
    }

    fn toggle_all_apps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_long_press();
        self.suppress_enter_until_up = false;
        self.select_press = None;
        self.drawer_press = None;
        if self.navigation.route() == &Route::AppDrawer {
            self.navigation.home();
            self.keyboard_focus.focus(window, cx);
            self.scroll_to_focus();
            cx.notify();
            return;
        }
        #[cfg(target_os = "android")]
        {
            self.catalog.close();
            self.close_tmdb_token(window, cx);
        }
        self.navigation.home();
        self.open_drawer(Route::AppDrawer, window, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "all_apps" {
            if !event.is_held {
                self.toggle_all_apps(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if key == "enter" && self.suppress_enter_until_up {
            cx.stop_propagation();
            return;
        }
        #[cfg(target_os = "android")]
        if self.navigation.route() == &Route::TmdbToken {
            if self.token_key(key, window, cx) {
                cx.stop_propagation();
            } else if key == "enter" && !event.is_held && !self.token_panel.editing() {
                self.select_press
                    .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
                cx.stop_propagation();
            }
            return;
        }
        if self.settings_controls().is_some() {
            if key != "enter" {
                self.settings_key(key, window, cx);
            } else if !event.is_held {
                self.select_press
                    .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
            }
            cx.stop_propagation();
            return;
        }
        if let Route::AppActions(id) = self.navigation.route() {
            match key {
                "up" | "down" => {
                    let last = app_actions(self.launcher.is_pinned(id)).len() - 1;
                    self.app_action = if key == "up" {
                        self.app_action.saturating_sub(1)
                    } else {
                        (self.app_action + 1).min(last)
                    };
                    self.select_press = None;
                }
                "enter" => {
                    if !event.is_held {
                        self.select_press
                            .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
                    }
                }
                "escape" => {
                    self.select_press = None;
                    self.navigation.back();
                    self.scroll_to_focus();
                }
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Route::MoveFavorite(id) = self.navigation.route() {
            let id = id.clone();
            match key {
                "left" | "right" => {
                    if let Some(order) = self.moving.as_mut() {
                        self.launcher.shift_favorite(order, &id, key == "right");
                        if let Some(position) = order.visible_position(&self.launcher, &id) {
                            self.move_scroll.scroll_to_item(position - 1);
                        }
                    }
                    self.select_press = None;
                }
                "enter" => {
                    if !event.is_held {
                        self.select_press
                            .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
                    }
                }
                "escape" => {
                    self.select_press = None;
                    self.moving = None;
                    self.navigation.back();
                    self.scroll_to_focus();
                }
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.drawer_open() {
            match key {
                "up" | "down" | "left" | "right" => {
                    if matches!(key, "left" | "right")
                        && self.search.read(cx).focus_handle(cx).is_focused(window)
                    {
                        return;
                    }
                    self.cancel_long_press();
                    self.drawer_press = None;
                    let direction = match key {
                        "up" => Direction::Up,
                        "down" => Direction::Down,
                        "left" => Direction::Left,
                        _ => Direction::Right,
                    };
                    self.move_drawer_focus(direction, window, cx);
                }
                "enter" => {
                    if self.search.read(cx).focus_handle(cx).is_focused(window) {
                        return;
                    }
                    if !event.is_held
                        && self.drawer_press.is_none()
                        && let Some(id) = self.drawer_selection.clone()
                    {
                        self.drawer_press = Some((Instant::now(), id.clone()));
                        self.schedule_long_press(window, cx, move |home, _window, cx| {
                            if home
                                .drawer_press
                                .take()
                                .is_some_and(|(_, pressed)| pressed == id)
                                && home.drawer_open()
                                && home.drawer_selection.as_ref() == Some(&id)
                                && home.launcher.matches(&home.search.read(cx).value(), &id)
                            {
                                home.suppress_enter_until_up = true;
                                home.navigation.open(Route::AppActions(id));
                                home.route_transition = Some(Instant::now());
                                home.app_action = 0;
                                cx.notify();
                            }
                        });
                    }
                }
                "escape" => {
                    self.cancel_long_press();
                    self.drawer_press = None;
                    if self.search.read(cx).focus_handle(cx).is_focused(window) {
                        self.move_drawer_focus(Direction::Down, window, cx);
                        self.keyboard_focus.focus(window, cx);
                    } else {
                        self.navigation.back();
                        self.keyboard_focus.focus(window, cx);
                    }
                    cx.notify();
                }
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if let Route::ContextActions(origin) = self.navigation.route().clone() {
            let options = self.media_context_actions(&origin);
            match key {
                "up" | "down" if !options.is_empty() => {
                    let last = options.len() - 1;
                    self.context_action = if key == "up" {
                        self.context_action.saturating_sub(1)
                    } else {
                        (self.context_action + 1).min(last)
                    };
                    self.select_press = None;
                }
                "enter" => {
                    if !event.is_held {
                        self.select_press
                            .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
                    }
                }
                "escape" => {
                    self.select_press = None;
                    self.navigation.back();
                    self.scroll_to_focus();
                }
                _ => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if matches!(self.navigation.route(), Route::Details(_))
            && matches!(key, "up" | "down" | "left" | "right")
        {
            self.select_press = None;
            #[cfg(target_os = "android")]
            self.catalog
                .move_details_focus(key, self.launcher.apps());
            #[cfg(target_os = "linux")]
            match key {
                "left" => self.demo_details_action = self.demo_details_action.saturating_sub(1),
                "right" => self.demo_details_action = (self.demo_details_action + 1).min(1),
                _ => {}
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "enter" {
            if !event.is_held && self.select_press.is_none() {
                let origin = self.navigation.focus().clone();
                self.select_press = Some((Instant::now(), origin.clone()));
                if self.navigation.route() == &Route::Home && matches!(origin, Focus::Shelf { .. }) {
                    self.schedule_long_press(window, cx, move |home, window, cx| {
                        if home
                            .select_press
                            .take()
                            .is_some_and(|(_, pressed)| pressed == origin)
                            && home.navigation.route() == &Route::Home
                            && home.navigation.focus() == &origin
                        {
                            home.suppress_enter_until_up = true;
                            home.activate_home_target(origin, true, window, cx);
                        }
                    });
                }
            }
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.navigation.back() {
            self.scroll_to_focus();
            #[cfg(target_os = "android")]
            self.catalog.close();
            self.cancel_long_press();
            self.select_press = None;
            self.keyboard_focus.focus(window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.navigation.route() != &Route::Home {
            cx.stop_propagation();
            return;
        }
        let direction = match key {
            "up" => Direction::Up,
            "down" => Direction::Down,
            "left" => Direction::Left,
            "right" => Direction::Right,
            _ => return,
        };
        self.cancel_long_press();
        self.select_press = None;
        let previous = self.navigation.focus().clone();
        if matches!(direction, Direction::Up | Direction::Down) {
            let rem = window.rem_size().as_f32().max(1.0);
            self.navigation
                .move_focus_vertical_spatial(direction, |row_id, index| {
                    let card_w = if row_id == "favorites" { 7.875 } else { 12.375 };
                    let stride = card_w + 0.875;
                    let scroll_x = self
                        .horizontal_scroll
                        .get(row_id)
                        .map_or(0.0, |handle| handle.offset().x.as_f32() / rem);
                    index as f32 * stride + card_w * 0.5 + scroll_x
                });
        } else {
            self.navigation.move_focus(direction);
        }
        if self.navigation.focus() != &previous {
            self.scroll_to_focus();
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn shelf_card_window(
        shelf: &Shelf,
        scroll: Option<&ScrollHandle>,
        window: &Window,
    ) -> (f32, std::ops::Range<usize>) {
        let card_width = if shelf.id == "favorites" {
            7.875
        } else {
            12.375
        };
        let row_width = (window.viewport_size().width - window.rem_size() * 4.5).max(px(0.0));
        let offset = scroll.map_or(px(0.0), |scroll| -scroll.offset().x);
        let stride = window.rem_size() * (card_width + 0.875);
        let first = ((offset / stride).floor() as usize).saturating_sub(2);
        let end = (((offset + row_width) / stride).ceil() as usize).saturating_add(2);
        (card_width, first..end)
    }

    fn scroll_to_focus(&mut self) {
        let index = match self.navigation.focus() {
            Focus::Toolbar | Focus::ToolbarSettings => Some(0),
            Focus::Shelf { row, .. } => self.shelves.iter().position(|shelf| shelf.id == *row),
        };
        if let Some(index) = index {
            let target = self
                .scroll
                .bounds_for_item(index)
                .map(|child| point(px(0.0), self.scroll.bounds().top() - child.top()));
            match target {
                Some(to) => {
                    self.retarget_scroll("vertical", self.scroll.clone(), to);
                }
                // The row has not been laid out yet; fall back to the handle's
                // immediate prepaint scroll.
                None => self.scroll.scroll_to_top_of_item(index),
            }
        }
        let horizontal = match self.navigation.focus() {
            Focus::Shelf {
                row,
                item: Some(item),
            } => Some((row.clone(), item.clone())),
            _ => None,
        };
        if let Some((row, item)) = horizontal
            && let Some(shelf) = self.shelves.iter().find(|shelf| shelf.id == row)
            && let Some(index) = shelf.items.iter().position(|id| *id == item)
            && let Some(scroll) = self.horizontal_scroll.get(&row)
        {
            let handle = scroll.clone();
            let bounds = handle.bounds();
            let offset = handle.offset();
            let margin = px(10.0);
            let to = handle.bounds_for_item(index).map(|child| {
                let x = if child.size.width + margin * 2.0 > bounds.size.width {
                    bounds.left() + margin - child.left()
                } else if child.left() + offset.x < bounds.left() + margin {
                    bounds.left() + margin - child.left()
                } else if child.right() + offset.x > bounds.right() - margin {
                    bounds.right() - margin - child.right()
                } else {
                    offset.x
                };
                point(x, offset.y)
            });
            match to {
                Some(to) => self.retarget_scroll(&row, handle, to),
                None => handle.scroll_to_item(index),
            }
        }
    }

    fn retarget_scroll(&mut self, key: &str, handle: ScrollHandle, to: Point<Pixels>) {
        let now = Instant::now();
        let current = handle.offset();
        let entry = self
            .scroll_springs
            .entry(key.to_owned())
            .or_insert_with(|| ScrollSpring {
                handle: handle.clone(),
                spring: Spring2D::scroll(current.x.as_f32(), current.y.as_f32()),
            });
        entry.handle = handle;
        entry
            .spring
            .retarget(to.x.as_f32(), to.y.as_f32(), now);
    }

    /// Advances active scroll springs, focus elevation springs, and ambient
    /// color transitions in one pass and returns whether another frame is due.
    fn advance_home_motion(
        &mut self,
        now: Instant,
        home_focus: Option<&Focus>,
        target_palette: AmbientPalette,
        reduce_motion: bool,
    ) -> bool {
        let mut animating = false;

        // 1. Retargetable shelf & vertical scroll springs.
        self.scroll_springs.retain(|_, scroll| {
            let (x, y) = scroll
                .spring
                .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
            scroll.handle.set_offset(point(px(x), px(y)));
            let active = !scroll.spring.is_settled();
            animating |= active;
            active
        });

        // 2. Continuous focus elevation springs (focused -> 1.0, exiting -> 0.0).
        if let Some(focused) = home_focus {
            if let Some(existing) = self.focus_springs.iter_mut().find(|e| &e.focus == focused) {
                existing.spring.retarget(1.0, now);
            } else {
                let mut spring = Spring1D::focus(0.0);
                spring.retarget(1.0, now);
                self.focus_springs.push(FocusElevation {
                    focus: focused.clone(),
                    spring,
                });
            }
        }
        for entry in &mut self.focus_springs {
            if home_focus != Some(&entry.focus) {
                entry.spring.retarget(0.0, now);
            }
            entry
                .spring
                .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
            if !entry.spring.is_settled() {
                animating = true;
            }
        }
        self.focus_springs.retain(|entry| {
            home_focus == Some(&entry.focus)
                || !entry.spring.is_settled()
                || entry.spring.position() > 0.002
        });

        // 3. Ambient accent & card shadow color interpolation.
        let effective = if self.preferences.glow {
            target_palette
        } else {
            AmbientPalette::neutral()
        };
        self.ambient_accent
            .retarget(effective.accent, now, MotionTokens::FRAME_LEAD, reduce_motion);
        self.ambient_shadow
            .retarget(effective.shadow, now, MotionTokens::FRAME_LEAD, reduce_motion);
        self.ambient_accent
            .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
        self.ambient_shadow
            .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
        if !self.ambient_accent.is_settled() || !self.ambient_shadow.is_settled() {
            animating = true;
        }

        animating
    }

    fn build_hero_content(&self, focus: &Focus, accent_rgb: [f32; 3]) -> hero_stage::HeroContent {
        match focus {
            Focus::Toolbar | Focus::ToolbarSettings => hero_stage::HeroContent::Empty,
            Focus::Shelf { row, item: None } if row == "favorites" => {
                hero_stage::HeroContent::App {
                    title: "Choose favorites".into(),
                }
            }
            Focus::Shelf {
                row,
                item: Some(id),
            } if row == "favorites" => hero_stage::HeroContent::App {
                title: self
                    .launcher
                    .app(id)
                    .map(|app| app.label.clone())
                    .unwrap_or_else(|| id.clone()),
            },
            Focus::Shelf {
                row,
                item: Some(id),
            } => {
                if let Some(listing) = self.listings.get(id) {
                    let eyebrow = if row == "stremio" || row == "watch-next" {
                        format!("Continue Watching  ·  {}", listing.publisher)
                    } else {
                        format!("Recommended  ·  {}", listing.publisher)
                    };
                    let mut parts = Vec::new();
                    if let Some(ep) = listing.episode_label() {
                        parts.push(ep);
                    }
                    if let Some(progress) = listing.progress {
                        let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
                        if pct > 0 {
                            parts.push(format!("{pct}% watched"));
                        }
                    }
                    #[cfg(target_os = "android")]
                    let matched = self.catalog.matched_artwork(id);
                    #[cfg(target_os = "android")]
                    {
                        if let Some(year) = listing.release_year.or_else(|| matched.and_then(|m| m.year)) {
                            parts.push(year.to_string());
                        }
                        if let Some(entry) = matched {
                            if !entry.genres.is_empty() {
                                parts.push(entry.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
                            }
                            if let Some(rating) = entry.rating {
                                parts.push(format!("★ {rating:.1}"));
                            }
                        }
                    }
                    #[cfg(not(target_os = "android"))]
                    if let Some(year) = listing.release_year {
                        parts.push(year.to_string());
                    }
                    #[cfg(target_os = "android")]
                    let synopsis = listing
                        .description
                        .clone()
                        .or_else(|| matched.and_then(|entry| entry.overview.clone()));
                    #[cfg(not(target_os = "android"))]
                    let synopsis = listing.description.clone();
                    return hero_stage::HeroContent::Media {
                        eyebrow,
                        title: listing.title.clone(),
                        metadata: parts.join("   ·   "),
                        synopsis,
                        accent_rgb,
                    };
                }
                #[cfg(target_os = "android")]
                if let Some(entry) = self.catalog.entry(id) {
                    let eyebrow = match entry.kind {
                        screenroom_media::tmdb::Kind::Movie => "Trending Movie".into(),
                        screenroom_media::tmdb::Kind::Tv => "Trending Series".into(),
                    };
                    let mut parts = Vec::new();
                    if let Some(year) = entry.year {
                        parts.push(year.to_string());
                    }
                    if !entry.genres.is_empty() {
                        parts.push(entry.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
                    }
                    if let Some(rating) = entry.rating {
                        parts.push(format!("★ {rating:.1}"));
                    }
                    return hero_stage::HeroContent::Media {
                        eyebrow,
                        title: entry.title.clone(),
                        metadata: parts.join("   ·   "),
                        synopsis: entry.overview.clone(),
                        accent_rgb,
                    };
                }
                #[cfg(target_os = "linux")]
                if let Some(entry) = self.demo_catalog.get(id) {
                    let eyebrow = if entry.is_tv {
                        "Trending Series".into()
                    } else {
                        "Trending Movie".into()
                    };
                    let mut parts = Vec::new();
                    if let Some(year) = entry.year {
                        parts.push(year.to_string());
                    }
                    if !entry.genres.is_empty() {
                        parts.push(entry.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
                    }
                    if let Some(rating) = entry.rating {
                        parts.push(format!("★ {rating:.1}"));
                    }
                    return hero_stage::HeroContent::Media {
                        eyebrow,
                        title: entry.title.clone(),
                        metadata: parts.join("   ·   "),
                        synopsis: entry.overview.clone(),
                        accent_rgb,
                    };
                }
                hero_stage::HeroContent::Empty
            }
            _ => hero_stage::HeroContent::Empty,
        }
    }

    fn backdrop_parallax_target(&self, focus: &Focus) -> (f32, f32) {
        let Focus::Shelf { row, item } = focus else {
            return (0.0, 4.0);
        };
        let row_index = self
            .shelves
            .iter()
            .position(|shelf| shelf.id == *row)
            .unwrap_or(0);
        let item_index = item
            .as_deref()
            .and_then(|id| {
                self.shelves
                    .get(row_index)
                    .and_then(|shelf| shelf.items.iter().position(|candidate| candidate == id))
            })
            .unwrap_or(0);
        let x = ((item_index as f32).min(10.0) / 10.0 - 0.3) * -24.0;
        let y = ((row_index as f32).min(4.0) / 4.0 - 0.3) * -14.0;
        (x, y)
    }

    fn cancel_long_press(&mut self) {
        self.long_press_task = None;
    }

    fn schedule_long_press(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.long_press_task = Some(cx.spawn_in(window, async move |home, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(480))
                .await;
            let _ = cx.update(|window, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.long_press_task = None;
                    action(home, window, cx);
                });
            });
        }));
    }

    fn key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" {
            return;
        }
        if self.suppress_enter_until_up {
            self.suppress_enter_until_up = false;
            cx.stop_propagation();
            return;
        }
        self.cancel_long_press();
        self.activate_pressed(window, cx);
    }

    fn activate_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        if self.navigation.route() == &Route::TmdbToken {
            if self.select_press.take().is_some() {
                self.save_tmdb_token(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.settings_controls().is_some() {
            if self.select_press.take().is_some() {
                self.settings_key("enter", window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if let Route::AppActions(id) = self.navigation.route() {
            if self.select_press.take().is_some() && self.launcher.app(id).is_some() {
                let id = id.clone();
                let pinned = self.launcher.is_pinned(&id);
                if app_actions(pinned)
                    .get(self.app_action)
                    .is_some_and(|action| *action == AppAction::Move)
                {
                    // "Move favorite" opens the ordering editor and keeps the
                    // saved order untouched until it is saved.
                    let draft = self.launcher.favorite_order();
                    if let Some(position) = draft.visible_position(&self.launcher, &id) {
                        self.move_scroll.scroll_to_item(position - 1);
                    }
                    self.moving = Some(draft);
                    self.navigation.open(Route::MoveFavorite(id));
                    self.route_transition = Some(Instant::now());
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                self.navigation.back();
                self.launcher.set_pinned(&id, !pinned);
                self.save_favorites(cx);
                self.scroll_to_focus();
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if let Route::ContextActions(origin) = self.navigation.route().clone() {
            if self.select_press.take().is_some() {
                let index = self.context_action;
                self.activate_media_context_action(&origin, index, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if let Route::MoveFavorite(_) = self.navigation.route() {
            if self.select_press.take().is_some()
                && let Some(order) = self.moving.take()
            {
                self.launcher.restore_favorites(order.ids().to_vec());
                self.save_favorites(cx);
                // Saving returns to the panel the options were opened from.
                self.navigation.back();
                self.navigation.back();
                self.scroll_to_focus();
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if self.drawer_open() {
            if let Some((_, id)) = self.drawer_press.take()
                && self.drawer_selection.as_ref() == Some(&id)
                && self.launcher.matches(&self.search.read(cx).value(), &id)
            {
                self.activate_drawer_selection(cx);
                cx.stop_propagation();
            }
            return;
        }
        cx.stop_propagation();
        let Some((_, origin)) = self.select_press.take() else {
            return;
        };
        if &origin != self.navigation.focus() {
            return;
        }
        if matches!(self.navigation.route(), Route::Details(_)) {
            #[cfg(target_os = "android")]
            let index = self.catalog.selected_action;
            #[cfg(target_os = "linux")]
            let index = self.demo_details_action;
            #[cfg(not(any(target_os = "android", target_os = "linux")))]
            let index = 0;
            self.activate_details_action(index, window, cx);
            return;
        }
        self.activate_home_target(origin, false, window, cx);
    }

    pub(crate) fn activate_details_action(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.navigation.route(), Route::Details(_)) {
            return;
        }
        #[cfg(target_os = "android")]
        {
            let actions = self.catalog.actions(self.launcher.apps());
            let Some(action) = actions.get(index).cloned() else {
                return;
            };
            self.catalog.selected_action = index;
            match action {
                details_view::DetailsAction::ResumeListing { id, .. } => {
                    if let Some(listing) = self.listings.get(&id) {
                        android::launch_listing(listing);
                    }
                }
                details_view::DetailsAction::PlayStremio => {
                    self.catalog.play();
                }
                details_view::DetailsAction::LaunchProvider { package, .. } => {
                    android::launch_app(&package);
                }
                details_view::DetailsAction::Back => {
                    self.navigation.back();
                    self.catalog.close();
                    self.scroll_to_focus();
                    cx.notify();
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            self.demo_details_action = index;
            if index == 0 {
                log::info!("Play demo details item");
            } else {
                self.navigation.back();
                self.scroll_to_focus();
                cx.notify();
            }
        }
    }

    fn media_context_actions(&self, origin: &Focus) -> Vec<MediaContextAction> {
        let Focus::Shelf {
            row,
            item: Some(id),
        } = origin
        else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if let Some(listing) = self.listings.get(id) {
            let is_continue = row == "stremio" || row == "watch-next";
            actions.push(MediaContextAction::Resume {
                id: id.clone(),
                publisher: listing.publisher,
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
            }
            return actions;
        }
        #[cfg(target_os = "android")]
        if self.catalog.entry(id).is_some() {
            actions.push(MediaContextAction::ViewDetails { id: id.clone() });
        }
        #[cfg(target_os = "linux")]
        if self.demo_catalog.contains_key(id) {
            actions.push(MediaContextAction::ViewDetails { id: id.clone() });
        }
        actions
    }

    fn activate_media_context_action(
        &mut self,
        origin: &Focus,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let actions = self.media_context_actions(origin);
        let Some(action) = actions.get(index).cloned() else {
            self.navigation.back();
            cx.notify();
            return;
        };
        self.navigation.back();
        match action {
            MediaContextAction::Resume { id, .. } => {
                if let Some(_listing) = self.listings.get(&id) {
                    #[cfg(target_os = "android")]
                    android::launch_listing(_listing);
                    #[cfg(target_os = "linux")]
                    log::info!("Resume fixture listing {id}");
                }
            }
            MediaContextAction::ViewDetails { id } => {
                #[cfg(target_os = "android")]
                if let Some(entry) = self.catalog.entry(&id).cloned() {
                    self.open_catalog_details(id, entry, None, window, cx);
                } else if let Some(entry) = self.catalog.matched_artwork(&id).cloned() {
                    let listing = self
                        .listings
                        .get(&id)
                        .map(|item| (item.id.clone(), item.publisher));
                    self.open_catalog_details(id, entry, listing, window, cx);
                }
                #[cfg(target_os = "linux")]
                if self.demo_catalog.contains_key(&id) {
                    self.navigation.open(Route::Details(id));
                    self.route_transition = Some(Instant::now());
                    self.demo_details_action = 0;
                    self.demo_details_scroll = ScrollHandle::new();
                    let _ = window;
                }
            }
            MediaContextAction::HideFromContinueWatching { id, played } => {
                self.preferences.hide_listing(id, played);
                self.apply_settings(cx);
            }
        }
        cx.notify();
    }

    fn home_button(
        label: &str,
        target: Focus,
        focused: bool,
        contents: impl IntoElement,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = match &target {
            Focus::Toolbar => "toolbar:apps".to_owned(),
            Focus::ToolbarSettings => "toolbar:settings".to_owned(),
            Focus::Shelf { row, item } => format!("{row}:{}", item.as_deref().unwrap_or_default()),
        };
        div()
            .id(id)
            .flex_none()
            .role(gpui::Role::Button)
            .aria_label(label.to_owned())
            .when(focused, |button| button.aria_active_descendant())
            .child(contents)
            .on_click(cx.listener(move |home, _, window, cx| {
                if home.navigation.route() == &Route::Home {
                    home.navigation.restore(&target);
                    home.scroll_to_focus();
                    home.activate_home_target(home.navigation.focus().clone(), false, window, cx);
                    cx.notify();
                }
            }))
    }

    fn activate_home_target(
        &mut self,
        origin: Focus,
        long_press: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if origin == Focus::ToolbarSettings {
            self.open_settings(Route::Settings, cx);
            return;
        }
        if origin == Focus::Toolbar {
            self.open_drawer(Route::AppDrawer, window, cx);
            return;
        }
        let Focus::Shelf { row, item } = &origin else {
            return;
        };
        if row != "favorites" && long_press && !self.media_context_actions(&origin).is_empty() {
            self.navigation.open(Route::ContextActions(origin));
            self.route_transition = Some(Instant::now());
            self.context_action = 0;
            cx.notify();
            return;
        }
        #[cfg(target_os = "android")]
        if let Some((id, entry)) = item
            .as_ref()
            .and_then(|id| self.catalog.entry(id).map(|entry| (id, entry)))
        {
            self.open_catalog_details(id.clone(), entry.clone(), None, window, cx);
            return;
        }
        #[cfg(target_os = "linux")]
        if let Some(id) = item
            .as_ref()
            .filter(|id| self.demo_catalog.contains_key(*id))
        {
            self.navigation.open(Route::Details(id.clone()));
            self.route_transition = Some(Instant::now());
            self.demo_details_action = 0;
            self.demo_details_scroll = ScrollHandle::new();
            cx.notify();
            return;
        }
        if let Some(_listing) = item.as_ref().and_then(|id| self.listings.get(id)) {
            #[cfg(target_os = "android")]
            android::launch_listing(_listing);
            return;
        }
        if row == "favorites" {
            match item {
                None => self.open_drawer(Route::EditFavorites, window, cx),
                Some(id) if long_press => {
                    self.navigation.open(Route::AppActions(id.clone()));
                    self.route_transition = Some(Instant::now());
                    self.app_action = 0;
                    cx.notify();
                }
                Some(_id) => {
                    #[cfg(target_os = "android")]
                    android::launch_app(_id);
                }
            }
            return;
        }
    }
}

fn focus_elevation(springs: &[FocusElevation], target: &Focus) -> Option<f32> {
    springs
        .iter()
        .find(|entry| &entry.focus == target)
        .map(|entry| entry.spring.position())
}

fn modal_button(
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

fn toolbar_button(label: &str, focused: bool) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .h(rems(2.25))
        .px(rems(0.875))
        .rounded_full()
        .text_size(rems(0.875))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .when(focused, |button| {
            button
                .bg(rgb(0x262d38))
                .border_1()
                .border_color(rgba(0xe6ebf4d6))
        })
        .child(label.to_owned())
}

/// The focused-card illumination and ring, with intensity driven by the focus
/// elevation spring value (0 when unfocused, 1 when settled, overshoot clamped).
fn focus_ring(radius: f32, fraction: f32) -> gpui::Div {
    let fraction = fraction.clamp(0.0, 1.0);
    let ring_alpha = (0.88 * fraction * 255.0).round() as u32;
    let glow_alpha = (0.09 * fraction * 255.0).round() as u32;
    div()
        .absolute()
        .inset_0()
        .rounded(rems(radius))
        .border_1()
        .border_color(rgba(0xeef3fb00 + ring_alpha))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0xffffff00 + glow_alpha), 0.0),
            linear_color_stop(rgba(0xffffff00), 1.0),
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CardKind {
    App,
    AppBanner,
    Media,
    Action,
}

struct ShelfCard {
    label: String,
    kind: CardKind,
    artwork: Option<ImageSource>,
    progress: Option<f32>,
}

impl Render for ShelfCard {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card(
            &self.label,
            false,
            self.kind,
            self.artwork.clone(),
            self.progress,
            None,
            0.0,
            AmbientPalette::neutral().shadow,
        )
    }
}

struct CachedShelfCard {
    content: Entity<ShelfCard>,
    frame: u64,
}

#[allow(clippy::too_many_arguments)]
fn card(
    label: &str,
    focused: bool,
    kind: CardKind,
    artwork: Option<ImageSource>,
    progress: Option<f32>,
    source_badge: Option<&str>,
    elevation: f32,
    shadow_rgb: [f32; 3],
) -> impl IntoElement {
    let (width, media) = match kind {
        CardKind::App | CardKind::AppBanner | CardKind::Action => (7.875, false),
        CardKind::Media => (12.375, true),
    };
    let height = width * 9.0 / 16.0;
    let t = elevation.clamp(0.0, 1.05);
    let has_artwork = artwork.is_some();
    let show_label = media || !has_artwork || matches!(kind, CardKind::Action);
    let media_title_opacity = if media && has_artwork {
        (1.0 - t * 1.15).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let baked_media =
        cfg!(target_os = "android") && media && matches!(artwork, Some(ImageSource::Render(_)));

    let face = div()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .when(!matches!(kind, CardKind::Action), |card| card.size_full())
        .when(matches!(kind, CardKind::Action), |card| {
            card.h(rems(2.5)).px_3().flex_none()
        })
        .when(!baked_media, |card| {
            card.rounded(rems(0.5625))
                .bg(rgb(if focused { 0x262d38 } else { 0x181d26 }))
        })
        .when_some(artwork, |card, artwork| {
            if media || matches!(kind, CardKind::AppBanner) {
                let fit = if media {
                    ObjectFit::Cover
                } else {
                    ObjectFit::Contain
                };
                card.child(
                    img(artwork)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .when(!baked_media, |img| img.rounded(rems(0.5625)))
                        .object_fit(fit),
                )
            } else {
                card.child(img(artwork).size(rems(2.5)))
            }
        })
        .when(media && !baked_media, |card| {
            card.child(div().absolute().inset_0().rounded(rems(0.5625)).bg(
                linear_gradient(
                    180.0,
                    linear_color_stop(rgba(0x090c1200), 0.40),
                    linear_color_stop(rgba(0x090c12dc), 1.0),
                ),
            ))
        })
        .when(t > 0.05, |card| {
            card.when_some(source_badge, |card, badge| {
                card.child(
                    div()
                        .absolute()
                        .top(rems(0.45))
                        .left(rems(0.5))
                        .px(rems(0.42))
                        .py(rems(0.12))
                        .rounded(rems(0.25))
                        .bg(rgba(0x0a0d13b8))
                        .text_size(rems(0.625))
                        .line_height(rems(0.85))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(0xe6ebf4))
                        .opacity(t.clamp(0.0, 1.0))
                        .child(badge.to_owned()),
                )
            })
        })
        .when(show_label && (media_title_opacity > 0.01 || progress.is_some()), |card| {
            card.child(
                div()
                    .min_w_0()
                    .when(!matches!(kind, CardKind::Action), |copy| copy.w_full())
                    .px(rems(0.625))
                    .text_size(rems(0.875))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when(media, |copy| copy.absolute().bottom(rems(0.55)))
                    .when(!media, |copy| copy.text_center())
                    .when(media_title_opacity > 0.01, |copy| {
                        copy.child(
                            div()
                                .truncate()
                                .when(media_title_opacity < 0.99, |title| {
                                    title.opacity(media_title_opacity)
                                })
                                .child(label.to_owned()),
                        )
                    })
                    .when_some(progress, |copy, fraction| {
                        copy.child(
                            div()
                                .mt(rems(0.3))
                                .h(px(3.0))
                                .w_full()
                                .rounded_full()
                                .bg(rgba(0xffffff33))
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                                        .rounded_full()
                                        .bg(rgba(0xf0e9dee6)),
                                ),
                        )
                    }),
            )
        })
        .when(t > 0.002, |card| card.child(focus_ring(0.5625, t)));

    if matches!(kind, CardKind::Action) {
        return face.into_any_element();
    }

    if t <= 0.002 {
        return div()
            .relative()
            .flex_none()
            .w(rems(width))
            .h(rems(height))
            .child(face)
            .into_any_element();
    }

    let expand_x = width * 0.025 * t;
    let expand_y = height * 0.025 * t;
    let lift_y = 0.14 * t;
    let shadow_alpha = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
    let card_shadow: Hsla = rgba(AmbientPalette::to_rgba_u32(shadow_rgb, 0.72 * shadow_alpha)).into();

    div()
        .relative()
        .flex_none()
        .w(rems(width))
        .h(rems(height))
        .child(
            div()
                .absolute()
                .left(rems(-expand_x))
                .right(rems(-expand_x))
                .top(rems(-expand_y - lift_y))
                .bottom(rems(-expand_y + lift_y))
                .rounded(rems(0.5625))
                .when(shadow_alpha > 0.01, |el| {
                    el.shadow(vec![
                        BoxShadow::new(px(0.0), px(5.0 * t), card_shadow)
                            .blur_radius(px(8.0 * t))
                            .spread_radius(px(1.0 * t)),
                    ])
                })
                .child(face),
        )
        .into_any_element()
}

fn drawer_neighbor(
    index: Option<usize>,
    direction: Direction,
    columns: usize,
    count: usize,
) -> Option<usize> {
    match (index, direction) {
        (None, Direction::Down) if count > 0 => Some(0),
        (None, _) => None,
        (Some(index), Direction::Up) => index.checked_sub(columns),
        (Some(index), Direction::Down) => {
            let next_row = (index / columns + 1) * columns;
            Some(if next_row < count {
                (index + columns).min(count - 1)
            } else {
                index
            })
        }
        (Some(index), Direction::Left) => Some(if index % columns == 0 {
            index
        } else {
            index - 1
        }),
        (Some(index), Direction::Right) => {
            Some(if (index + 1) % columns == 0 || index + 1 == count {
                index
            } else {
                index + 1
            })
        }
    }
}

#[cfg(test)]
#[test]
fn drawer_focus_respects_row_edges_and_the_search_field() {
    assert_eq!(drawer_neighbor(None, Direction::Down, 3, 5), Some(0));
    assert_eq!(drawer_neighbor(None, Direction::Down, 3, 0), None);
    assert_eq!(drawer_neighbor(Some(2), Direction::Right, 3, 5), Some(2));
    assert_eq!(drawer_neighbor(Some(2), Direction::Down, 3, 5), Some(4));
    assert_eq!(drawer_neighbor(Some(4), Direction::Down, 3, 5), Some(4));
    assert_eq!(drawer_neighbor(Some(1), Direction::Up, 3, 5), None);
}

fn drawer_tile(
    label: &str,
    focused: bool,
    artwork: Option<&AppArtwork>,
    editing: bool,
    pinned: bool,
    accent_rgb: [f32; 3],
) -> impl IntoElement {
    let banner = artwork.filter(|image| image.banner && !editing);
    let icon = artwork.filter(|image| !image.banner);
    let accent = AmbientPalette::to_rgb_u32(accent_rgb);
    let shadow: Hsla = rgba(0x00000072).into();

    let face = div()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap_3()
        .px(rems(0.95))
        .when(editing, |tile| tile.h(rems(3.0)))
        .when(!editing, |tile| tile.w_full().aspect_ratio(16.0 / 9.0))
        .rounded(rems(0.625))
        .border_1()
        .border_color(rgba(if focused { 0xeef3fbdd } else { 0xffffff12 }))
        .bg(if focused {
            rgba(0x222b3ae8)
        } else {
            rgba(0x141a24c8)
        })
        .text_size(rems(0.875))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(if focused { 0xf8f6f2 } else { 0xe4e9f2 }))
        .when_some(icon, |tile, icon| {
            tile.child(img(icon.image.clone()).size(rems(2.0)).flex_none())
        })
        .when_some(banner, |tile, banner| {
            tile.child(
                img(banner.image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(rems(0.625))
                    .object_fit(ObjectFit::Contain),
            )
        })
        .when(banner.is_none(), |tile| {
            tile.child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
        })
        .when(editing, |tile| {
            tile.child(
                div()
                    .flex()
                    .items_center()
                    .gap(rems(0.35))
                    .px(rems(0.6))
                    .py(rems(0.2))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(if pinned { 0xffffff28 } else { 0xffffff14 }))
                    .bg(if pinned {
                        rgba(0xffffff1a)
                    } else {
                        rgba(0x0b0f16aa)
                    })
                    .when(pinned, |pill| {
                        pill.child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(accent)))
                    })
                    .child(
                        div()
                            .text_size(rems(0.75))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(if pinned { 0xf4f2ee } else { 0x9aa5b6 }))
                            .child(if pinned { "Pinned" } else { "Available" }),
                    ),
            )
        })
        .when(!editing && pinned && focused, |tile| {
            tile.child(
                div()
                    .absolute()
                    .top(rems(0.4))
                    .left(rems(0.45))
                    .flex()
                    .items_center()
                    .gap(rems(0.28))
                    .px(rems(0.45))
                    .py(rems(0.14))
                    .rounded_full()
                    .bg(rgba(0x0a0d13c4))
                    .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(rgb(accent)))
                    .child(
                        div()
                            .text_size(rems(0.625))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(0xeef3fb))
                            .child("Pinned"),
                    ),
            )
        })
        .when(focused, |tile| tile.child(focus_ring(0.625, 1.0)));

    if focused {
        div()
            .relative()
            .rounded(rems(0.625))
            .mt(px(-2.0))
            .mb(px(2.0))
            .shadow(vec![
                BoxShadow::new(px(0.0), px(6.0), shadow).blur_radius(px(10.0)),
            ])
            .child(face)
    } else {
        face
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(if self.preferences.compact_ui {
            14.4
        } else {
            16.0
        }));
        if self.clock.read(cx).use_24_hours != self.preferences.clock24 {
            self.clock.update(cx, |clock, cx| {
                clock.use_24_hours = self.preferences.clock24;
                clock.update_label(cx);
            });
        }
        #[cfg(target_os = "android")]
        self.match_focused_media(window, cx);
        #[cfg(target_os = "android")]
        let (hero, tiles) = if self.navigation.route() == &Route::Home {
            self.prepare_artwork(window, cx)
        } else {
            (None, BTreeMap::new())
        };
        #[cfg(target_os = "android")]
        let (hero, hero_palette) = {
            gpui_wgpu::set_screenroom_home(self.navigation.route() == &Route::Home);
            let palette = self
                .media_artwork
                .displayed_hero_palette()
                .unwrap_or(self.earth_palette);
            (hero.map(ImageSource::Render), palette)
        };
        #[cfg(target_os = "linux")]
        let (hero, hero_palette) = match (self.navigation.route(), self.navigation.focus()) {
            (Route::Home, Focus::Shelf { item: Some(id), .. }) => self
                .demo_heroes
                .get(id)
                .map(|(image, palette)| (Some(image.clone()), *palette))
                .unwrap_or((None, self.earth_palette)),
            _ => (None, self.earth_palette),
        };
        #[cfg(not(any(target_os = "android", target_os = "linux")))]
        let (hero, hero_palette) = (None, self.earth_palette);
        #[cfg(target_os = "android")]
        let details_artwork = matches!(self.navigation.route(), Route::Details(_))
            .then(|| self.details_artwork(window, cx));

        let home_focus = (self.navigation.route() == &Route::Home)
            .then(|| self.navigation.focus().clone());
        let reduce_motion = cx.reduce_motion();
        let now = Instant::now();
        let mut animating =
            self.advance_home_motion(now, home_focus.as_ref(), hero_palette, reduce_motion);
        let route_entrance = match self.route_transition {
            Some(started) if !reduce_motion => {
                let elapsed = (now + MotionTokens::FRAME_LEAD).saturating_duration_since(started);
                let raw = elapsed.as_secs_f32() / MotionTokens::MODAL.as_secs_f32();
                if raw >= 1.0 {
                    self.route_transition = None;
                    1.0
                } else {
                    animating = true;
                    ease_out_cubic(raw)
                }
            }
            _ => {
                self.route_transition = None;
                1.0
            }
        };
        if animating {
            window.request_animation_frame();
        }

        let live_accent = self.ambient_accent.current();
        let live_shadow = self.ambient_shadow.current();
        let live_glow = hero_palette.glow_tint;
        let focus = self.navigation.focus();
        let hero_content = self.build_hero_content(focus, live_accent);
        let media_mode = matches!(hero_content, hero_stage::HeroContent::Media { .. });

        let viewport = window.viewport_size();
        // Steady hero stage height across Toolbar, Favorites, and Media eliminates
        // vertical viewport resizing jumps during navigation.
        let hero_height = (viewport.height * 0.44).max(px(168.0));
        let hero_height_rem = hero_height.as_f32() / window.rem_size().as_f32();
        let shelf_viewport = gpui::size(viewport.width, viewport.height - hero_height);
        if self.shelf_viewport.replace(shelf_viewport) != Some(shelf_viewport) {
            let home = cx.entity().downgrade();
            // The scroll handle gets the resized viewport during prepaint.
            window.on_next_frame(move |_, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.scroll_to_focus();
                    cx.notify();
                });
            });
        }
        let backdrop_height: f32 = if !media_mode {
            if self.preferences.glow { 0.54 } else { 0.42 }
        } else if self.preferences.glow {
            0.80
        } else {
            0.50
        };
        let parallax_target = self.backdrop_parallax_target(focus);
        let has_hero_stage = !matches!(hero_content, hero_stage::HeroContent::Empty);
        self.hero_stage.update(cx, |view, cx| {
            view.set(hero_content, hero_height_rem, cx);
        });
        self.hero_backdrop.update(cx, |backdrop, cx| {
            backdrop.set_state(
                hero,
                gpui::size(viewport.width, viewport.height * backdrop_height),
                parallax_target,
                hero_palette,
                self.preferences.glow,
                media_mode,
                cx,
            );
        });
        self.shelf_card_frame += 1;
        let shelf_card_frame = self.shelf_card_frame;
        let show_backdrop = !matches!(self.navigation.route(), Route::Details(_));
        let show_home = matches!(
            self.navigation.route(),
            Route::Home | Route::AppActions(_) | Route::ContextActions(_) | Route::MoveFavorite(_)
        );
        let view = div()
            .id("screenroom-home")
            .role(gpui::Role::Group)
            .track_focus(&self.keyboard_focus)
            .capture_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .size_full()
            .bg(rgb(0x0a0d13))
            .font_family("Manrope")
            .text_color(rgb(0xf1f0ee))
            .flex()
            .flex_col()
            .relative()
            .when(show_backdrop, |view| view.child(self.hero_backdrop.clone()))
            .when(show_home, |view| {
                view
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .h(hero_height)
                        .when(hero::omitted_layer() == hero::OmitLayer::Foreground, |header| header.invisible())
                        .px(rems(2.25))
                        .pt(rems(0.75))
                        .pb(rems(if hero_height_rem < 11.0 { 0.55 } else { 1.15 }))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(rems(1.375))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .flex()
                                        .child("Screenroom")
                                        .child(div().text_color(rgb(0xf0e9de)).child(".")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex()
                                                .gap_1()
                                                .p_1()
                                                .rounded_full()
                                                .bg(rgba(0x141923a8))
                                                .border_1()
                                                .border_color(rgba(0xffffff16))
                                                .child(Self::home_button(
                                                    "All apps",
                                                    Focus::Toolbar,
                                                    *focus == Focus::Toolbar,
                                                    toolbar_button(
                                                        "All apps",
                                                        *focus == Focus::Toolbar,
                                                    ),
                                                    cx,
                                                ))
                                                .child(Self::home_button(
                                                    "Settings",
                                                    Focus::ToolbarSettings,
                                                    *focus == Focus::ToolbarSettings,
                                                    toolbar_button(
                                                        "Settings",
                                                        *focus == Focus::ToolbarSettings,
                                                    ),
                                                    cx,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(0.875))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(0xf0e9de))
                                                .child(self.clock.clone()),
                                        ),
                                ),
                        )
                        .when(has_hero_stage, |header| {
                            header.child(self.hero_stage.clone())
                        }),
                )
                .child({
                    let trailing_space = self
                        .shelves
                        .len()
                        .checked_sub(1)
                        .and_then(|last| {
                            let viewport_h = self.scroll.bounds().size.height;
                            let last_h = self.scroll.bounds_for_item(last)?.size.height;
                            (viewport_h > px(0.0) && last_h > px(0.0))
                                .then(|| (viewport_h - last_h).max(px(0.0)))
                        })
                        .unwrap_or(window.rem_size() * 12.0);
                    div()
                        .id("home-shelves")
                        .when(hero::omitted_layer() == hero::OmitLayer::Foreground, |shelves| shelves.invisible())
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        // 1.75 rem left + 0.5 rem inner scroll padding aligns cards
                        // and headings to 2.25 rem, while rows bleed cleanly to the
                        // right screen edge without an artificial cutoff line.
                        .pl(rems(1.75))
                        .pr_0()
                        .pb(rems(1.5))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .children(self.shelves.iter().enumerate().map(|(shelf_index, shelf)| {
                            let (label, provider) = match shelf.id.as_str() {
                                "favorites" => ("Favorites", None),
                                "stremio" => ("Continue Watching", Some("Stremio")),
                                "watch-next" => ("Continue Watching", None),
                                "trending-movies" => ("Trending Movies", None),
                                "trending-tv" => ("Trending TV", None),
                                "recommended" => ("Recommended", Some("SmartTube")),
                                _ => (shelf.id.as_str(), None),
                            };
                            let row_focus = match focus {
                                Focus::Shelf { row, item } if row == &shelf.id => {
                                    Some(item.as_deref())
                                }
                                _ => None,
                            };
                            let row_active = row_focus.is_some();
                            // Smoothly dissolve shelves as they scroll above the top of
                            // the shelf viewport instead of hard-clipping under the hero.
                            let shelf_opacity = self
                                .scroll
                                .bounds_for_item(shelf_index)
                                .map(|child| {
                                    let visual_top = child.top() + self.scroll.offset().y
                                        - self.scroll.bounds().top();
                                    if visual_top >= px(0.0) {
                                        1.0
                                    } else {
                                        let fade_span = (child.size.height * 0.55).max(px(48.0));
                                        let raw = (1.0 + visual_top.as_f32() / fade_span.as_f32())
                                            .clamp(0.0, 1.0);
                                        raw * raw * (3.0 - 2.0 * raw)
                                    }
                                })
                                .unwrap_or(1.0);
                            let (card_width, visible_cards) = Self::shelf_card_window(shelf, self.horizontal_scroll.get(&shelf.id), window);
                            let cached_cards = self.shelf_cards.entry(shelf.id.clone()).or_default();
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .pt(rems(0.25))
                                .when(shelf_opacity < 0.995, |row| row.opacity(shelf_opacity))
                                .when(!shelf.items.is_empty(), |shelf| {
                                    shelf.child(
                                        div()
                                            .px(rems(0.5))
                                            .flex()
                                            .items_center()
                                            .gap(rems(0.5625))
                                            .text_size(rems(0.9375))
                                            .line_height(rems(1.25))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(if row_active {
                                                rgb(0xf4f2ee)
                                            } else {
                                                rgb(0xc6cdd8)
                                            })
                                            .child(label.to_owned())
                                            .when_some(provider, |heading, provider| {
                                                heading.child(
                                                    div()
                                                        .text_size(rems(0.6875))
                                                        .font_weight(gpui::FontWeight::NORMAL)
                                                        .text_color(rgb(0x9ca6b6))
                                                        .child(provider),
                                                )
                                            }),
                                    )
                                })
                                .child(
                                    div()
                                        .id(shelf.id.clone())
                                        .flex()
                                        .gap(rems(0.875))
                                        // Internal vertical & edge padding gives elevated cards
                                        // and soft drop shadows breathing room inside the scroll clip.
                                        .pt(rems(0.55))
                                        .pb(rems(1.05))
                                        .pl(rems(0.5))
                                        .pr(rems(2.25))
                                        .overflow_x_scroll()
                                        .when_some(
                                            self.horizontal_scroll.get(&shelf.id),
                                            |row, scroll| row.track_scroll(scroll),
                                        )
                                        .when(shelf.items.is_empty(), |row| {
                                            let empty_target = Focus::Shelf {
                                                row: shelf.id.clone(),
                                                item: None,
                                            };
                                            let elevation = focus_elevation(
                                                &self.focus_springs,
                                                &empty_target,
                                            )
                                            .unwrap_or(0.0);
                                            row.child(Self::home_button(
                                                "Choose favorites",
                                                empty_target,
                                                row_focus == Some(None),
                                                card(
                                                    "Choose favorites",
                                                    row_focus == Some(None),
                                                    CardKind::Action,
                                                    None,
                                                    None,
                                                    None,
                                                    elevation,
                                                    live_shadow,
                                                ),
                                                cx,
                                            ))
                                        })
                                        .children(shelf.items.iter().enumerate().map(|(index, item)| {
                                            let focused = row_focus == Some(Some(item.as_str()));
                                            let item_target = Focus::Shelf {
                                                row: shelf.id.clone(),
                                                item: Some(item.clone()),
                                            };
                                            let elevation = focus_elevation(
                                                &self.focus_springs,
                                                &item_target,
                                            );
                                            let animating_card = focused || elevation.is_some();
                                            if !animating_card && !visible_cards.contains(&index) {
                                                // ScrollHandle addresses row children by index.
                                                return div().flex_none()
                                                    .w(rems(card_width))
                                                    .h(rems(card_width * 9.0 / 16.0))
                                                    .into_any_element();
                                            }
                                            let label = self
                                                .launcher
                                                .app(item)
                                                .map(|app| app.label.as_str())
                                                .or_else(|| {
                                                    self.listings
                                                        .get(item)
                                                        .map(|listing| listing.title.as_str())
                                                })
                                                .unwrap_or(item);
                                            #[cfg(target_os = "android")]
                                            let label = self
                                                .catalog
                                                .entry(item)
                                                .map_or(label, |entry| &entry.title);
                                            #[cfg(target_os = "linux")]
                                            let label = self
                                                .demo_catalog
                                                .get(item)
                                                .map_or(label, |entry| entry.title.as_str());
                                            let app_artwork = self.app_artwork.get(item);
                                            let icon = app_artwork.map(|artwork| {
                                                ImageSource::Image(artwork.image.clone())
                                            });
                                            #[cfg(target_os = "android")]
                                            let icon = tiles
                                                .get(item)
                                                .cloned()
                                                .map(ImageSource::Render)
                                                .or(icon);
                                            #[cfg(target_os = "linux")]
                                            let icon = self
                                                .demo_tiles
                                                .get(item)
                                                .cloned()
                                                .or(icon);
                                            let listing_item = self.listings.get(item);
                                            let progress = listing_item
                                                .and_then(|listing| listing.progress);
                                            let source_badge = (shelf.id == "watch-next")
                                                .then(|| listing_item.map(|listing| listing.publisher))
                                                .flatten();
                                            let kind = match shelf.id.as_str() {
                                                "favorites" if app_artwork.is_some_and(|artwork| artwork.banner) => {
                                                    CardKind::AppBanner
                                                }
                                                "favorites" => CardKind::App,
                                                _ => CardKind::Media,
                                            };
                                            let contents = if animating_card {
                                                card(
                                                    label,
                                                    focused,
                                                    kind,
                                                    icon,
                                                    progress,
                                                    source_badge,
                                                    elevation.unwrap_or(0.0),
                                                    live_shadow,
                                                )
                                                .into_any_element()
                                            } else {
                                                let new_card = || ShelfCard {
                                                    label: label.to_owned(),
                                                    kind,
                                                    artwork: icon.clone(),
                                                    progress,
                                                };
                                                let cached = cached_cards
                                                    .entry(item.clone())
                                                    .or_insert_with(|| CachedShelfCard {
                                                        content: cx.new(|_| new_card()),
                                                        frame: shelf_card_frame,
                                                    });
                                                let current = cached.content.read(cx);
                                                if current.label != label
                                                    || current.kind != kind
                                                    || current.progress != progress
                                                    || !same_image(&current.artwork, &icon)
                                                {
                                                    // A new view identity updates the cached paint
                                                    // in this frame, including newly loaded artwork.
                                                    cached.content = cx.new(|_| new_card());
                                                }
                                                cached.frame = shelf_card_frame;
                                                cached.content.clone().cached(
                                                    gpui::StyleRefinement::default()
                                                        .flex_none()
                                                        .w(rems(card_width))
                                                        .h(rems(card_width * 9.0 / 16.0)),
                                                ).into_any_element()
                                            };
                                            Self::home_button(
                                                label,
                                                item_target,
                                                focused,
                                                contents,
                                                cx,
                                            ).into_any_element()
                                        })),
                                )
                        }))
                        .child(div().flex_none().h(trailing_space))
                })
                .child(
                    // Soft bottom floor vignette so cards peeking at the bottom
                    // edge of the screen fade gently into the canvas.
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(rems(1.75))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(rgba(0x0a0d1300), 0.0),
                            linear_color_stop(rgba(0x0a0d13e6), 1.0),
                        )),
                )
                .when(
                    // In Reduced mode add a subtle top feather when scrolled;
                    // in Ambient mode per-shelf opacity dissolve handles the exit
                    // cleanly over the live backdrop without an opaque band.
                    !self.preferences.glow && self.scroll.offset().y < px(-1.0),
                    |view| {
                        view.child(
                            div()
                                .absolute()
                                .top(hero_height)
                                .left_0()
                                .right_0()
                                .h(rems(1.25))
                                .bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d13cc), 0.0),
                                    linear_color_stop(rgba(0x0a0d1300), 1.0),
                                )),
                        )
                    },
                )
            })
            .when(self.drawer_open(), |view| {
                let editing = self.navigation.route() == &Route::EditFavorites;
                let query = self.search.read(cx).value();
                let query = query.trim();
                let matches: Vec<_> = self.launcher.matching_apps(query).collect();
                let columns = self.drawer_columns(window);
                let count_label = if editing {
                    format!("{} pinned", self.launcher.visible_favorites().count())
                } else {
                    format!("{} installed", matches.len())
                };
                let accent = AmbientPalette::to_rgb_u32(live_accent);
                view.child(
                    settings::panel_surface(live_glow, self.preferences.glow, route_entrance)
                        .flex()
                        .flex_col()
                        .gap(rems(1.0))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .pb(rems(0.75))
                                .border_b_1()
                                .border_color(rgba(0xffffff12))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(rems(0.85))
                                        .child(settings::panel_heading(if editing {
                                            "Edit favorites"
                                        } else {
                                            "All apps"
                                        }))
                                        .child(
                                            div()
                                                .text_size(rems(0.75))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(rgb(accent))
                                                .child(count_label.to_uppercase()),
                                        ),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .w(rems(20.0))
                                        .child(Input::new(&self.search)),
                                ),
                        )
                        .child(
                            div()
                                .id("drawer-results")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .gap(rems(0.95))
                                .pt(rems(0.4))
                                .pb(rems(1.5))
                                .px(rems(0.35))
                                .overflow_y_scroll()
                                .track_scroll(&self.drawer_scroll)
                                .when(matches.is_empty(), |list| {
                                    list.child(
                                        div()
                                            .py(rems(2.0))
                                            .text_size(rems(0.9375))
                                            .text_color(rgb(0x98a3b4))
                                            .child("No matching apps"),
                                    )
                                })
                                .children(matches.chunks(columns).map(|row| {
                                    div().flex().flex_none().gap(rems(0.95)).children(
                                        row.iter().map(|app| {
                                            let focused =
                                                self.drawer_selection.as_deref() == Some(&app.id);
                                            let artwork = self.app_artwork.get(&app.id);
                                            let pinned = self.launcher.is_pinned(&app.id);
                                            let id = app.id.clone();
                                            div()
                                                .id(app.id.clone())
                                                .role(gpui::Role::Button)
                                                .aria_label(app.label.clone())
                                                .when(focused, |tile| tile.aria_active_descendant())
                                                .on_click(cx.listener(
                                                    move |home, _, window, cx| {
                                                        if home.drawer_open() {
                                                            home.drawer_selection =
                                                                Some(id.clone());
                                                            home.keyboard_focus.focus(window, cx);
                                                            home.activate_drawer_selection(cx);
                                                            cx.notify();
                                                        }
                                                    },
                                                ))
                                                .relative()
                                                .flex_1()
                                                .min_w_0()
                                                .when(!editing, |tile| {
                                                    tile.max_w(px((viewport.width.as_f32()
                                                        - window.rem_size().as_f32()
                                                            * (6.2
                                                                + 0.95 * (columns - 1) as f32))
                                                        / columns as f32))
                                                })
                                                .when(editing, |tile| tile.max_w(rems(36.0)))
                                                .child(drawer_tile(
                                                    &app.label,
                                                    focused,
                                                    artwork,
                                                    editing,
                                                    pinned,
                                                    live_accent,
                                                ))
                                        }),
                                    )
                                })),
                        ),
                )
            });
        let view = match self.navigation.route() {
            Route::AppActions(id) => {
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
                view.child(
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
                                            .text_color(rgb(AmbientPalette::to_rgb_u32(live_accent)))
                                            .child("APP OPTIONS"),
                                    )
                                    .child(settings::panel_heading(&title)),
                            )
                            .when(self.launcher.app(id).is_some(), |panel| {
                                panel.children(options.iter().enumerate().map(|(index, label)| {
                                    let focused = index == self.app_action;
                                    modal_button(
                                        *label,
                                        focused,
                                        settings::dialog_action_row(label, focused, None),
                                        cx,
                                        move |home, window, cx| {
                                            if matches!(home.navigation.route(), Route::AppActions(_)) {
                                                home.app_action = index;
                                                home.select_press = Some((
                                                    Instant::now(),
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
                let origin = origin.clone();
                let options = self.media_context_actions(&origin);
                let (eyebrow, title) = match &origin {
                    Focus::Shelf {
                        item: Some(id), ..
                    } => {
                        if let Some(listing) = self.listings.get(id) {
                            (listing.publisher.to_uppercase(), listing.title.clone())
                        } else {
                            #[cfg(target_os = "android")]
                            let t = self
                                .catalog
                                .entry(id)
                                .map(|entry| entry.title.clone())
                                .unwrap_or_else(|| id.clone());
                            #[cfg(target_os = "linux")]
                            let t = self
                                .demo_catalog
                                .get(id)
                                .map(|entry| entry.title.clone())
                                .unwrap_or_else(|| id.clone());
                            #[cfg(not(any(target_os = "android", target_os = "linux")))]
                            let t = id.clone();
                            ("OPTIONS".into(), t)
                        }
                    }
                    _ => ("OPTIONS".into(), "Media".into()),
                };
                view.child(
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
                                            .text_color(rgb(AmbientPalette::to_rgb_u32(live_accent)))
                                            .child(eyebrow),
                                    )
                                    .child(settings::panel_heading(&title)),
                            )
                            .children(options.iter().enumerate().map(|(index, action)| {
                                let focused = index == self.context_action;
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
            Route::MoveFavorite(id) => {
                let draft = self
                    .moving
                    .clone()
                    .unwrap_or_else(|| self.launcher.favorite_order());
                let visible: Vec<_> = draft
                    .ids()
                    .iter()
                    .filter_map(|app| self.launcher.app(app))
                    .collect();
                let label = self
                    .launcher
                    .app(id)
                    .map_or("App unavailable", |app| app.label.as_str())
                    .to_owned();
                let subtitle = draft.visible_position(&self.launcher, id).map_or_else(
                    || "Left and Right reorder · Back cancels".into(),
                    |position| {
                        format!(
                            "Position {position} of {}   ·   Left / Right to move   ·   Back cancels",
                            visible.len()
                        )
                    },
                );
                view.child(
                    settings::modal_scrim(route_entrance).child(
                        settings::modal_dialog_frame(44.0, route_entrance)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(rems(0.15))
                                    .child(
                                        div()
                                            .text_size(rems(0.7))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(AmbientPalette::to_rgb_u32(live_accent)))
                                            .child("REORDER FAVORITES"),
                                    )
                                    .child(settings::panel_heading(&label))
                                    .child(
                                        div()
                                            .text_size(rems(0.8125))
                                            .text_color(rgb(0x9ca6b6))
                                            .child(subtitle),
                                    ),
                            )
                            .child(
                                div()
                                    .id("move-favorites")
                                    .flex()
                                    .gap(rems(0.875))
                                    .py(rems(0.75))
                                    .px(rems(0.4))
                                    .overflow_x_scroll()
                                    .track_scroll(&self.move_scroll)
                                    .children(visible.into_iter().map(|app| {
                                        let highlighted = app.id == *id;
                                        let art = self.app_artwork.get(&app.id);
                                        let kind = if art.is_some_and(|a| a.banner) {
                                            CardKind::AppBanner
                                        } else {
                                            CardKind::App
                                        };
                                        let icon =
                                            art.map(|a| ImageSource::Image(a.image.clone()));
                                        card(
                                            &app.label,
                                            highlighted,
                                            kind,
                                            icon,
                                            None,
                                            None,
                                            if highlighted { 1.0 } else { 0.0 },
                                            live_shadow,
                                        )
                                    })),
                            )
                            .child(
                                div().flex().child(modal_button(
                                    "Save order",
                                    true,
                                    div()
                                        .px(rems(1.25))
                                        .py(rems(0.55))
                                        .rounded_full()
                                        .bg(rgb(0xf4f2ee))
                                        .text_color(rgb(0x0a0d13))
                                        .text_size(rems(0.875))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child("Save order"),
                                    cx,
                                    |home, window, cx| {
                                        if matches!(
                                            home.navigation.route(),
                                            Route::MoveFavorite(_)
                                        ) {
                                            home.select_press = Some((
                                                Instant::now(),
                                                home.navigation.focus().clone(),
                                            ));
                                            home.activate_pressed(window, cx);
                                        }
                                    },
                                )),
                            ),
                    ),
                )
            }
            _ => view,
        };
        self.shelf_cards.retain(|_, cards| {
            cards.retain(|_, card| card.frame == shelf_card_frame);
            !cards.is_empty()
        });
        let view = view.when_some(self.settings_controls(), |view, (title, controls)| {
            let mut extra_lines = Vec::new();
            #[cfg(target_os = "android")]
            if title == "Sources"
                && let Some(message) = self.catalog.refresh_message
            {
                extra_lines.push(message.to_owned());
            }
            if title == "Home button" {
                extra_lines.extend(self.home_status_lines());
            }
            let panel = settings::element(
                title,
                &controls,
                self.settings_select,
                &self.preferences,
                &self.settings_scroll,
                live_glow,
                live_accent,
                route_entrance,
                extra_lines,
                cx,
            );
            view.child(panel)
        });
        #[cfg(target_os = "android")]
        let view = view.when(self.navigation.route() == &Route::TmdbToken, |view| {
            view.child(self.token_panel.element(route_entrance, cx))
        });
        #[cfg(target_os = "android")]
        let view = view.when_some(details_artwork, |view, (backdrop, poster, palette)| {
            view.child(self.catalog.element(
                self.launcher.apps(),
                backdrop,
                poster,
                palette,
                self.preferences.glow,
                route_entrance,
                window,
                cx,
            ))
        });
        #[cfg(target_os = "linux")]
        let view = if let Route::Details(id) = self.navigation.route()
            && let Some(entry) = self.demo_catalog.get(id)
        {
            let (backdrop, palette) = self
                .demo_heroes
                .get(id)
                .cloned()
                .unwrap_or_else(|| {
                    (
                        ImageSource::Image(Arc::new(Image::from_bytes(
                            ImageFormat::Jpeg,
                            include_bytes!(
                                "../../../screenroom/app/src/main/res/drawable-nodpi/backdrop.jpg"
                            )
                            .to_vec(),
                        ))),
                        self.earth_palette,
                    )
                });
            let metadata = screenroom_core::details::editorial_metadata_line(
                entry.year,
                Some((if entry.is_tv { 52 } else { 148 }, false)),
                entry.is_tv.then_some(2),
                entry.is_tv,
                &entry.genres,
                entry.rating,
            );
            let model = details_view::DetailsModel {
                eyebrow: if entry.is_tv {
                    "Trending Series".into()
                } else {
                    "Trending Movie".into()
                },
                title: entry.title.clone(),
                metadata,
                tagline: None,
                overview: entry.overview.clone(),
                loading: false,
                actions: vec![
                    details_view::DetailsAction::PlayStremio,
                    details_view::DetailsAction::Back,
                ],
                selected_action: self.demo_details_action.min(1),
                palette,
                glow_enabled: self.preferences.glow,
                entrance: route_entrance,
            };
            view.child(details_view::render(
                model,
                backdrop,
                self.demo_tiles.get(id).cloned(),
                &self.demo_details_scroll,
                window,
                cx,
            ))
        } else {
            view
        };
        view
    }
}

pub fn open_home(cx: &mut App) {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    // GPUI selects faces by metadata weight. Use fixed instances of the
    // same Manrope variable font used by the Compose launcher.
    let manrope: &[&[u8]] = &[
        include_bytes!("../assets/manrope-400.ttf"),
        include_bytes!("../assets/manrope-500.ttf"),
        include_bytes!("../assets/manrope-600.ttf"),
        include_bytes!("../assets/manrope-700.ttf"),
    ];
    if let Err(error) = cx
        .text_system()
        .add_fonts(manrope.iter().copied().map(Cow::Borrowed).collect())
    {
        log::warn!("Could not load Manrope: {error:#}");
    }
    if let Err(error) = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(include_bytes!(
            "../../../screenroom/app/src/main/res/font/instrument_serif.ttf"
        ))])
    {
        log::warn!("Could not load Instrument Serif: {error:#}");
    }
    let options = WindowOptions::default();
    #[cfg(target_os = "linux")]
    let options = WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(
            None,
            gpui::size(px(960.0), px(540.0)),
            cx,
        ))),
        ..options
    };
    if let Err(error) = cx.open_window(options, |window, cx| {
        window.set_window_title("Screenroom");
        let home = cx.new(|cx| Home::new(window, cx));
        let keyboard_focus = home.read(cx).keyboard_focus.clone();
        keyboard_focus.focus(window, cx);
        cx.new(|cx| Root::new(home, window, cx))
    }) {
        log::error!("Could not open Screenroom: {error:#}");
    }
}

#[cfg(target_os = "android")]
fn default_favorites() -> Vec<String> {
    [
        "org.smarttube.stable",
        "com.netflix.ninja",
        "com.crunchyroll.crunchyroid",
        "org.jellyfin.androidtv",
        "com.stremio.one",
        "com.amazon.amazonvideo.livingroom",
    ]
    .map(str::to_owned)
    .to_vec()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    use gpui_mobile::android::jni;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("ScreenroomRust"),
    );
    jni::install_panic_hook();
    jni::init_platform(&app);
    android::configure_graphics_backend();
    match jni::shared_platform() {
        Some(platform) => gpui::Application::with_platform(platform.into_rc()).run(open_home),
        None => log::error!("Could not initialize the Screenroom Android platform"),
    }
}
