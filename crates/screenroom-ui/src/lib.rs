use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Instant,
};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Image, ImageSource, KeyDownEvent, KeyUpEvent,
    Pixels, Point, Render, ScrollHandle, Subscription, Window, WindowOptions, div,
    linear_color_stop, linear_gradient, point, prelude::*, px, rems, rgb, rgba,
};
use gpui_kit::component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use screenroom_core::color::AmbientPalette;
use screenroom_core::launcher::Launcher;
use screenroom_core::library::{MediaKey, WatchlistItem};
use screenroom_core::motion::{ColorLerp, MotionTokens, Spring1D, Spring2D, ease_out_cubic};
use screenroom_core::navigation::{
    Direction, Focus, HomeNavigation, LongPressTracker, Route, Shelf,
};
use screenroom_core::rows::{DEFAULT_INITIAL_ROW, RowSource, SystemRow};
use screenroom_core::tv_listings::{CatalogKind, Listing, ListingSource};

#[cfg(target_os = "android")]
use tokio_util::task::AbortOnDropHandle;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod artwork;
mod catalog;
#[cfg(target_os = "linux")]
mod demo;
mod details_view;
mod drawer;
mod hero;
mod hero_stage;
mod home_rows;
mod layout;
mod modals;
mod onboarding;
mod preferences;
mod search;
mod settings;
mod shelves;
mod ten_foot;
mod theme;
#[cfg(any(target_os = "android", test))]
mod tile_bake;
mod tmdb_editor;
mod wallpapers;

pub(crate) use modals::modal_button;
pub(crate) use shelves::{focus_ring, same_image};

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

pub(crate) struct AppArtwork {
    image: Arc<Image>,
    banner: bool,
    #[cfg(target_os = "android")]
    banner_focused: Option<Arc<gpui::RenderImage>>,
    #[cfg(target_os = "android")]
    banner_unfocused: Option<Arc<gpui::RenderImage>>,
}

/// Continuously retargetable scroll spring attached to a shelf or vertical list.
struct ScrollSpring {
    handle: ScrollHandle,
    spring: Spring2D,
}

/// Continuously retargetable focus elevation spring for a single Home target.
pub(crate) struct FocusElevation {
    pub(crate) focus: Focus,
    pub(crate) spring: Spring1D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShelfRowKind {
    Favorites,
    Watchlist,
    WatchNext,
    AppChannel { is_continue: bool },
    Tmdb,
}

#[derive(Clone, Debug)]
pub(crate) struct ShelfMeta {
    pub(crate) title: String,
    pub(crate) subtitle: Option<String>,
    pub(crate) kind: ShelfRowKind,
    pub(crate) empty_message: Option<String>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PressTarget {
    Home(Focus),
    Drawer(String),
    Search,
}

pub(crate) struct HomeMotion {
    pub(crate) scroll_springs: BTreeMap<String, ScrollSpring>,
    pub(crate) focus_springs: Vec<FocusElevation>,
    pub(crate) ambient_accent: ColorLerp,
    pub(crate) ambient_shadow: ColorLerp,
    pub(crate) ambient_glow: ColorLerp,
    pub(crate) route_transition: Option<Instant>,
}

/// Wallpaper decode payload produced on a background thread. `ImageSource`
/// itself is not `Send` (it has a window-bound loader variant), so it is
/// materialized from this data on the UI thread via [`Home::wallpaper_source`].
struct WallpaperPayload {
    // Fully decoded render image + extracted palette (Android only).
    #[cfg(target_os = "android")]
    render: Option<(Arc<gpui::RenderImage>, AmbientPalette)>,
    format: gpui::ImageFormat,
    bytes: Vec<u8>,
    palette: AmbientPalette,
}

pub(crate) struct HomeBackdrop {
    pub(crate) earth_palette: AmbientPalette,
    pub(crate) artwork: ImageSource,
    pub(crate) screenroom_logo: ImageSource,
    pub(crate) active_wallpaper: String,
    pub(crate) wallpaper_previews: BTreeMap<&'static str, ImageSource>,
    pub(crate) wallpaper_previews_task: Option<gpui::Task<()>>,
    /// In-flight wallpaper load+decode; the decoded preset is applied on the
    /// UI thread when it completes.
    pub(crate) wallpaper_load_task: Option<gpui::Task<()>>,
    /// Preset whose load+decode is currently in flight. Kept separate from
    /// `active_wallpaper` so a failed load leaves the previous (working)
    /// wallpaper committed and the preset retryable.
    pub(crate) wallpaper_pending: Option<String>,
    pub(crate) _wallpaper_timer: gpui::Task<()>,
    pub(crate) hero_backdrop: Entity<hero::HeroBackdrop>,
    pub(crate) hero_stage: Entity<hero_stage::HeroStage>,
    #[cfg(target_os = "linux")]
    pub(crate) demo_heroes: BTreeMap<String, (ImageSource, AmbientPalette)>,
    #[cfg(target_os = "linux")]
    pub(crate) demo_tiles: BTreeMap<String, ImageSource>,
}

pub(crate) struct HomeShelves {
    pub(crate) items: Vec<Shelf>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) viewport: Option<gpui::Size<gpui::Pixels>>,
    pub(crate) horizontal_scroll: BTreeMap<String, ScrollHandle>,
    pub(crate) cards: BTreeMap<String, BTreeMap<String, shelves::CachedShelfCard>>,
    pub(crate) card_frame: u64,
    pub(crate) row_metadata: BTreeMap<String, ShelfMeta>,
    pub(crate) watchlist_index: HashMap<String, usize>,
}

#[derive(Default)]
pub(crate) struct ListingsState {
    pub(crate) entries: BTreeMap<String, Listing>,
    pub(crate) watch_next_ids: Vec<String>,
    pub(crate) channel_listing_ids: Vec<String>,
    pub(crate) discovered_channels: Vec<screenroom_core::tv_listings::ChannelMeta>,
    #[cfg(target_os = "android")]
    pub(crate) permission_denied: bool,
}

pub(crate) struct SettingsUi {
    pub(crate) motion: settings::SettingsMotion,
    pub(crate) scroll: ScrollHandle,
    pub(crate) pinned_scroll: ScrollHandle,
    pub(crate) right_targets: Vec<(screenroom_core::settings::SettingsTarget, usize)>,
    pub(crate) toast: Option<String>,
    pub(crate) toast_task: Option<gpui::Task<()>>,
    pub(crate) cache_size_task: Option<gpui::Task<()>>,
    pub(crate) clear_cache_task: Option<gpui::Task<()>>,
    pub(crate) row_name_input: Entity<InputState>,
    pub(crate) _row_name_events: Subscription,
}

#[cfg(target_os = "android")]
pub(crate) struct AndroidHost {
    pub(crate) media_artwork: artwork::MediaArtwork,
    pub(crate) loaded_preferences: bool,
    pub(crate) refresh: Option<gpui::Task<()>>,
    pub(crate) listings_refresh: Option<gpui::Task<()>>,
    pub(crate) home_status: Option<android::HomeStatus>,
    pub(crate) home_status_task: Option<gpui::Task<()>>,
    pub(crate) _host_events: gpui::Task<()>,
}

pub(crate) struct Home {
    keyboard_focus: FocusHandle,
    navigation: HomeNavigation,
    shelves: HomeShelves,
    motion: HomeMotion,
    backdrop: HomeBackdrop,
    #[cfg(target_os = "android")]
    android: AndroidHost,
    preferences: preferences::Preferences,
    settings: screenroom_core::settings::SettingsState,
    settings_ui: SettingsUi,
    clock: Entity<Clock>,
    press: LongPressTracker<PressTarget>,
    long_press_task: Option<gpui::Task<()>>,
    search: Entity<InputState>,
    global_search_input: Entity<InputState>,
    global_search: search::SearchState,
    launcher: Launcher,
    app_artwork: BTreeMap<String, AppArtwork>,
    drawer: drawer::DrawerState,
    overlay: modals::OverlayState,
    listings: ListingsState,
    catalog: catalog::Catalog,
    active_rem_size: f32,
    _search_events: Subscription,
    _search_observer: Subscription,
    _global_search_events: Subscription,
    _global_search_observer: Subscription,
    _activation: Subscription,
    onboarding: Option<Entity<onboarding::OnboardingView>>,
    _onboarding_sub: Option<Subscription>,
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
                home.on_drawer_search_change(cx);
            }
            if matches!(event, InputEvent::PressEnter { .. }) && home.drawer_open() {
                home.drawer.selection = None;
                home.cancel_long_press();
                home.press.cancel();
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
        let search_observer = cx.observe_in(&search, window, |home, _, _, cx| {
            home.on_drawer_search_change(cx);
        });
        let global_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search movies, shows, Watchlist, channels & apps")
        });
        let global_search_events = cx.subscribe_in(
            &global_search_input,
            window,
            |home, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    home.on_global_search_change(window, cx);
                }
                if matches!(event, InputEvent::PressEnter { .. })
                    && home.navigation.route() == &Route::Search
                {
                    // Android IMEs deliver composed text without an
                    // `InputEvent::Change`, so sync the query at Enter before
                    // building groups or the live query gate stays stale.
                    home.on_global_search_change(window, cx);
                    let lengths: Vec<usize> = home
                        .ensure_search_groups(cx)
                        .iter()
                        .map(|g| g.items.len())
                        .collect();
                    let columns = home.search_columns(window);
                    let next = search::move_search_selection(None, &lengths, "down", columns);
                    home.global_search.selected = next;
                    if next.is_some() {
                        home.keyboard_focus.focus(window, cx);
                    }
                    cx.notify();
                }
                #[cfg(target_os = "android")]
                match event {
                    InputEvent::Focus => gpui_mobile::show_keyboard(),
                    InputEvent::Blur => gpui_mobile::hide_keyboard(),
                    _ => {}
                }
            },
        );
        let global_search_observer =
            cx.observe_in(&global_search_input, window, |home, _, window, cx| {
                home.on_global_search_change(window, cx);
            });
        let row_name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Row title"));
        let row_name_events =
            cx.subscribe_in(&row_name_input, window, |home, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && home.navigation.route() == &Route::Settings
                {
                    match home.settings.modal {
                        Some(screenroom_core::settings::SettingsModal::RenameRow { .. }) => {
                            home.commit_row_rename_modal(window, cx);
                        }
                        Some(screenroom_core::settings::SettingsModal::TmdbTitle { .. }) => {
                            home.commit_tmdb_title_modal(window, cx);
                        }
                        _ => {}
                    }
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
                home.press.reset();
            } else {
                #[cfg(target_os = "android")]
                {
                    if !home.android.loaded_preferences && home.android.refresh.is_none() {
                        home.refresh_apps(window, _cx);
                    }
                    home.refresh_listings(window, _cx);
                    home.ensure_nearby_tmdb_rows(false, window, _cx);
                    // Returning from Android Overlay/Accessibility/Default
                    // Home settings can change permission and role state;
                    // re-check so the System status pills do not go stale.
                    home.refresh_home_status(_cx);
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
                                // Host navigation is inert while the first-run
                                // wizard is open so returning from Android
                                // permission dialogs in Step 4 does not exit
                                // onboarding.
                                if !host_navigation_allowed(home.navigation.route()) {
                                    return;
                                }
                                home.catalog.close();
                                home.settings.reset_transients();
                                home.overlay = modals::OverlayState::None;
                                home.navigation.home();
                                home.cancel_long_press();
                                home.press.reset();
                                home.keyboard_focus.focus(window, cx);
                                home.scroll_to_focus();
                                home.maybe_match_focused_media(window, cx);
                                home.ensure_nearby_tmdb_rows(false, window, cx);
                                cx.notify();
                            }
                            android::HostEvent::AllApps => {
                                // Same onboarding guard as Home: toggling the
                                // app drawer would call navigation.home() and
                                // bypass (or orphan) the wizard.
                                if !host_navigation_allowed(home.navigation.route()) {
                                    return;
                                }
                                home.toggle_all_apps(window, cx);
                            }
                            android::HostEvent::Search => {
                                // Same onboarding guard as Home: pushing the
                                // search route on top of onboarding would leave
                                // all D-pad input dead when backing out.
                                if !host_navigation_allowed(home.navigation.route()) {
                                    return;
                                }
                                home.open_search(window, cx);
                            }
                            android::HostEvent::PackagesChanged => home.refresh_apps(window, cx),
                            android::HostEvent::ListingsChanged => {
                                home.refresh_listings(window, cx)
                            }
                            android::HostEvent::BackupExported(outcome) => {
                                use crate::preferences::BackupExportOutcome;
                                match outcome {
                                    BackupExportOutcome::Saved => {
                                        home.show_settings_toast("Backup saved", cx);
                                    }
                                    BackupExportOutcome::Cancelled => {
                                        // The user dismissed the create-document
                                        // picker; exporting nothing is the
                                        // intended outcome, stay silent.
                                    }
                                    BackupExportOutcome::NoPicker => {
                                        home.show_settings_toast(
                                            "No file picker is installed; install a documents app to export a backup",
                                            cx,
                                        );
                                    }
                                    BackupExportOutcome::WriteFailed => {
                                        home.show_settings_toast("Backup was not saved", cx);
                                    }
                                }
                            }
                            android::HostEvent::BackupImported(payload) => {
                                home.backup_import_finished(payload, window, cx)
                            }
                        });
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let default_wallpaper = wallpapers::default_preset();
        // Startup has no previous wallpaper to preserve, so a failed initial
        // load falls back to blank payload rather than aborting construction.
        let initial_payload =
            Self::load_wallpaper(default_wallpaper).unwrap_or_else(|| WallpaperPayload {
                #[cfg(target_os = "android")]
                render: None,
                format: default_wallpaper.format,
                bytes: Vec::new(),
                palette: default_wallpaper.palette,
            });
        let (fallback_artwork, earth_palette) = Self::wallpaper_source(initial_payload);
        let hero_backdrop =
            cx.new(|_| hero::HeroBackdrop::new(fallback_artwork.clone(), earth_palette));
        let hero_stage = cx.new(|_| hero_stage::HeroStage::new());
        let wallpaper_timer = cx.spawn(async move |home, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(30))
                    .await;
                if home
                    .update(cx, |home, cx| {
                        // Only wake render when the wallpaper preset actually
                        // rotated; keeps idle frames at zero between rotations.
                        if home.sync_wallpaper(cx) {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut home = Self {
            keyboard_focus: cx.focus_handle(),
            navigation: HomeNavigation::with_preferred_row(
                shelves.clone(),
                Some(DEFAULT_INITIAL_ROW.to_owned()),
            ),
            shelves: HomeShelves {
                items: shelves,
                scroll: ScrollHandle::new(),
                viewport: None,
                horizontal_scroll: BTreeMap::new(),
                cards: BTreeMap::new(),
                card_frame: 0,
                row_metadata: BTreeMap::new(),
                watchlist_index: HashMap::new(),
            },
            motion: HomeMotion {
                scroll_springs: BTreeMap::new(),
                focus_springs: Vec::new(),
                ambient_accent: ColorLerp::new(earth_palette.accent, MotionTokens::AMBIENT_COLOR),
                ambient_shadow: ColorLerp::new(
                    earth_palette.shadow,
                    std::time::Duration::from_millis(140),
                ),
                ambient_glow: ColorLerp::new(earth_palette.glow_tint, MotionTokens::AMBIENT_COLOR),
                route_transition: None,
            },
            backdrop: HomeBackdrop {
                earth_palette,
                artwork: fallback_artwork,
                screenroom_logo: ImageSource::Image(Arc::new(Image::from_bytes(
                    gpui::ImageFormat::Png,
                    include_bytes!("../assets/screenroom-logo.png").to_vec(),
                ))),
                active_wallpaper: default_wallpaper.id.to_owned(),
                wallpaper_previews: BTreeMap::new(),
                wallpaper_previews_task: None,
                wallpaper_load_task: None,
                wallpaper_pending: None,
                _wallpaper_timer: wallpaper_timer,
                hero_backdrop,
                hero_stage,
                #[cfg(target_os = "linux")]
                demo_heroes: BTreeMap::new(),
                #[cfg(target_os = "linux")]
                demo_tiles: BTreeMap::new(),
            },
            #[cfg(target_os = "android")]
            android: AndroidHost {
                media_artwork: artwork::MediaArtwork::default(),
                loaded_preferences: false,
                refresh: None,
                listings_refresh: None,
                home_status: None,
                home_status_task: None,
                _host_events: host_events,
            },
            preferences: preferences::Preferences::default(),
            settings: screenroom_core::settings::SettingsState::default(),
            settings_ui: SettingsUi {
                motion: settings::SettingsMotion::default(),
                scroll: ScrollHandle::new(),
                pinned_scroll: ScrollHandle::new(),
                right_targets: Vec::new(),
                toast: None,
                toast_task: None,
                cache_size_task: None,
                clear_cache_task: None,
                row_name_input,
                _row_name_events: row_name_events,
            },
            clock: cx.new(Clock::new),
            press: LongPressTracker::new(),
            long_press_task: None,
            search,
            global_search_input,
            global_search: search::SearchState::default(),
            launcher: Launcher::default(),
            app_artwork: BTreeMap::new(),
            drawer: drawer::DrawerState::default(),
            overlay: modals::OverlayState::default(),
            listings: ListingsState::default(),
            catalog: catalog::Catalog::default(),
            active_rem_size: 16.0,
            _search_events: search_events,
            _search_observer: search_observer,
            _global_search_events: global_search_events,
            _global_search_observer: global_search_observer,
            _activation: activation,
            onboarding: None,
            _onboarding_sub: None,
        };
        home.sync_clock(cx);
        #[cfg(target_os = "android")]
        {
            home.refresh_apps(window, cx);
            home.refresh_listings(window, cx);
            // No ensure_nearby_tmdb_rows here: preferences have not loaded
            // yet, and running the pass would prune every custom row's disk
            // cache against only the default rows. refresh_apps re-invokes
            // it once the settings snapshot arrives.
            if android::consume_pending_all_apps() {
                home.open_drawer(Route::AppDrawer, window, cx);
            }
        }
        #[cfg(target_os = "linux")]
        {
            use screenroom_core::launcher::TvApp;
            home.launcher.replace_apps(
                [
                    ("com.amazon.amazonvideo.livingroom", "Prime Video"),
                    ("com.netflix.ninja", "Netflix"),
                    ("com.stremio.one", "Stremio"),
                    ("org.smarttube.stable", "SmartTube"),
                    ("org.jellyfin.androidtv", "Jellyfin"),
                    ("com.plexapp.android", "Plex"),
                    ("com.disney.disneyplus", "Disney+"),
                    ("prime", "Prime Video (Fixture)"),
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
        #[cfg(target_os = "linux")]
        if std::env::var_os("SCREENROOM_ONBOARDING").is_some() {
            home.preferences.completed_onboarding = false;
            home.open_onboarding(window, cx);
        }
        home.maybe_match_focused_media(window, cx);
        home
    }

    pub(crate) fn sync_clock(&mut self, cx: &mut Context<Self>) {
        let clock24 = self.preferences.clock24;
        if self.clock.read(cx).use_24_hours != clock24 {
            self.clock.update(cx, |clock, cx| {
                clock.use_24_hours = clock24;
                clock.update_label(cx);
            });
        }
    }

    pub(crate) fn maybe_match_focused_media(&mut self, window: &Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        if self.navigation.route() == &Route::Home {
            self.match_focused_media(window, cx);
        }
        #[cfg(not(target_os = "android"))]
        let _ = (window, cx);
    }

    #[cfg(target_os = "android")]
    fn refresh_apps(&mut self, window: &Window, cx: &mut Context<Self>) {
        let snapshot = cx
            .background_executor()
            .spawn(async { android::launcher_snapshot() });
        self.android.refresh = Some(cx.spawn_in(
            window,
            async move |home, cx| match snapshot.await {
                Ok(snapshot) => {
                    let _ = cx.update(|window, cx| {
                        let _ = home.update(cx, |home, cx| {
                            home.android.refresh = None;
                            home.launcher.replace_apps(snapshot.apps);
                            let old_artwork =
                                std::mem::replace(&mut home.app_artwork, snapshot.artwork);
                            for (_, art) in old_artwork {
                                if let Some(image) = art.banner_focused {
                                    let _ = window.drop_image(image);
                                }
                                if let Some(image) = art.banner_unfocused {
                                    let _ = window.drop_image(image);
                                }
                            }
                            let initial_load = !home.android.loaded_preferences;
                            if initial_load {
                                let favorites = snapshot.favorites.unwrap_or_else(|| {
                                    default_favorites_for_installed(home.launcher.apps())
                                });
                                home.launcher.restore_favorites(favorites);
                                home.preferences = snapshot.settings;
                                home.sync_clock(cx);
                                home.sync_wallpaper(cx);
                                home.android.loaded_preferences = true;
                                // Long-running cache hygiene: before anything
                                // renders, trim a preexisting artwork cache
                                // (including anything an older build left
                                // over) down to the configured bound.
                                let cache_max_bytes = home.preferences.media_cache_max_bytes;
                                cx.background_executor()
                                    .spawn(async move {
                                        crate::artwork::enforce_artwork_cache(
                                            android::artwork_cache_dir(),
                                            cache_max_bytes,
                                            screenroom_core::cache_policy::max_files_for_bytes(
                                                cache_max_bytes,
                                            ),
                                        );
                                    })
                                    .detach();
                            }
                            home.sync_shelves();
                            if initial_load && !home.preferences.completed_onboarding {
                                home.open_onboarding(window, cx);
                            } else if initial_load && home.navigation.route() == &Route::Home {
                                home.navigation.home();
                                home.scroll_to_focus();
                            }
                            home.ensure_nearby_tmdb_rows(false, window, cx);
                            cx.notify();
                        });
                    });
                }
                Err(error) => {
                    let _ = home.update(cx, |home, _| home.android.refresh = None);
                    log::error!("Could not refresh installed apps: {error}");
                }
            },
        ));
    }

    #[cfg(target_os = "android")]
    fn refresh_listings(&mut self, window: &Window, cx: &mut Context<Self>) {
        let query = cx
            .background_executor()
            .spawn(async { android::tv_listings() });
        self.android.listings_refresh =
            Some(
                cx.spawn_in(window, async move |home, cx| match query.await {
                    Ok(result) => {
                        let _ = cx.update(|window, cx| {
                            let _ = home.update(cx, |home, cx| {
                                let permission_denied =
                                    matches!(&result, android::ListingsResult::PermissionDenied);
                                let parsed = match result {
                                    android::ListingsResult::Available(parsed) => parsed,
                                    android::ListingsResult::PermissionDenied => Default::default(),
                                };
                                let permission_changed =
                                    home.listings.permission_denied != permission_denied;
                                home.listings.permission_denied = permission_denied;
                                let listings_changed = home.replace_listings(parsed);
                                if listings_changed || permission_changed {
                                    home.sync_shelves();
                                    home.maybe_match_focused_media(window, cx);
                                    cx.notify();
                                }
                                // Keep the onboarding step-2 channel list in
                                // sync even when onboarding opened before the
                                // listings arrived.
                                if let Some(view) = home.onboarding.clone() {
                                    view.update(cx, |view, cx| {
                                        view.set_discovered_channels(
                                            &home.listings.discovered_channels,
                                            home.listings.entries.values(),
                                            cx,
                                        );
                                    });
                                }
                            });
                        });
                    }
                    Err(error) => log::warn!("TV listings unavailable: {error}"),
                }),
            );
    }

    #[cfg(target_os = "android")]
    fn replace_listings(&mut self, parsed: screenroom_core::tv_listings::ParsedListings) -> bool {
        let watch_next_ids: Vec<String> = parsed.watch_next.iter().map(|l| l.id.clone()).collect();
        let channel_listing_ids: Vec<String> = parsed
            .channel_listings
            .iter()
            .map(|l| l.id.clone())
            .collect();
        let listings: BTreeMap<String, Listing> = parsed
            .watch_next
            .into_iter()
            .chain(parsed.channel_listings)
            .map(|listing| (listing.id.clone(), listing))
            .collect();
        if self.listings.entries == listings
            && self.listings.watch_next_ids == watch_next_ids
            && self.listings.channel_listing_ids == channel_listing_ids
            && self.listings.discovered_channels == parsed.channels
        {
            return false;
        }
        self.listings.watch_next_ids = watch_next_ids;
        self.listings.channel_listing_ids = channel_listing_ids;
        self.listings.discovered_channels = parsed.channels;
        self.listings.entries = listings;
        self.catalog.invalidate_artwork_matches();
        true
    }

    pub(crate) fn is_favorites_row(&self, row_id: &str) -> bool {
        self.shelves
            .row_metadata
            .get(row_id)
            .is_some_and(|meta| meta.kind == ShelfRowKind::Favorites)
    }

    fn sync_shelves(&mut self) {
        #[cfg(target_os = "android")]
        self.android.media_artwork.invalidate_requests();
        self.shelves.watchlist_index.clear();
        for (idx, item) in self.preferences.library.watchlist.iter().enumerate() {
            let visible = item.is_available(|pkg: &str| self.launcher.app(pkg).is_some())
                && !self.preferences.is_media_hidden(&item.media_key())
                && item.tmdb_ref().is_none_or(|(kind, id)| {
                    !self.preferences.is_media_hidden(&MediaKey::tmdb(kind, id))
                });
            if visible {
                self.shelves
                    .watchlist_index
                    .entry(watchlist_item_id(item))
                    .or_insert(idx);
            }
        }

        let mut next_shelves = Vec::new();
        let mut next_meta = BTreeMap::new();

        for row in &self.preferences.rows {
            if !row.enabled {
                continue;
            }
            match &row.source {
                RowSource::System(SystemRow::Favorites) => {
                    let items: Vec<String> = self
                        .launcher
                        .visible_favorites()
                        .map(|app| app.id.clone())
                        .collect();
                    next_meta.insert(
                        row.id.clone(),
                        ShelfMeta {
                            title: row.title.clone(),
                            subtitle: None,
                            kind: ShelfRowKind::Favorites,
                            empty_message: None,
                        },
                    );
                    next_shelves.push(Shelf {
                        id: row.id.clone(),
                        items,
                        visible: true,
                        show_empty_target: true,
                    });
                }
                RowSource::System(SystemRow::Watchlist) => {
                    let items: Vec<String> = self
                        .preferences
                        .visible_watchlist(|pkg| self.launcher.app(pkg).is_some())
                        .map(watchlist_item_id)
                        .collect();
                    if !items.is_empty() {
                        next_meta.insert(
                            row.id.clone(),
                            ShelfMeta {
                                title: row.title.clone(),
                                subtitle: None,
                                kind: ShelfRowKind::Watchlist,
                                empty_message: None,
                            },
                        );
                        next_shelves.push(Shelf {
                            id: row.id.clone(),
                            items,
                            visible: true,
                            show_empty_target: false,
                        });
                    }
                }
                RowSource::System(SystemRow::WatchNext) => {
                    let mut watched: Vec<(&String, Option<i64>)> = self
                        .listings
                        .watch_next_ids
                        .iter()
                        .filter_map(|id| {
                            self.listings
                                .entries
                                .get(id)
                                .filter(|item| {
                                    !self.preferences.is_listing_hidden(&item.id, item.played)
                                })
                                .map(|item| (id, item.played))
                        })
                        .collect();
                    watched.sort_by_key(|(_, time)| std::cmp::Reverse(*time));
                    if !watched.is_empty() {
                        next_meta.insert(
                            row.id.clone(),
                            ShelfMeta {
                                title: row.title.clone(),
                                subtitle: None,
                                kind: ShelfRowKind::WatchNext,
                                empty_message: None,
                            },
                        );
                        next_shelves.push(Shelf {
                            id: row.id.clone(),
                            items: watched.into_iter().map(|(id, _)| id.clone()).collect(),
                            visible: true,
                            show_empty_target: false,
                        });
                    }
                }
                RowSource::AppChannel(channel_key) => {
                    let is_continue = channel_key
                        .display_name
                        .as_deref()
                        .is_some_and(|name| name.eq_ignore_ascii_case("Continue Watching"));
                    let mut subtitle: Option<String> = None;
                    let items: Vec<String> = self
                        .listings
                        .channel_listing_ids
                        .iter()
                        .filter_map(|id| {
                            let item = self.listings.entries.get(id)?;
                            let ListingSource::Channel(item_key) = &item.source else {
                                return None;
                            };
                            if !channel_key.matches(item_key)
                                || self.preferences.is_listing_hidden(&item.id, item.played)
                            {
                                return None;
                            }
                            if !is_continue {
                                #[cfg(target_os = "android")]
                                let matched_tmdb = self
                                    .catalog
                                    .matched_artwork(id)
                                    .map(|e| (kind_to_catalog(e.kind), e.id));
                                #[cfg(not(target_os = "android"))]
                                let matched_tmdb = None;
                                if self.preferences.is_listing_media_hidden(item, matched_tmdb) {
                                    return None;
                                }
                            }
                            if subtitle.is_none() {
                                subtitle = Some(item.publisher.clone());
                            }
                            Some(id.clone())
                        })
                        .collect();
                    if !items.is_empty() {
                        next_meta.insert(
                            row.id.clone(),
                            ShelfMeta {
                                title: row.title.clone(),
                                subtitle,
                                kind: ShelfRowKind::AppChannel { is_continue },
                                empty_message: None,
                            },
                        );
                        next_shelves.push(Shelf {
                            id: row.id.clone(),
                            items,
                            visible: true,
                            show_empty_target: false,
                        });
                    }
                }
                RowSource::Tmdb(_) => {
                    let items: Vec<String> = self
                        .catalog
                        .row_entries(&row.id)
                        .iter()
                        .filter(|entry| {
                            !self.preferences.is_media_hidden(&MediaKey::tmdb(
                                kind_to_catalog(entry.kind),
                                entry.id,
                            ))
                        })
                        .map(catalog::entry_id)
                        .collect();
                    #[cfg(target_os = "android")]
                    let empty_message = if !items.is_empty() {
                        None
                    } else if self.catalog.in_flight_rows.contains(&row.id) {
                        Some("Loading recommendations…".to_owned())
                    } else if matches!(
                        self.catalog.row_states.get(&row.id),
                        Some(catalog::RowFetchState::Failed(_))
                    ) {
                        Some(
                            "Could not load this row. Check TMDB settings or connection."
                                .to_owned(),
                        )
                    } else if self.catalog.row_states.contains_key(&row.id) {
                        Some("No titles match this row yet.".to_owned())
                    } else {
                        Some("Loading recommendations…".to_owned())
                    };
                    #[cfg(not(target_os = "android"))]
                    let empty_message = items
                        .is_empty()
                        .then(|| "No titles match this row yet.".to_owned());
                    next_meta.insert(
                        row.id.clone(),
                        ShelfMeta {
                            title: row.title.clone(),
                            subtitle: None,
                            kind: ShelfRowKind::Tmdb,
                            empty_message,
                        },
                    );
                    next_shelves.push(Shelf {
                        id: row.id.clone(),
                        items,
                        visible: true,
                        show_empty_target: false,
                    });
                }
            }
        }

        self.shelves.row_metadata = next_meta;
        self.shelves.items = next_shelves;
        self.shelves
            .horizontal_scroll
            .retain(|id, _| self.shelves.items.iter().any(|row| &row.id == id));
        for shelf in &self.shelves.items {
            self.shelves
                .horizontal_scroll
                .entry(shelf.id.clone())
                .or_default();
        }
        self.navigation
            .set_preferred_initial_row(self.preferences.preferred_initial_row.clone());
        self.navigation.replace_shelves(self.shelves.items.clone());
        self.invalidate_search_cache();
        self.scroll_to_focus();
    }

    /// Loads the asset bytes (JNI round-trip on Android) and decodes them.
    /// Runs on a background thread only. Returns `None` when the asset cannot
    /// be read or the decoded artwork is invalid so the caller keeps the
    /// current wallpaper instead of committing a blank image.
    fn load_wallpaper(preset: &wallpapers::WallpaperPreset) -> Option<WallpaperPayload> {
        let bytes = wallpapers::load_bytes(preset)?;
        if bytes.is_empty() {
            return None;
        }
        #[cfg(target_os = "android")]
        let render = Some(artwork::decode_earth(&bytes)?);
        Some(WallpaperPayload {
            #[cfg(target_os = "android")]
            render,
            format: preset.format,
            bytes,
            palette: preset.palette,
        })
    }

    fn wallpaper_source(payload: WallpaperPayload) -> (ImageSource, AmbientPalette) {
        #[cfg(target_os = "android")]
        if let Some((image, palette)) = payload.render {
            return (ImageSource::Render(image), palette);
        }
        (
            ImageSource::Image(Arc::new(Image::from_bytes(payload.format, payload.bytes))),
            payload.palette,
        )
    }

    /// Releases the sprite-atlas texture of a replaced `ImageSource::Render`
    /// image. Sources that decode lazily from bytes carry no pre-rendered GPU
    /// texture of their own.
    fn drop_render_image(cx: &mut App, source: ImageSource) {
        if let ImageSource::Render(image) = source {
            cx.drop_image(image, None);
        }
    }
    /// Syncs the active wallpaper with the current rotation. Returns whether
    /// the preset actually changed, so periodic callers can skip notifying
    /// (and waking render) when nothing rotated.
    ///
    /// Loading the asset bytes (a JNI round-trip on Android) and decoding is
    /// done on a background thread; the decoded result is applied back on the
    /// UI thread so scrubbing the Wallpaper Set strip and 5-minute rotations
    /// never block render. `active_wallpaper` is only committed once valid
    /// artwork has decoded, so a failed load leaves the previous wallpaper on
    /// screen and the preset retryable instead of wedged.
    pub(crate) fn sync_wallpaper(&mut self, cx: &mut Context<Self>) -> bool {
        let preset =
            wallpapers::image_for_set(&self.preferences.wallpaper, wallpapers::current_rotation());
        if self.backdrop.active_wallpaper == preset.id
            || self.backdrop.wallpaper_pending.as_deref() == Some(preset.id)
        {
            return false;
        }
        // Track the in-flight target separately from `active_wallpaper` so
        // repeat calls while a decode is running do not spawn duplicate work;
        // a stale result is discarded at apply time if the user has already
        // moved to another preset.
        self.backdrop.wallpaper_pending = Some(preset.id.to_owned());
        let preset = *preset;
        #[cfg(target_os = "android")]
        let work: std::pin::Pin<
            Box<dyn std::future::Future<Output = Option<WallpaperPayload>> + Send>,
        > = {
            // Same pattern as artwork/catalog loading: MEDIA_RUNTIME workers
            // may attach to the JVM for the JNI asset read. The JNI asset
            // read and the WebP/JPEG decode block their thread, so run them
            // via spawn_blocking instead of stalling one of the runtime's two
            // async workers. AbortOnDropHandle cancels the tokio task if the
            // outer task is dropped. A join error (cancelled or panicked
            // decode) maps to None and keeps the current wallpaper on screen.
            match &*MEDIA_RUNTIME {
                Ok(runtime) => {
                    let task = AbortOnDropHandle::new(runtime.spawn(async move {
                        tokio::task::spawn_blocking(move || Self::load_wallpaper(&preset))
                            .await
                            .ok()
                            .flatten()
                    }));
                    Box::pin(async move { task.await.ok().flatten() })
                }
                Err(_) => {
                    let task = cx
                        .background_executor()
                        .spawn(async move { Self::load_wallpaper(&preset) });
                    Box::pin(async move { task.await })
                }
            }
        };
        #[cfg(not(target_os = "android"))]
        let work: std::pin::Pin<
            Box<dyn std::future::Future<Output = Option<WallpaperPayload>> + Send>,
        > = {
            let task = cx
                .background_executor()
                .spawn(async move { Self::load_wallpaper(&preset) });
            Box::pin(async move { task.await })
        };
        self.backdrop.wallpaper_load_task = Some(cx.spawn(async move |home, cx| {
            let payload = work.await;
            let _ = home.update(cx, |home, cx| {
                // Skip stale results: only apply (or revert) if this preset is
                // still the in-flight target; a newer load owns the slot.
                if home.backdrop.wallpaper_pending.as_deref() != Some(preset.id) {
                    return;
                }
                home.backdrop.wallpaper_pending = None;
                home.backdrop.wallpaper_load_task = None;
                // The load already validated the bytes (and the decode on
                // Android), so committing here cannot overwrite a working
                // wallpaper with a blank image; failures return None above and
                // leave `active_wallpaper` untouched so the preset retries.
                let Some(payload) = payload else {
                    return;
                };
                let (artwork, palette) = Self::wallpaper_source(payload);
                let replaced_artwork =
                    std::mem::replace(&mut home.backdrop.artwork, artwork.clone());
                home.backdrop.earth_palette = palette;
                let replaced_fallback = home.backdrop.hero_backdrop.update(cx, |backdrop, cx| {
                    backdrop.set_fallback(artwork, palette, cx)
                });
                // Release the GPU textures of the replaced wallpaper images;
                // otherwise every rotation or Wallpaper Set scrub leaks a
                // 960x640 texture until shutdown.
                Self::drop_render_image(cx, replaced_artwork);
                if let Some(replaced_fallback) = replaced_fallback {
                    Self::drop_render_image(cx, replaced_fallback);
                }
                cx.notify();
            });
        }));
        true
    }

    pub(crate) fn save_favorites(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        {
            self.android.loaded_preferences = true;
            android::save_favorites(self.launcher.favorite_ids());
        }
        self.sync_shelves();
        cx.notify();
    }

    pub(crate) fn open_onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let apps = self.launcher.apps().to_vec();
        let initial_favs = if self.launcher.favorite_ids().is_empty() {
            default_favorites_for_installed(&apps)
        } else {
            self.launcher.favorite_ids().to_vec()
        };
        let view = cx.new(|cx| {
            onboarding::OnboardingView::new(
                apps,
                initial_favs,
                &self.app_artwork,
                &self.listings.discovered_channels,
                self.listings.entries.values(),
                &self.preferences,
                self.backdrop.screenroom_logo.clone(),
                self.backdrop.earth_palette,
                cx,
            )
        });
        let sub = cx.subscribe_in(&view, window, |home, _, event, window, cx| {
            match event {
                onboarding::OnboardingFinished::Completed(result) => {
                    home.launcher.restore_favorites(result.favorites.clone());
                    home.preferences.rows = result.rows.clone();
                    home.preferences.preferred_initial_row = result.preferred_initial_row.clone();
                    home.preferences.glow = result.glow;
                    home.preferences.compact_ui = result.compact_ui;
                }
                onboarding::OnboardingFinished::Skipped => {
                    if home.launcher.favorite_ids().is_empty() {
                        let defaults = default_favorites_for_installed(home.launcher.apps());
                        home.launcher.restore_favorites(defaults);
                    }
                }
            }
            home.preferences.completed_onboarding = true;
            home.onboarding = None;
            home._onboarding_sub = None;
            home.navigation.home();
            home.save_favorites(cx);
            home.apply_preferences(window, cx);
            home.keyboard_focus.focus(window, cx);
            home.scroll_to_focus();
            home.maybe_match_focused_media(window, cx);
            cx.notify();
        });
        let focus = view.read(cx).focus_handle(cx);
        self.onboarding = Some(view);
        self._onboarding_sub = Some(sub);
        self.navigation.open(Route::Onboarding);
        focus.focus(window, cx);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.navigation.route() == &Route::Onboarding {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "all_apps" {
            if !event.is_held {
                self.toggle_all_apps(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if key == "enter" && self.press.is_suppressed() {
            cx.stop_propagation();
            return;
        }
        if self.settings_open() {
            if self
                .settings_ui
                .row_name_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                if matches!(key, "up" | "down" | "escape") {
                    self.settings_key_down(key, window, cx);
                    cx.stop_propagation();
                }
                return;
            }
            // While a modal is open, Enter belongs to the modal's selection
            // (genre pills, Done, row actions); only field-level activation
            // defers Enter to key-up via `press`.
            if self.settings.modal.is_some() || key != "enter" {
                self.settings_key_down(key, window, cx);
            } else if !event.is_held {
                self.press
                    .ensure(PressTarget::Home(self.navigation.focus().clone()));
            }
            cx.stop_propagation();
            return;
        }
        if self.overlay_key_down(event, window, cx) {
            return;
        }
        if self.drawer_open() {
            if self.drawer_key_down(event, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if self.navigation.route() == &Route::Search {
            if self.search_key_down(event, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if matches!(self.navigation.route(), Route::Details(_))
            && matches!(key, "up" | "down" | "left" | "right")
        {
            self.press.cancel();
            let (in_watchlist, hidden) = self.details_library_flags();
            self.catalog
                .move_details_focus(key, self.launcher.apps(), in_watchlist, hidden);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "enter" {
            if !event.is_held {
                let origin = self.navigation.focus().clone();
                let target = PressTarget::Home(origin.clone());
                if self.press.begin(target.clone())
                    && self.navigation.route() == &Route::Home
                    && matches!(origin, Focus::Shelf { .. })
                {
                    self.schedule_long_press(window, cx, move |home, window, cx| {
                        if home.press.fire_long_press(&target)
                            && home.navigation.route() == &Route::Home
                            && home.navigation.focus() == &origin
                        {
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
            self.catalog.close();
            self.cancel_long_press();
            self.press.cancel();
            self.keyboard_focus.focus(window, cx);
            if self.navigation.route() == &Route::Home {
                self.maybe_match_focused_media(window, cx);
            }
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
        self.press.cancel();
        let previous = self.navigation.focus().clone();
        if matches!(direction, Direction::Up | Direction::Down) {
            let rem = window.rem_size().as_f32().max(1.0);
            let row_metadata = &self.shelves.row_metadata;
            let horizontal_scroll = &self.shelves.horizontal_scroll;
            self.navigation
                .move_focus_vertical_spatial(direction, |row_id, index| {
                    let is_favorites = row_metadata
                        .get(row_id)
                        .is_some_and(|meta| meta.kind == ShelfRowKind::Favorites);
                    let card_w = if is_favorites {
                        layout::APP_CARD_WIDTH_REM
                    } else {
                        layout::MEDIA_CARD_WIDTH_REM
                    };
                    let stride = card_w + layout::SHELF_CARD_GAP_REM;
                    let scroll_x = horizontal_scroll
                        .get(row_id)
                        .map_or(0.0, |handle| handle.offset().x.as_f32() / rem);
                    index as f32 * stride + card_w * 0.5 + scroll_x
                });
        } else {
            self.navigation.move_focus(direction);
        }
        if self.navigation.focus() != &previous {
            self.scroll_to_focus();
            self.maybe_match_focused_media(window, cx);
            #[cfg(target_os = "android")]
            self.ensure_nearby_tmdb_rows(false, window, cx);
            cx.notify();
        }
        cx.stop_propagation();
    }

    pub(crate) fn scroll_to_focus(&mut self) {
        let index = match self.navigation.focus() {
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings => Some(0),
            Focus::Shelf { row, .. } => {
                self.shelves.items.iter().position(|shelf| shelf.id == *row)
            }
        };
        if let Some(index) = index {
            let target = self
                .shelves
                .scroll
                .bounds_for_item(index)
                .map(|child| point(px(0.0), self.shelves.scroll.bounds().top() - child.top()));
            match target {
                Some(to) => {
                    self.retarget_scroll("vertical", self.shelves.scroll.clone(), to);
                }
                // The row has not been laid out yet; fall back to the handle's
                // immediate prepaint scroll.
                None => self.shelves.scroll.scroll_to_top_of_item(index),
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
            && let Some(shelf) = self.shelves.items.iter().find(|shelf| shelf.id == row)
            && let Some(index) = shelf.items.iter().position(|id| *id == item)
            && let Some(scroll) = self.shelves.horizontal_scroll.get(&row)
        {
            let handle = scroll.clone();
            let bounds = handle.bounds();
            let offset = handle.offset();
            let margin = px(10.0);
            let to = handle.bounds_for_item(index).map(|child| {
                let x = crate::layout::focus_axis_offset(
                    bounds.left(),
                    bounds.right(),
                    child.left(),
                    child.right(),
                    child.size.width,
                    offset.x,
                    margin,
                );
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
            .motion
            .scroll_springs
            .entry(key.to_owned())
            .or_insert_with(|| ScrollSpring {
                handle: handle.clone(),
                spring: Spring2D::scroll(current.x.as_f32(), current.y.as_f32()),
            });
        entry.handle = handle;
        entry.spring.retarget(to.x.as_f32(), to.y.as_f32(), now);
    }

    /// Advances active scroll springs, focus elevation springs, and ambient
    /// color transitions in one pass and returns whether another frame is due.
    fn advance_home_motion(
        &mut self,
        now: Instant,
        home_focus: Option<&Focus>,
        target_palette: AmbientPalette,
        reduce_motion: bool,
        scale_factor: f32,
    ) -> bool {
        let mut animating = false;
        let scale = scale_factor.max(1.0);
        let snap = |v: f32| (v * scale).round() / scale;

        // 1. Retargetable shelf & vertical scroll springs.
        self.motion.scroll_springs.retain(|_, scroll| {
            let (x, y) = scroll
                .spring
                .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
            scroll.handle.set_offset(point(px(snap(x)), px(snap(y))));
            let active = !scroll.spring.is_settled();
            animating |= active;
            active
        });

        // 2. Continuous focus elevation springs (focused -> 1.0, exiting -> 0.0).
        if let Some(focused) = home_focus {
            if let Some(existing) = self
                .motion
                .focus_springs
                .iter_mut()
                .find(|e| &e.focus == focused)
            {
                existing.spring.retarget(1.0, now);
            } else {
                let mut spring = Spring1D::focus(0.0);
                spring.retarget(1.0, now);
                self.motion.focus_springs.push(FocusElevation {
                    focus: focused.clone(),
                    spring,
                });
            }
        }
        for entry in &mut self.motion.focus_springs {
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
        self.motion.focus_springs.retain(|entry| {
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
        self.motion.ambient_accent.retarget(
            effective.accent,
            now,
            MotionTokens::FRAME_LEAD,
            reduce_motion,
        );
        self.motion.ambient_shadow.retarget(
            effective.shadow,
            now,
            MotionTokens::FRAME_LEAD,
            reduce_motion,
        );
        self.motion
            .ambient_accent
            .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
        self.motion
            .ambient_shadow
            .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
        self.motion.ambient_glow.retarget(
            effective.glow_tint,
            now,
            MotionTokens::FRAME_LEAD,
            reduce_motion,
        );
        self.motion
            .ambient_glow
            .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
        if (home_focus.is_none()
            && (!self.motion.ambient_accent.is_settled() || !self.motion.ambient_glow.is_settled()))
            || !self.motion.ambient_shadow.is_settled()
        {
            animating = true;
        }
        if self.navigation.route() == &Route::Settings {
            self.settings_ui
                .motion
                .rail_y
                .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
            self.settings_ui
                .motion
                .pane_enter
                .sample(now, MotionTokens::FRAME_LEAD, reduce_motion);
            if !self.settings_ui.motion.rail_y.is_settled()
                || !self.settings_ui.motion.pane_enter.is_settled()
            {
                animating = true;
            }
        }

        animating
    }

    fn build_hero_content(&self, focus: &Focus, accent_rgb: [f32; 3]) -> hero_stage::HeroContent {
        match focus {
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings => {
                hero_stage::HeroContent::Empty
            }
            Focus::Shelf { row, item: None } if self.is_favorites_row(row) => {
                hero_stage::HeroContent::App {
                    title: "Choose favorites".into(),
                }
            }
            Focus::Shelf {
                row,
                item: Some(id),
            } if self.is_favorites_row(row) => {
                if self.app_artwork.get(id).is_some_and(|art| art.banner) {
                    hero_stage::HeroContent::Empty
                } else {
                    hero_stage::HeroContent::App {
                        title: self
                            .launcher
                            .app(id)
                            .map(|app| app.label.clone().into())
                            .unwrap_or_else(|| id.clone().into()),
                    }
                }
            }
            Focus::Shelf {
                row,
                item: Some(id),
            } => {
                if let Some(listing) = self.listings.entries.get(id) {
                    let meta = self.shelves.row_metadata.get(row);
                    let eyebrow = match meta.map(|m| m.kind) {
                        Some(ShelfRowKind::WatchNext)
                        | Some(ShelfRowKind::AppChannel { is_continue: true }) => {
                            format!("Continue Watching  ·  {}", listing.publisher)
                        }
                        _ => {
                            let label = meta.map_or("Recommended", |m| m.title.as_str());
                            format!("{label}  ·  {}", listing.publisher)
                        }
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
                        if let Some(year) = listing
                            .release_year
                            .or_else(|| matched.and_then(|m| m.year))
                        {
                            parts.push(year.to_string());
                        }
                        if let Some(entry) = matched {
                            if !entry.genres.is_empty() {
                                parts.push(
                                    entry
                                        .genres
                                        .iter()
                                        .take(2)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                );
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
                        eyebrow: eyebrow.into(),
                        title: listing.title.clone().into(),
                        metadata: parts.join("   ·   ").into(),
                        synopsis: synopsis.map(Into::into),
                        accent_rgb,
                    };
                }
                if let Some(entry) = self.catalog.entry(id) {
                    // Prefer the shelf's row metadata title (matches Details);
                    // fall back to the generic kind labels when the row has
                    // no metadata.
                    let eyebrow = self
                        .shelves
                        .row_metadata
                        .get(row)
                        .map(|meta| meta.title.clone())
                        .unwrap_or_else(|| match entry.kind {
                            screenroom_media::tmdb::Kind::Movie => "Trending Movie".to_owned(),
                            screenroom_media::tmdb::Kind::Tv => "Trending Series".to_owned(),
                        });
                    let mut parts = Vec::new();
                    if let Some(year) = entry.year {
                        parts.push(year.to_string());
                    }
                    if !entry.genres.is_empty() {
                        parts.push(
                            entry
                                .genres
                                .iter()
                                .take(3)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                    }
                    if let Some(rating) = entry.rating {
                        parts.push(format!("★ {rating:.1}"));
                    }
                    return hero_stage::HeroContent::Media {
                        eyebrow: eyebrow.into(),
                        title: entry.title.clone().into(),
                        metadata: parts.join("   ·   ").into(),
                        synopsis: entry.overview.clone().map(Into::into),
                        accent_rgb,
                    };
                }
                if let Some(item) = self.watchlist_item_by_id(id) {
                    match item {
                        WatchlistItem::Tmdb {
                            kind,
                            tmdb_id,
                            title,
                            year,
                            overview,
                            ..
                        } => {
                            let tmdb_key =
                                format!("tmdb:{}:{tmdb_id}", catalog_to_kind(*kind).path());
                            let cached = self.catalog.entry(&tmdb_key);
                            let eyebrow = match kind {
                                CatalogKind::Movie => "Watchlist  ·  Movie".into(),
                                CatalogKind::Tv => "Watchlist  ·  Series".into(),
                            };
                            let mut parts = Vec::new();
                            if let Some(y) = year.or_else(|| cached.and_then(|e| e.year)) {
                                parts.push(y.to_string());
                            }
                            if let Some(entry) = cached {
                                if !entry.genres.is_empty() {
                                    parts.push(
                                        entry
                                            .genres
                                            .iter()
                                            .take(3)
                                            .cloned()
                                            .collect::<Vec<_>>()
                                            .join(", "),
                                    );
                                }
                                if let Some(rating) = entry.rating {
                                    parts.push(format!("★ {rating:.1}"));
                                }
                            }
                            return hero_stage::HeroContent::Media {
                                eyebrow,
                                title: title.clone().into(),
                                metadata: parts.join("   ·   ").into(),
                                synopsis: overview
                                    .clone()
                                    .or_else(|| cached.and_then(|e| e.overview.clone()))
                                    .map(Into::into),
                                accent_rgb,
                            };
                        }
                        WatchlistItem::Channel {
                            title,
                            publisher,
                            description,
                            ..
                        } => {
                            return hero_stage::HeroContent::Media {
                                eyebrow: format!("Watchlist  ·  {publisher}").into(),
                                title: title.clone().into(),
                                metadata: gpui::SharedString::default(),
                                synopsis: description.clone().map(Into::into),
                                accent_rgb,
                            };
                        }
                    }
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
            .items
            .iter()
            .position(|shelf| shelf.id == *row)
            .unwrap_or(0);
        let item_index = item
            .as_deref()
            .and_then(|id| {
                self.shelves
                    .items
                    .get(row_index)
                    .and_then(|shelf| shelf.items.iter().position(|candidate| candidate == id))
            })
            .unwrap_or(0);
        let x = ((item_index as f32).min(10.0) / 10.0 - 0.3) * -24.0;
        let y = ((row_index as f32).min(4.0) / 4.0 - 0.3) * -14.0;
        (x, y)
    }

    pub(crate) fn cancel_long_press(&mut self) {
        self.long_press_task = None;
    }

    pub(crate) fn schedule_long_press(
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
        self.cancel_long_press();
        if self.press.is_suppressed() {
            let _ = self.press.release();
            cx.stop_propagation();
            return;
        }
        self.activate_pressed(window, cx);
    }

    pub(crate) fn activate_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open() {
            if !self
                .settings_ui
                .row_name_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
                && matches!(self.press.release(), Some(PressTarget::Home(_)))
            {
                self.settings_activate(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.activate_overlay_pressed(window, cx) {
            return;
        }
        if self.drawer_open() {
            if let Some(PressTarget::Drawer(id)) = self.press.release()
                && self.drawer.selection.as_ref() == Some(&id)
                && self.launcher.matches(&self.search.read(cx).value(), &id)
            {
                self.activate_drawer_selection(cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.navigation.route() == &Route::Search {
            if matches!(self.press.release(), Some(PressTarget::Search))
                && self.search_key_up(window, cx)
            {
                cx.stop_propagation();
            }
            return;
        }
        cx.stop_propagation();
        let Some(PressTarget::Home(origin)) = self.press.release() else {
            return;
        };
        if &origin != self.navigation.focus() {
            return;
        }
        if matches!(self.navigation.route(), Route::Details(_)) {
            let index = self.catalog.selected_action;
            self.activate_details_action(index, window, cx);
            return;
        }
        self.activate_home_target(origin, false, window, cx);
    }

    pub(crate) fn details_library_flags(&self) -> (bool, bool) {
        let Some(entry) = self.catalog.details_entry.as_ref() else {
            return (false, false);
        };
        let key = MediaKey::tmdb(kind_to_catalog(entry.kind), entry.id);
        (
            self.preferences.is_in_watchlist(&key),
            self.preferences.is_media_hidden(&key),
        )
    }

    pub(crate) fn activate_details_action(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.navigation.route(), Route::Details(_)) {
            return;
        }
        let (in_watchlist, hidden) = self.details_library_flags();
        let actions = self
            .catalog
            .actions(self.launcher.apps(), in_watchlist, hidden);
        let Some(action) = actions.get(index).cloned() else {
            return;
        };
        self.catalog.selected_action = index;
        match action {
            details_view::DetailsAction::ResumeListing { id, .. } => {
                if let Some(_listing) = self.listings.entries.get(&id) {
                    #[cfg(target_os = "android")]
                    android::launch_listing(_listing);
                    #[cfg(target_os = "linux")]
                    log::info!("Resume fixture listing {id}");
                }
            }
            details_view::DetailsAction::PlayStremio => {
                self.catalog.play(self.launcher.apps());
            }
            details_view::DetailsAction::LaunchProvider { package, .. } => {
                #[cfg(target_os = "android")]
                android::launch_app(&package);
                #[cfg(target_os = "linux")]
                log::info!("Launch fixture provider {package}");
            }
            details_view::DetailsAction::WatchTrailer { youtube_key } => {
                self.catalog
                    .launch_trailer(&youtube_key, self.launcher.apps());
            }
            details_view::DetailsAction::ToggleWatchlist { in_watchlist } => {
                if let Some(entry) = self.catalog.details_entry.as_ref() {
                    let key = MediaKey::tmdb(kind_to_catalog(entry.kind), entry.id);
                    if in_watchlist {
                        self.preferences.remove_from_watchlist(&key);
                    } else {
                        self.preferences
                            .add_to_watchlist(watchlist_item_from_entry(entry, now_unix_secs()));
                    }
                    self.apply_library(window, cx);
                }
            }
            details_view::DetailsAction::ToggleHide { hidden } => {
                if let Some(entry) = self.catalog.details_entry.as_ref() {
                    let key = MediaKey::tmdb(kind_to_catalog(entry.kind), entry.id);
                    if hidden {
                        self.preferences.unhide_media(&key);
                    } else {
                        self.preferences.hide_media(key);
                    }
                    self.apply_library(window, cx);
                }
            }
        }
    }

    pub(crate) fn home_button(
        label: &str,
        target: Focus,
        focused: bool,
        contents: impl IntoElement,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = match &target {
            Focus::ToolbarSearch => "toolbar:search".to_owned(),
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
                    home.maybe_match_focused_media(window, cx);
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
        if origin == Focus::ToolbarSearch {
            self.open_search(window, cx);
            return;
        }
        if origin == Focus::ToolbarSettings {
            self.open_settings(
                screenroom_core::settings::SettingsSection::Appearance,
                false,
                cx,
            );
            return;
        }
        if origin == Focus::Toolbar {
            self.open_drawer(Route::AppDrawer, window, cx);
            return;
        }
        let Focus::Shelf { row, item } = &origin else {
            return;
        };
        let is_favorites = self.is_favorites_row(row);
        if !is_favorites && long_press && !self.media_context_actions(&origin).is_empty() {
            self.open_context_actions(origin, cx);
            return;
        }
        if let Some((id, entry)) = item
            .as_ref()
            .and_then(|id| self.catalog.entry(id).map(|entry| (id, entry)))
        {
            self.open_catalog_details(id.clone(), entry.clone(), None, window, cx);
            return;
        }
        if let Some(_listing) = item.as_ref().and_then(|id| self.listings.entries.get(id)) {
            #[cfg(target_os = "android")]
            android::launch_listing(_listing);
            return;
        }
        if let Some(wl_item) = item
            .as_deref()
            .and_then(|id| self.watchlist_item_by_id(id))
            .cloned()
        {
            match &wl_item {
                WatchlistItem::Tmdb { .. } => {
                    if let Some((tmdb_id, entry)) = self.resolve_watchlist_tmdb_entry(&wl_item) {
                        self.open_catalog_details(tmdb_id, entry, None, window, cx);
                    }
                }
                WatchlistItem::Channel {
                    package,
                    intent: _intent,
                    title: _title,
                    ..
                } => {
                    #[cfg(target_os = "android")]
                    if _intent.is_some()
                        && let Some(listing) = listing_from_watchlist_channel(&wl_item)
                    {
                        android::launch_listing(&listing);
                    } else {
                        android::launch_app(package);
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        let _ = package;
                        log::info!("Launch watchlist channel item {_title} ({package})");
                    }
                }
            }
            return;
        }
        if is_favorites {
            match item {
                None => self.open_settings(
                    screenroom_core::settings::SettingsSection::Favorites,
                    true,
                    cx,
                ),
                Some(id) if long_press => self.open_app_actions(id.clone(), cx),
                Some(_id) => {
                    #[cfg(target_os = "android")]
                    android::launch_app(_id);
                }
            }
        }
    }

    pub(crate) fn watchlist_item_by_id(&self, id: &str) -> Option<&WatchlistItem> {
        let &idx = self.shelves.watchlist_index.get(id)?;
        self.preferences.library.watchlist.get(idx)
    }

    pub(crate) fn resolve_watchlist_tmdb_entry(
        &self,
        item: &WatchlistItem,
    ) -> Option<(String, screenroom_media::tmdb::Entry)> {
        let (kind, tmdb_id) = item.tmdb_ref()?;
        let id_str = format!("tmdb:{}:{tmdb_id}", catalog_to_kind(kind).path());
        if let Some(entry) = self.catalog.entry(&id_str).cloned() {
            return Some((id_str, entry));
        }
        let entry = entry_from_watchlist_tmdb(item).unwrap_or(screenroom_media::tmdb::Entry {
            kind: catalog_to_kind(kind),
            id: tmdb_id,
            title: item.title().to_owned(),
            overview: None,
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            rating: None,
            year: None,
            genres: Vec::new(),
        });
        Some((id_str, entry))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn demo_hero_for(&self, id: &str) -> Option<(ImageSource, AmbientPalette)> {
        if let Some((img, palette)) = self.backdrop.demo_heroes.get(id) {
            return Some((img.clone(), *palette));
        }
        let wl = self.watchlist_item_by_id(id)?;
        match wl {
            WatchlistItem::Tmdb { kind, tmdb_id, .. } => {
                let key = format!("tmdb:{}:{tmdb_id}", catalog_to_kind(*kind).path());
                self.backdrop
                    .demo_heroes
                    .get(&key)
                    .map(|(img, palette)| (img.clone(), *palette))
            }
            WatchlistItem::Channel { key, .. } => {
                let listing = self
                    .listings
                    .entries
                    .values()
                    .find(|l| MediaKey::from_listing(l, None) == *key)?;
                self.backdrop
                    .demo_heroes
                    .get(&listing.id)
                    .map(|(img, palette)| (img.clone(), *palette))
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn find_demo_tile(
    demo_tiles: &BTreeMap<String, ImageSource>,
    listings: &BTreeMap<String, Listing>,
    watchlist_item: Option<&WatchlistItem>,
    id: &str,
) -> Option<ImageSource> {
    if let Some(img) = demo_tiles.get(id) {
        return Some(img.clone());
    }
    let wl = watchlist_item?;
    match wl {
        WatchlistItem::Tmdb { kind, tmdb_id, .. } => {
            let key = format!("tmdb:{}:{tmdb_id}", catalog_to_kind(*kind).path());
            demo_tiles.get(&key).cloned()
        }
        WatchlistItem::Channel { key, .. } => {
            let listing = listings
                .values()
                .find(|l| MediaKey::from_listing(l, None) == *key)?;
            demo_tiles.get(&listing.id).cloned()
        }
    }
}

pub(crate) fn kind_to_catalog(kind: screenroom_media::tmdb::Kind) -> CatalogKind {
    match kind {
        screenroom_media::tmdb::Kind::Movie => CatalogKind::Movie,
        screenroom_media::tmdb::Kind::Tv => CatalogKind::Tv,
    }
}

pub(crate) fn catalog_to_kind(kind: CatalogKind) -> screenroom_media::tmdb::Kind {
    match kind {
        CatalogKind::Movie => screenroom_media::tmdb::Kind::Movie,
        CatalogKind::Tv => screenroom_media::tmdb::Kind::Tv,
    }
}

pub(crate) fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn watchlist_item_id(item: &WatchlistItem) -> String {
    match item {
        WatchlistItem::Tmdb { kind, tmdb_id, .. } => {
            format!("watchlist:tmdb:{}:{tmdb_id}", catalog_to_kind(*kind).path())
        }
        WatchlistItem::Channel { key, .. } => match key {
            MediaKey::YouTube { video_id } => format!("watchlist:yt:{video_id}"),
            MediaKey::Tmdb { kind, id } => {
                format!("watchlist:tmdb:{}:{id}", catalog_to_kind(*kind).path())
            }
            MediaKey::Listing { package, key } => format!("watchlist:listing:{package}:{key}"),
        },
    }
}

pub(crate) fn watchlist_item_from_entry(
    entry: &screenroom_media::tmdb::Entry,
    saved_at: i64,
) -> WatchlistItem {
    WatchlistItem::Tmdb {
        kind: kind_to_catalog(entry.kind),
        tmdb_id: entry.id,
        title: entry.title.clone(),
        year: entry.year,
        backdrop_path: entry.backdrop_path.clone(),
        card_backdrop_path: entry.card_backdrop_path.clone(),
        poster_path: entry.poster_path.clone(),
        overview: entry.overview.clone(),
        saved_at,
    }
}

pub(crate) fn entry_from_watchlist_tmdb(
    item: &WatchlistItem,
) -> Option<screenroom_media::tmdb::Entry> {
    let WatchlistItem::Tmdb {
        kind,
        tmdb_id,
        title,
        year,
        backdrop_path,
        card_backdrop_path,
        poster_path,
        overview,
        ..
    } = item
    else {
        return None;
    };
    Some(screenroom_media::tmdb::Entry {
        kind: catalog_to_kind(*kind),
        id: *tmdb_id,
        title: title.clone(),
        overview: overview.clone(),
        backdrop_path: backdrop_path.clone(),
        card_backdrop_path: card_backdrop_path.clone(),
        poster_path: poster_path.clone(),
        rating: None,
        year: *year,
        genres: Vec::new(),
    })
}

#[cfg(target_os = "android")]
pub(crate) fn listing_from_watchlist_channel(item: &WatchlistItem) -> Option<Listing> {
    let WatchlistItem::Channel {
        title,
        publisher,
        package,
        intent,
        artwork,
        hero_artwork,
        description,
        ..
    } = item
    else {
        return None;
    };
    Some(Listing {
        id: watchlist_item_id(item),
        package: package.clone(),
        publisher: publisher.clone(),
        source: ListingSource::Channel(screenroom_core::rows::ChannelKey::by_display_name(
            package,
            "Watchlist",
        )),
        channel_name: Some("Watchlist".to_owned()),
        title: title.clone(),
        artwork: artwork.clone(),
        description: description.clone(),
        intent: intent.clone(),
        played: None,
        progress: None,
        hero_artwork: hero_artwork.clone(),
        catalog_kind: None,
        release_year: None,
        season: None,
        episode: None,
        episode_title: None,
        content_rating: None,
    })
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

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Changing the rem size invalidates layout; only touch it when
        // `compact_ui` actually toggled.
        let rem_size = theme::rem_px(self.preferences.compact_ui);
        if self.active_rem_size != rem_size {
            window.set_rem_size(px(rem_size));
            self.active_rem_size = rem_size;
        }
        #[cfg(target_os = "android")]
        let hero = if self.navigation.route() == &Route::Home {
            self.prepare_artwork(window, cx)
        } else {
            None
        };
        #[cfg(target_os = "android")]
        let (hero, hero_palette) = {
            gpui_wgpu::set_screenroom_home(matches!(
                self.navigation.route(),
                Route::Home | Route::Details(_)
            ));
            let palette = self
                .android
                .media_artwork
                .displayed_hero_palette()
                .unwrap_or(self.backdrop.earth_palette);
            (hero.map(ImageSource::Render), palette)
        };
        #[cfg(target_os = "linux")]
        let (hero, hero_palette) = match (self.navigation.route(), self.navigation.focus()) {
            (Route::Home, Focus::Shelf { item: Some(id), .. }) => self
                .demo_hero_for(id)
                .map(|(image, palette)| (Some(image), palette))
                .unwrap_or((None, self.backdrop.earth_palette)),
            _ => (None, self.backdrop.earth_palette),
        };
        #[cfg(not(any(target_os = "android", target_os = "linux")))]
        let (hero, hero_palette) = (None, self.backdrop.earth_palette);
        let details_artwork = matches!(self.navigation.route(), Route::Details(_))
            .then(|| self.details_artwork(window, cx));

        let home_focus =
            (self.navigation.route() == &Route::Home).then(|| self.navigation.focus().clone());
        let reduce_motion = self.preferences.reduce_motion || cx.reduce_motion();
        let now = Instant::now();
        let scale_factor = window.scale_factor().max(1.0);
        let mut animating = self.advance_home_motion(
            now,
            home_focus.as_ref(),
            hero_palette,
            reduce_motion,
            scale_factor,
        );
        let route_entrance = match self.motion.route_transition {
            Some(started) if !reduce_motion => {
                let elapsed = (now + MotionTokens::FRAME_LEAD).saturating_duration_since(started);
                let raw = elapsed.as_secs_f32() / MotionTokens::MODAL.as_secs_f32();
                if raw >= 1.0 {
                    self.motion.route_transition = None;
                    1.0
                } else {
                    animating = true;
                    ease_out_cubic(raw)
                }
            }
            _ => {
                self.motion.route_transition = None;
                1.0
            }
        };
        if animating {
            window.request_animation_frame();
        }

        let live_accent = self.motion.ambient_accent.current();
        let live_shadow = self.motion.ambient_shadow.current();
        let live_glow = self.motion.ambient_glow.current();
        let effective_accent = if self.preferences.glow {
            hero_palette.accent
        } else {
            AmbientPalette::neutral().accent
        };
        let focus = self.navigation.focus();
        let hero_content = self.build_hero_content(focus, effective_accent);
        let media_mode = matches!(hero_content, hero_stage::HeroContent::Media { .. });

        let viewport = window.viewport_size();
        // Steady hero stage height across Toolbar, Favorites, and Media eliminates
        // vertical viewport resizing jumps during navigation.
        let hero_height =
            (viewport.height * layout::HERO_HEIGHT_FRACTION).max(px(layout::HERO_MIN_HEIGHT_PX));
        let hero_height_rem = hero_height.as_f32() / window.rem_size().as_f32();
        let shelf_viewport = gpui::size(viewport.width, viewport.height - hero_height);
        if self.shelves.viewport.replace(shelf_viewport) != Some(shelf_viewport) {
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
        let toolbar_search_focused = *focus == Focus::ToolbarSearch;
        let toolbar_apps_focused = *focus == Focus::Toolbar;
        let toolbar_settings_focused = *focus == Focus::ToolbarSettings;
        self.backdrop.hero_stage.update(cx, |view, cx| {
            view.set(hero_content, hero_height_rem, reduce_motion, cx);
        });
        // Details hides the backdrop and Settings fills the viewport with an
        // opaque background, so in both cases skip the backdrop state update
        // and paint instead of redrawing a full-screen pass that is invisible.
        let show_backdrop = !matches!(self.navigation.route(), Route::Details(_) | Route::Settings);
        if show_backdrop {
            self.backdrop.hero_backdrop.update(cx, |backdrop, cx| {
                backdrop.set_state(
                    hero,
                    gpui::size(viewport.width, viewport.height * backdrop_height),
                    parallax_target,
                    hero_palette,
                    self.preferences.glow,
                    media_mode,
                    reduce_motion,
                    cx,
                );
            });
        }
        let show_home = matches!(
            self.navigation.route(),
            Route::Home | Route::AppActions(_) | Route::ContextActions(_)
        );
        if show_home {
            self.shelves.card_frame += 1;
        }
        let shelf_card_frame = self.shelves.card_frame;
        let view = div()
            .id("screenroom-home")
            .role(gpui::Role::Group)
            .track_focus(&self.keyboard_focus)
            .capture_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .size_full()
            .bg(rgb(crate::theme::BASE_BACKGROUND))
            .font_family(crate::theme::UI_FONT)
            .text_color(rgb(0xf1f0ee))
            .flex()
            .flex_col()
            .relative()
            .when(show_backdrop, |view| {
                view.child(self.backdrop.hero_backdrop.clone())
            })
            .when(show_home, |view| {
                let shelves_el = self.render_shelves(live_shadow, shelf_card_frame, window, cx);
                view.child(
                    div()
                        .relative()
                        .flex_none()
                        .h(hero_height)
                        .when(
                            hero::omitted_layer() == hero::OmitLayer::Foreground,
                            |header| header.invisible(),
                        )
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
                                        .gap_1()
                                        .p_1()
                                        .rounded_full()
                                        .bg(rgba(0x0e131ccc))
                                        .border_1()
                                        .border_color(rgba(0xffffff1c))
                                        .child(Self::home_button(
                                            "Search",
                                            Focus::ToolbarSearch,
                                            toolbar_search_focused,
                                            toolbar_button("Search", toolbar_search_focused),
                                            cx,
                                        ))
                                        .child(Self::home_button(
                                            "All apps",
                                            Focus::Toolbar,
                                            toolbar_apps_focused,
                                            toolbar_button("All apps", toolbar_apps_focused),
                                            cx,
                                        ))
                                        .child(Self::home_button(
                                            "Settings",
                                            Focus::ToolbarSettings,
                                            toolbar_settings_focused,
                                            toolbar_button("Settings", toolbar_settings_focused),
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .w(px(1.0))
                                                .h(rems(1.15))
                                                .mx(rems(0.25))
                                                .bg(rgba(0xffffff1a)),
                                        )
                                        .child(
                                            div()
                                                .pr(rems(0.75))
                                                .pl(rems(0.25))
                                                .text_size(rems(0.875))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(rgb(0xf0e9de))
                                                .child(self.clock.clone()),
                                        ),
                                ),
                        )
                        .when(has_hero_stage, |header| {
                            header.child(self.backdrop.hero_stage.clone())
                        }),
                )
                .child(shelves_el)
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
                    !self.preferences.glow && self.shelves.scroll.offset().y < px(-1.0),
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
                view.child(self.render_drawer(live_accent, live_glow, route_entrance, window, cx))
            })
            .when(self.navigation.route() == &Route::Search, |view| {
                view.child(self.render_search(window, live_accent, live_glow, route_entrance, cx))
            });
        let view = view.when_some(
            self.render_overlay(live_accent, route_entrance, cx),
            |view, overlay| view.child(overlay),
        );
        if show_home {
            self.shelves.cards.retain(|_, cards| {
                cards.retain(|_, card| card.frame == shelf_card_frame);
                !cards.is_empty()
            });
        }
        let view = if self.settings_open() {
            view.child(self.render_settings(live_accent, live_glow, window, cx))
        } else {
            view
        };
        view.when_some(details_artwork, |view, (backdrop, poster, palette)| {
            let row_title = match self.navigation.focus() {
                Focus::Shelf { row, .. } => self
                    .shelves
                    .row_metadata
                    .get(row)
                    .map(|meta| meta.title.as_str()),
                _ => None,
            };
            let (in_watchlist, hidden) = self.details_library_flags();
            view.child(self.catalog.element(
                self.launcher.apps(),
                in_watchlist,
                hidden,
                row_title,
                backdrop,
                poster,
                palette,
                self.preferences.glow,
                route_entrance,
                window,
                cx,
            ))
        })
        .when_some(
            (self.navigation.route() == &Route::Onboarding)
                .then(|| self.onboarding.clone())
                .flatten(),
            |view, onboarding| view.child(onboarding),
        )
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
            "../assets/instrument_serif.ttf"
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
        // When startup routing opened the first-run wizard, it already focused
        // the onboarding view; do not steal keyboard focus back to Home.
        let onboarding_open = home.read(cx).navigation.route() == &Route::Onboarding;
        if !onboarding_open {
            let keyboard_focus = home.read(cx).keyboard_focus.clone();
            keyboard_focus.focus(window, cx);
        }
        cx.new(|cx| Root::new(home, window, cx))
    }) {
        log::error!("Could not open Screenroom: {error:#}");
    }
}

fn default_favorites_for_installed(apps: &[screenroom_core::launcher::TvApp]) -> Vec<String> {
    const PREFERRED: &[&str] = &[
        "org.smarttube.stable",
        "com.google.android.youtube.tv",
        "com.netflix.ninja",
        "com.disney.disneyplus",
        "com.amazon.amazonvideo.livingroom",
        "org.jellyfin.androidtv",
        "com.plexapp.android",
        "com.stremio.one",
    ];
    let installed: Vec<String> = PREFERRED
        .iter()
        .filter(|pkg| apps.iter().any(|app| app.id == **pkg))
        .map(|pkg| (*pkg).to_owned())
        .collect();
    if !installed.is_empty() {
        installed
    } else {
        apps.iter().take(6).map(|app| app.id.clone()).collect()
    }
}

/// Whether host-driven navigation (Home, Search, AllApps) may act on `route`.
///
/// While the first-run wizard is open, all host navigation events must be
/// ignored: they would otherwise push routes on top of onboarding or bypass it
/// entirely, leaving D-pad input dead or the wizard state orphaned.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn host_navigation_allowed(route: &Route) -> bool {
    route != &Route::Onboarding
}

#[cfg(test)]
mod host_guard_tests {
    use super::host_navigation_allowed;
    use screenroom_core::navigation::Route;

    #[test]
    fn host_navigation_is_suppressed_only_during_onboarding() {
        assert!(!host_navigation_allowed(&Route::Onboarding));
        for route in [
            Route::Home,
            Route::Search,
            Route::AppDrawer,
            Route::Settings,
        ] {
            assert!(host_navigation_allowed(&route), "route: {route:?}");
        }
        assert!(host_navigation_allowed(&Route::Details("id".into())));
    }
}

#[cfg(test)]
mod wallpaper_lifecycle_tests {
    use super::*;
    use crate::wallpapers::{PRESETS, WallpaperPreset};

    #[test]
    fn load_wallpaper_decodes_shipped_preset() {
        let payload = Home::load_wallpaper(wallpapers::default_preset())
            .expect("default wallpaper asset should load and decode");
        assert!(!payload.bytes.is_empty());
        assert_eq!(payload.format, wallpapers::default_preset().format);
        for preset in PRESETS {
            assert!(
                Home::load_wallpaper(preset).is_some(),
                "preset {} should load and decode",
                preset.id
            );
        }
    }

    #[test]
    fn load_wallpaper_returns_none_for_missing_asset() {
        // A failed load must not yield empty bytes: the caller keeps the
        // current wallpaper instead of committing a blank image.
        let missing = WallpaperPreset {
            id: "missing",
            set: "Earth",
            name: "Missing",
            format: gpui::ImageFormat::Webp,
            asset_path: "wallpapers/does-not-exist.webp",
            palette: screenroom_core::color::AmbientPalette::neutral(),
            credit: "",
        };
        assert!(Home::load_wallpaper(&missing).is_none());
    }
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
