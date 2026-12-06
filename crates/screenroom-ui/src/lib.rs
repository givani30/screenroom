use std::{borrow::Cow, collections::BTreeMap, sync::Arc, time::Instant};

use gpui::{
    Animation, AnimationExt, App, Context, ElementId, Entity, FocusHandle, Focusable, Image,
    ImageFormat, ImageSource, KeyDownEvent, KeyUpEvent, ObjectFit, Pixels, Point, Render,
    ScrollHandle, SpringAnimation, SpringConfig, Subscription, Window, WindowOptions, div, img,
    linear_color_stop, linear_gradient, point, prelude::*, px, rems, rgb, rgba,
};
use gpui_kit::component::{
    Root, Theme, ThemeMode,
    input::{Input, InputEvent, InputState},
};
use screenroom_core::launcher::{AppAction, FavoriteOrder, Launcher, app_actions};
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
mod hero;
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

/// A scroll movement requested by focus, applied smoothly during the next render.
struct ScrollPending {
    handle: ScrollHandle,
    to: Point<Pixels>,
    token: u64,
}

/// An in-flight eased scroll toward `to`, driven frame by frame.
struct ScrollActive {
    handle: ScrollHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
    started: Instant,
    token: u64,
}

/// Duration of an eased shelf scroll, matching the reference focus feel.
const SMOOTH_SCROLL_SECS: f32 = 0.22;

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// The ring quantizes opacity to 8 bits, so sub-step spring motion can settle.
fn focus_spring(focused: bool) -> SpringAnimation<f32> {
    let (from, target) = if focused { (0.18, 1.0) } else { (0.82, 0.0) };
    SpringAnimation::new(SpringConfig::new(625.0, 50.0, 1.0))
        .to(target)
        .from(from)
        .with_epsilon(0.004)
}

struct HeroTitle {
    title: Option<gpui::SharedString>,
    font_rem: f32,
    max_lines: usize,
}

impl HeroTitle {
    fn new() -> Self {
        Self {
            title: None,
            font_rem: 2.25,
            max_lines: 2,
        }
    }

    fn set(
        &mut self,
        title: Option<&str>,
        font_rem: f32,
        max_lines: usize,
        cx: &mut Context<Self>,
    ) {
        if self.title.as_deref() == title
            && (self.font_rem - font_rem).abs() < f32::EPSILON
            && self.max_lines == max_lines
        {
            return;
        }
        self.title = title.map(|value| gpui::SharedString::from(value.to_owned()));
        self.font_rem = font_rem;
        self.max_lines = max_lines;
        cx.notify();
    }
}

impl Render for HeroTitle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Some(title) = self.title.clone() else {
            return div().into_any_element();
        };
        div()
            .w(gpui::relative(0.5))
            .text_size(rems(self.font_rem))
            .line_height(rems(self.font_rem * 1.12))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .line_clamp(self.max_lines)
            .child(title.clone())
            // Fade the preview title in as it changes, matching the reference
            // hero copy crossfade while showing immediate Frame 1 progress.
            .with_animation(
                title,
                Animation::new(std::time::Duration::from_millis(190)),
                |title, progress| title.opacity(0.15 + 0.85 * progress),
            )
            .into_any_element()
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
    pending_scroll: BTreeMap<String, ScrollPending>,
    active_scroll: BTreeMap<String, ScrollActive>,
    scroll_token: u64,
    shelf_viewport: Option<gpui::Size<gpui::Pixels>>,
    rendered_focus: Option<Focus>,
    exiting_focus: Option<(Focus, Instant)>,
    #[cfg(target_os = "android")]
    artwork: ImageSource,
    hero_backdrop: Entity<hero::HeroBackdrop>,
    hero_title: Entity<HeroTitle>,
    #[cfg(target_os = "linux")]
    demo_heroes: BTreeMap<String, ImageSource>,
    #[cfg(target_os = "android")]
    media_artwork: artwork::MediaArtwork,
    preferences: settings::Preferences,
    settings_select: settings::Control,
    settings_scroll: ScrollHandle,
    clock: Entity<Clock>,
    select_press: Option<(Instant, Focus)>,
    search: Entity<InputState>,
    launcher: Launcher,
    app_artwork: BTreeMap<String, AppArtwork>,
    drawer_selection: Option<String>,
    drawer_press: Option<(Instant, String)>,
    app_action: usize,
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
                                home.select_press = None;
                                home.drawer_press = None;
                                home.keyboard_focus.focus(window, cx);
                                home.scroll_to_focus();
                                cx.notify();
                            }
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
        let fallback_artwork = artwork::decode_earth(earth_bytes)
            .map(ImageSource::Render)
            .unwrap_or_else(|| {
                ImageSource::Image(Arc::new(Image::from_bytes(
                    ImageFormat::Jpeg,
                    earth_bytes.to_vec(),
                )))
            });
        #[cfg(not(target_os = "android"))]
        let fallback_artwork = ImageSource::Image(Arc::new(Image::from_bytes(
            ImageFormat::Jpeg,
            earth_bytes.to_vec(),
        )));
        let hero_backdrop = cx.new(|_| hero::HeroBackdrop::new(fallback_artwork.clone()));
        let hero_title = cx.new(|_| HeroTitle::new());
        let mut home = Self {
            keyboard_focus: cx.focus_handle(),
            navigation: HomeNavigation::new(shelves.clone()),
            shelves,
            scroll: ScrollHandle::new(),
            pending_scroll: BTreeMap::new(),
            active_scroll: BTreeMap::new(),
            scroll_token: 0,
            shelf_viewport: None,
            rendered_focus: None,
            exiting_focus: None,
            #[cfg(target_os = "android")]
            artwork: fallback_artwork.clone(),
            hero_backdrop,
            hero_title,
            #[cfg(target_os = "linux")]
            demo_heroes: BTreeMap::new(),
            #[cfg(target_os = "android")]
            media_artwork: artwork::MediaArtwork::default(),
            preferences: settings::Preferences::default(),
            settings_select: settings::Control::Favorites,
            settings_scroll: ScrollHandle::new(),
            clock: cx.new(Clock::new),
            select_press: None,
            search,
            launcher: Launcher::default(),
            app_artwork: BTreeMap::new(),
            drawer_selection: None,
            drawer_press: None,
            app_action: 0,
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
            demo::install(&mut home, fallback_artwork);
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
        self.shelves = self
            .listing_shelves
            .iter()
            .filter(|row| row.id == "stremio")
            .cloned()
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
        cx.notify();
    }

    fn drawer_columns(&self, window: &Window) -> usize {
        if self.navigation.route() == &Route::EditFavorites {
            return 1;
        }
        let rem = window.rem_size().as_f32();
        let available = window.viewport_size().width.as_f32() - rem * 4.5;
        ((available + rem * 0.875) / (rem * 9.375)).floor().max(1.0) as usize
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
            self.app_action = 0;
            cx.notify();
        } else {
            #[cfg(target_os = "android")]
            android::launch_app(&id);
            #[cfg(target_os = "linux")]
            log::info!("Launch fixture app {id}");
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        #[cfg(target_os = "android")]
        if self.navigation.route() == &Route::TmdbToken {
            if self.token_key(key, window, cx) {
                cx.stop_propagation();
            } else if key == "enter" && !self.token_panel.editing() {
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
                    self.select_press
                        .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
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
                    self.select_press
                        .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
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
                        && let Some(id) = self.drawer_selection.as_ref()
                    {
                        self.drawer_press
                            .get_or_insert_with(|| (Instant::now(), id.clone()));
                    }
                }
                "escape" => {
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
        #[cfg(target_os = "android")]
        if matches!(self.navigation.route(), Route::Details(_))
            && matches!(key, "up" | "down" | "left" | "right")
        {
            self.select_press = None;
            self.catalog
                .move_details_focus(key, self.launcher.app("com.stremio.one").is_some());
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "enter" {
            self.select_press
                .get_or_insert_with(|| (Instant::now(), self.navigation.focus().clone()));
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.navigation.back() {
            self.scroll_to_focus();
            #[cfg(target_os = "android")]
            self.catalog.close();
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
        let previous = self.navigation.focus().clone();
        self.navigation.move_focus(direction);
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
                    self.queue_scroll("vertical", self.scroll.clone(), to);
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
            let to = handle.bounds_for_item(index).map(|child| {
                let x = if child.size.width > bounds.size.width {
                    bounds.left() - child.left()
                } else if child.left() + offset.x < bounds.left() {
                    bounds.left() - child.left()
                } else if child.right() + offset.x > bounds.right() {
                    bounds.right() - child.right()
                } else {
                    offset.x
                };
                point(x, offset.y)
            });
            match to {
                Some(to) => self.queue_scroll(&row, handle, to),
                None => handle.scroll_to_item(index),
            }
        }
    }

    fn queue_scroll(&mut self, key: &str, handle: ScrollHandle, to: Point<Pixels>) {
        let near_target = |offset: Point<Pixels>| {
            (offset.x - to.x).abs() < px(0.5) && (offset.y - to.y).abs() < px(0.5)
        };
        if self
            .pending_scroll
            .get(key)
            .is_some_and(|pending| near_target(pending.to))
        {
            return;
        }
        self.pending_scroll.remove(key);
        if self
            .active_scroll
            .get(key)
            .is_some_and(|active| near_target(active.to))
        {
            return;
        }
        if near_target(handle.offset()) {
            self.active_scroll.remove(key);
            handle.set_offset(to);
            return;
        }
        self.scroll_token += 1;
        self.pending_scroll.insert(
            key.to_owned(),
            ScrollPending {
                handle,
                to,
                token: self.scroll_token,
            },
        );
    }

    fn start_pending_scrolls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_scroll.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_scroll);
        let now = Instant::now();
        let lead = std::time::Duration::from_millis(16);
        let started = now.checked_sub(lead).unwrap_or(now);
        let first_eased = ease_in_out((lead.as_secs_f32() / SMOOTH_SCROLL_SECS).min(1.0));
        for (key, pending) in pending {
            let from = pending.handle.offset();
            let token = pending.token;
            pending.handle.set_offset(point(
                from.x + (pending.to.x - from.x) * first_eased,
                from.y + (pending.to.y - from.y) * first_eased,
            ));
            self.active_scroll.insert(
                key.clone(),
                ScrollActive {
                    handle: pending.handle,
                    from,
                    to: pending.to,
                    started,
                    token,
                },
            );
            let home = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                Self::advance_scroll(home, key, token, window, cx);
            });
        }
        cx.notify();
    }

    fn advance_scroll(
        home: gpui::WeakEntity<Self>,
        key: String,
        token: u64,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(home) = home.upgrade() else {
            return;
        };
        let _ = home.update(cx, |home, cx| {
            let Some(active) = home.active_scroll.get(&key) else {
                return;
            };
            if active.token != token {
                // A newer scroll superseded this animation.
                return;
            }
            let handle = active.handle.clone();
            let (from, to) = (active.from, active.to);
            let elapsed = active.started.elapsed().as_secs_f32();
            let phase = (elapsed / SMOOTH_SCROLL_SECS).min(1.0);
            let eased = ease_in_out(phase);
            handle.set_offset(point(
                from.x + (to.x - from.x) * eased,
                from.y + (to.y - from.y) * eased,
            ));
            cx.notify();
            if phase < 1.0 {
                let key = key.clone();
                let home = cx.entity().downgrade();
                window.on_next_frame(move |window, cx| {
                    Self::advance_scroll(home, key, token, window, cx);
                });
            } else {
                home.active_scroll.remove(&key);
            }
        });
    }

    fn key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" {
            return;
        }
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
            if let Some((started, id)) = self.drawer_press.take()
                && self.drawer_selection.as_ref() == Some(&id)
                && self.launcher.matches(&self.search.read(cx).value(), &id)
            {
                if started.elapsed().as_millis() >= 500 {
                    self.navigation.open(Route::AppActions(id));
                    self.app_action = 0;
                    cx.notify();
                } else {
                    self.activate_drawer_selection(cx);
                }
                cx.stop_propagation();
            }
            return;
        }
        cx.stop_propagation();
        let Some((started, origin)) = self.select_press.take() else {
            return;
        };
        if &origin != self.navigation.focus() {
            return;
        }
        #[cfg(target_os = "android")]
        if matches!(self.navigation.route(), Route::Details(_)) {
            if self.catalog.play_focused
                && self
                    .catalog
                    .playable(self.launcher.app("com.stremio.one").is_some())
            {
                self.catalog.play();
            } else {
                self.navigation.back();
                self.catalog.close();
                self.scroll_to_focus();
                cx.notify();
            }
            return;
        }
        self.activate_home_target(origin, started.elapsed().as_millis() >= 500, window, cx);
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
        #[cfg(target_os = "android")]
        if let Some((id, entry)) = item
            .as_ref()
            .and_then(|id| self.catalog.entry(id).map(|entry| (id, entry)))
        {
            self.open_catalog_details(id.clone(), entry.clone(), window, cx);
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
/// spring value (0 when unfocused, 1 when settled, with overshoot clamped).
fn focus_ring(radius: f32, fraction: f32) -> gpui::Div {
    let fraction = fraction.clamp(0.0, 1.0);
    let ring_alpha = (0.84 * fraction * 255.0).round() as u32;
    let glow_alpha = (0.08 * fraction * 255.0).round() as u32;
    div()
        .absolute()
        .inset_0()
        .rounded(rems(radius))
        .border_1()
        .border_color(rgba(0xe6ebf400 + ring_alpha))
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
            "resting-card",
            &self.label,
            false,
            self.kind,
            self.artwork.clone(),
            self.progress,
            false,
        )
    }
}

struct CachedShelfCard {
    content: Entity<ShelfCard>,
    frame: u64,
}

fn card(
    key: impl Into<ElementId>,
    label: &str,
    focused: bool,
    kind: CardKind,
    artwork: Option<ImageSource>,
    progress: Option<f32>,
    animate_focus: bool,
) -> impl IntoElement {
    let (width, media) = match kind {
        CardKind::App | CardKind::AppBanner | CardKind::Action => (7.875, false),
        CardKind::Media => (12.375, true),
    };
    let show_label = media || artwork.is_none() || matches!(kind, CardKind::Action);
    let baked_media =
        cfg!(target_os = "android") && media && matches!(artwork, Some(ImageSource::Render(_)));
    let contents =
        || {
            div()
                .relative()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .when(!matches!(kind, CardKind::Action), |card| {
                    card.w(rems(width)).h(rems(width * 9.0 / 16.0))
                })
                .when(matches!(kind, CardKind::Action), |card| {
                    card.h(rems(2.5)).px_2()
                })
                .flex_none()
                .when(!baked_media, |card| {
                    card.rounded(rems(0.5625))
                        .bg(rgb(if focused { 0x262d38 } else { 0x181d26 }))
                })
                .when_some(artwork.clone(), |card, artwork| {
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
                            linear_color_stop(rgba(0x090c1200), 0.42),
                            linear_color_stop(rgba(0x090c12d8), 1.0),
                        ),
                    ))
                })
                .when(show_label, |card| {
                    card.child(
                        div()
                            .min_w_0()
                            .when(!matches!(kind, CardKind::Action), |copy| copy.w_full())
                            .px(rems(0.625))
                            .text_size(rems(0.875))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .when(media, |copy| copy.absolute().bottom(rems(0.625)))
                            .when(!media, |copy| copy.text_center())
                            .child(div().truncate().child(label.to_owned()))
                            .when_some(progress, |copy, fraction| {
                                copy.child(
                                    div()
                                        .mt_1()
                                        .h(px(2.0))
                                        .w_full()
                                        .rounded_full()
                                        .bg(rgba(0xffffff36))
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                                                .rounded_full()
                                                .bg(rgba(0xe6ebf4a8)),
                                        ),
                                )
                            }),
                    )
                })
        };
    if animate_focus {
        contents()
            .with_spring(key, focus_spring(focused), |card, value| {
                card.child(focus_ring(0.5625, value))
            })
            .into_any_element()
    } else {
        contents().into_any_element()
    }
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
) -> impl IntoElement {
    let banner = artwork.filter(|image| image.banner && !editing);
    let icon = artwork.filter(|image| !image.banner);
    div()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .when(editing, |tile| tile.h(rems(2.75)))
        .when(!editing, |tile| tile.w_full().aspect_ratio(16.0 / 9.0))
        .rounded(rems(0.5625))
        .bg(rgb(if focused { 0x262d38 } else { 0x181d26 }))
        .text_size(rems(0.8125))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .when_some(icon, |tile, icon| {
            tile.child(img(icon.image.clone()).size(rems(1.875)).flex_none())
        })
        .when_some(banner, |tile, banner| {
            tile.child(
                img(banner.image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(rems(0.5625))
                    .object_fit(ObjectFit::Contain),
            )
        })
        .when(banner.is_none(), |tile| {
            tile.child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
        })
        .when(editing, |tile| {
            tile.child(div().text_sm().text_color(rgb(0xaeb5c0)).child(if pinned {
                "Pinned"
            } else {
                "Available to pin"
            }))
        })
        .when(focused, |tile| tile.child(focus_ring(0.5625, 1.0)))
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(if self.preferences.compact_ui {
            14.4
        } else {
            16.0
        }));
        self.start_pending_scrolls(window, cx);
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
        let hero = {
            // Hero transitions keep enough foreground pixels stable to pay
            // for composition. The Earth backdrop uses the direct draw path.
            gpui_wgpu::set_screenroom_hero_visible(hero.is_some());
            gpui_wgpu::set_screenroom_home(self.navigation.route() == &Route::Home);
            hero.map(ImageSource::Render)
        };
        #[cfg(target_os = "linux")]
        let hero = match (self.navigation.route(), self.navigation.focus()) {
            (Route::Home, Focus::Shelf { item: Some(id), .. }) => self.demo_heroes.get(id).cloned(),
            _ => None,
        };
        #[cfg(not(any(target_os = "android", target_os = "linux")))]
        let hero = None;
        #[cfg(target_os = "android")]
        let details_artwork = matches!(self.navigation.route(), Route::Details(_))
            .then(|| self.details_artwork(window, cx));
        let home_focus = (self.navigation.route() == &Route::Home).then(|| self.navigation.focus());
        if self.rendered_focus.as_ref() != home_focus {
            self.exiting_focus = self
                .rendered_focus
                .take()
                .map(|focus| (focus, Instant::now()));
            self.rendered_focus = home_focus.cloned();
        }
        let exiting_focus = self.exiting_focus.as_ref().and_then(|(focus, started)| {
            (started.elapsed() < std::time::Duration::from_millis(400)).then_some(focus)
        });
        let focus = self.navigation.focus();
        let hero_title = match focus {
            Focus::Shelf { item: Some(id), .. } => self
                .launcher
                .app(id)
                .map(|app| app.label.as_str())
                .or_else(|| self.listings.get(id).map(|item| item.title.as_str())),
            _ => None,
        };
        #[cfg(target_os = "android")]
        let hero_title = hero_title.or_else(|| match focus {
            Focus::Shelf { item: Some(id), .. } => {
                self.catalog.entry(id).map(|entry| entry.title.as_str())
            }
            _ => None,
        });
        let viewport = window.viewport_size();
        let hero_height = viewport.height * if hero_title.is_some() { 0.43 } else { 0.27 };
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
        let backdrop_height: f32 = if hero_title.is_none() {
            0.38
        } else if self.preferences.glow {
            0.79
        } else {
            0.49
        };
        let title_font = if hero_height_rem < 9.375 {
            1.6875
        } else if hero_height_rem < 14.6875 {
            2.25
        } else {
            2.75
        };
        let title_lines = if hero_height_rem < 9.375 { 1 } else { 2 };
        let has_hero_title = hero_title.is_some();
        self.hero_title.update(cx, |view, cx| {
            view.set(hero_title, title_font, title_lines, cx);
        });
        self.hero_backdrop.update(cx, |backdrop, cx| {
            backdrop.set_target(
                hero,
                gpui::size(viewport.width, viewport.height * backdrop_height),
                cx,
            );
        });
        self.shelf_card_frame += 1;
        let shelf_card_frame = self.shelf_card_frame;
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
            .when(self.navigation.route() == &Route::Home, |view| {
                view.child(self.hero_backdrop.clone())
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .h(hero_height)
                        .when(hero::omitted_layer() == hero::OmitLayer::Foreground, |header| header.invisible())
                        .px(rems(2.25))
                        .pt(rems(0.75))
                        .pb(rems(if hero_height_rem < 9.375 { 0.5 } else { 1.1875 }))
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
                                                .bg(rgba(0x14192399))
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
                        .when(has_hero_title, |header| {
                            header.child(self.hero_title.clone())
                        }),
                )
                .child(
                    div()
                        .id("home-shelves")
                        .when(hero::omitted_layer() == hero::OmitLayer::Foreground, |shelves| shelves.invisible())
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .px(rems(2.25))
                        .pb(rems(1.25))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .children(self.shelves.iter().map(|shelf| {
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
                            let (card_width, visible_cards) = Self::shelf_card_window(shelf, self.horizontal_scroll.get(&shelf.id), window);
                            let cached_cards = self.shelf_cards.entry(shelf.id.clone()).or_default();
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .pt(rems(0.75))
                                .pb(rems(0.375))
                                .gap(rems(0.5625))
                                .when(!shelf.items.is_empty(), |shelf| {
                                    shelf.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(rems(0.5625))
                                            .text_size(rems(0.9375))
                                            .line_height(rems(1.25))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(label.to_owned())
                                            .when_some(provider, |heading, provider| {
                                                heading.child(
                                                    div()
                                                        .text_size(rems(0.6875))
                                                        .font_weight(gpui::FontWeight::NORMAL)
                                                        .text_color(rgb(0xaeb5c0))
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
                                        .overflow_x_scroll()
                                        .when_some(
                                            self.horizontal_scroll.get(&shelf.id),
                                            |row, scroll| row.track_scroll(scroll),
                                        )
                                        .when(shelf.items.is_empty(), |row| {
                                            row.child(Self::home_button(
                                                "Choose favorites",
                                                Focus::Shelf {
                                                    row: shelf.id.clone(),
                                                    item: None,
                                                },
                                                row_focus == Some(None),
                                                card(
                                                    "choose-favorites",
                                                    "Choose favorites",
                                                    row_focus == Some(None),
                                                    CardKind::Action,
                                                    None,
                                                    None,
                                                    row_focus == Some(None)
                                                        || matches!(exiting_focus, Some(Focus::Shelf { row, item: None }) if row == &shelf.id),
                                                ),
                                                cx,
                                            ))
                                        })
                                        .children(shelf.items.iter().enumerate().map(|(index, item)| {
                                            let focused = row_focus == Some(Some(item.as_str()));
                                            let exiting = matches!(
                                                exiting_focus,
                                                Some(Focus::Shelf { row, item: Some(previous) })
                                                    if row == &shelf.id && previous == item
                                            );
                                            if !focused && !exiting && !visible_cards.contains(&index) {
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
                                            let progress = self
                                                .listings
                                                .get(item)
                                                .and_then(|listing| listing.progress);
                                            let kind = match shelf.id.as_str() {
                                                "favorites" if app_artwork.is_some_and(|artwork| artwork.banner) => {
                                                    CardKind::AppBanner
                                                }
                                                "favorites" => CardKind::App,
                                                _ => CardKind::Media,
                                            };
                                            let contents = if focused || exiting {
                                                card(item.clone(), label, focused, kind, icon, progress, true)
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
                                                Focus::Shelf {
                                                    row: shelf.id.clone(),
                                                    item: Some(item.clone()),
                                                },
                                                focused,
                                                contents,
                                                cx,
                                            ).into_any_element()
                                        })),
                                )
                        })),
                )
                .when(
                    // Match the reference: in Reduced mode a scrolled shelf list
                    // gets a soft top fade so content does not touch the hero
                    // edge. In Ambient (glow) mode the list scrolls over the
                    // live backdrop with no band, so nothing is drawn here.
                    !self.preferences.glow && self.scroll.offset().y < px(0.0),
                    |view| {
                        view.child(
                            div()
                                .absolute()
                                .top(hero_height)
                                .left_0()
                                .right_0()
                                .h(rems(0.9375))
                                .bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d13b8), 0.0),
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
                view.child(
                    settings::panel_surface()
                        .flex()
                        .flex_col()
                        .gap(rems(1.125))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(settings::panel_heading(if editing {
                                    "Edit favorites"
                                } else {
                                    "All apps"
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .w(rems(19.0))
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
                                .gap(rems(0.8125))
                                .overflow_y_scroll()
                                .track_scroll(&self.drawer_scroll)
                                .when(matches.is_empty(), |list| list.child("No matching apps"))
                                .children(matches.chunks(columns).map(|row| {
                                    div().flex().flex_none().gap(rems(0.875)).children(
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
                                                            * (4.5
                                                                + 0.875 * (columns - 1) as f32))
                                                        / columns as f32))
                                                })
                                                .when(editing, |tile| tile.max_w(rems(32.0)))
                                                .child(drawer_tile(
                                                    &app.label, focused, artwork, editing, pinned,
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
                view.child(
                    div()
                        .absolute()
                        .top(px(110.0))
                        .left(px(110.0))
                        .right(px(110.0))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .rounded_lg()
                        .bg(rgb(0x232934))
                        .p_6()
                        .child(
                            div().text_xl().font_family("Instrument Serif").child(
                                self.launcher
                                    .app(id)
                                    .map_or("App unavailable", |app| app.label.as_str())
                                    .to_owned(),
                            ),
                        )
                        .when(self.launcher.app(id).is_some(), |panel| {
                            panel.children(options.iter().enumerate().map(|(index, label)| {
                                let focused = index == self.app_action;
                                modal_button(
                                    *label,
                                    focused,
                                    toolbar_button(label, focused),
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
                let position = draft.visible_position(&self.launcher, id).map_or_else(
                    || label.clone(),
                    |position| format!("{label} · {position} of {}", visible.len()),
                );
                view.child(
                    div()
                        .absolute()
                        .top(px(110.0))
                        .left(px(110.0))
                        .right(px(110.0))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .rounded_lg()
                        .bg(rgb(0x232934))
                        .p_6()
                        .child(
                            div()
                                .text_xl()
                                .font_family("Instrument Serif")
                                .child(position),
                        )
                        .child(
                            div()
                                .id("move-favorites")
                                .flex()
                                .gap_3()
                                .overflow_x_scroll()
                                .track_scroll(&self.move_scroll)
                                .children(visible.into_iter().map(|app| {
                                    let highlighted = app.id == *id;
                                    div()
                                        .flex()
                                        .flex_none()
                                        .flex_col()
                                        .items_center()
                                        .gap_2()
                                        .child(card(
                                            app.id.clone(),
                                            &app.label,
                                            highlighted,
                                            CardKind::App,
                                            None,
                                            None,
                                            highlighted,
                                        ))
                                })),
                        )
                        .child("Left and Right move the highlighted app. Back cancels.")
                        .child(modal_button(
                            "Save order",
                            true,
                            toolbar_button("Save order", true),
                            cx,
                            |home, window, cx| {
                                if matches!(home.navigation.route(), Route::MoveFavorite(_)) {
                                    home.select_press =
                                        Some((Instant::now(), home.navigation.focus().clone()));
                                    home.activate_pressed(window, cx);
                                }
                            },
                        )),
                )
            }
            _ => view,
        };
        self.shelf_cards.retain(|_, cards| {
            cards.retain(|_, card| card.frame == shelf_card_frame);
            !cards.is_empty()
        });
        let view = view.when_some(self.settings_controls(), |view, (title, controls)| {
            let panel = settings::element(
                title,
                &controls,
                self.settings_select,
                &self.preferences,
                &self.settings_scroll,
                cx,
            );
            #[cfg(target_os = "android")]
            let panel = panel.when_some(
                (title == "Sources")
                    .then_some(self.catalog.refresh_message)
                    .flatten(),
                |panel, message| panel.child(message),
            );
            if title == "Home button" {
                view.child(panel.children(self.home_status_lines()))
            } else {
                view.child(panel)
            }
        });
        #[cfg(target_os = "android")]
        let view = view.when(self.navigation.route() == &Route::TmdbToken, |view| {
            view.child(self.token_panel.element(cx))
        });
        #[cfg(target_os = "android")]
        let view = view.when_some(details_artwork, |view, (backdrop, poster)| {
            view.child(self.catalog.element(
                self.launcher.app("com.stremio.one").is_some(),
                backdrop,
                poster,
                window,
                cx,
            ))
        });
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
