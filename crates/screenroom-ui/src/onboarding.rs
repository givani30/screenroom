//! First-run setup wizard for clean Screenroom installations.
//!
//! Implemented as an isolated GPUI `Entity` so `Home` only handles startup
//! routing and final preference persistence.

use std::collections::{BTreeMap, BTreeSet};

use gpui::{
    AnyElement, App, BoxShadow, Context, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    ImageSource, IntoElement, KeyDownEvent, Render, ScrollHandle, Window, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rems, rgb, rgba,
};
use screenroom_core::{
    color::AmbientPalette,
    launcher::TvApp,
    rows::{
        ChannelKey, DEFAULT_INITIAL_ROW, RowDefinition, RowSource, SystemRow, TmdbRowSpec,
        default_watchlist_row, find_channel_row, next_row_id,
    },
    tv_listings::{ChannelMeta, Listing, ProviderChannelGroup, group_discovered_channels},
};

use crate::{
    AppArtwork,
    preferences::Preferences,
    settings::PaneBuilder,
    shelves::focus_ring,
    ten_foot::{
        SourceBadgeKind, app_artwork_badge, cycler_pill, editorial_heading, hairline_row,
        section_eyebrow, section_heading, source_icon_badge, status_pill, tactile_switch,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OnboardingStep {
    #[default]
    Favorites,
    StarterRows,
    DisplayAndStart,
    Permissions,
}

impl OnboardingStep {
    pub(crate) const ALL: [Self; 4] = [
        Self::Favorites,
        Self::StarterRows,
        Self::DisplayAndStart,
        Self::Permissions,
    ];

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Favorites => 0,
            Self::StarterRows => 1,
            Self::DisplayAndStart => 2,
            Self::Permissions => 3,
        }
    }

    pub(crate) fn rail_label(self) -> &'static str {
        match self {
            Self::Favorites => "1. Favorites",
            Self::StarterRows => "2. Home Rows",
            Self::DisplayAndStart => "3. Display",
            Self::Permissions => "4. Permissions",
        }
    }

    pub(crate) fn eyebrow(self) -> &'static str {
        match self {
            Self::Favorites => "STEP 1 OF 4 · FAVORITE APPS",
            Self::StarterRows => "STEP 2 OF 4 · STARTER ROWS",
            Self::DisplayAndStart => "STEP 3 OF 4 · DISPLAY & START",
            Self::Permissions => "STEP 4 OF 4 · TV & HOME BUTTON",
        }
    }

    pub(crate) fn heading(self) -> &'static str {
        match self {
            Self::Favorites => "Pin your favorite apps",
            Self::StarterRows => "Choose your Home shelves",
            Self::DisplayAndStart => "Atmosphere & starting row",
            Self::Permissions => "TV listings & Home button",
        }
    }

    pub(crate) fn subtitle(self) -> &'static str {
        match self {
            Self::Favorites => {
                "Select apps to keep front and center on Home. You can reorder or change these anytime in Settings."
            }
            Self::StarterRows => {
                "Start with clean built-in feeds and optionally enable channels published by your installed TV apps."
            }
            Self::DisplayAndStart => {
                "Set ambient lighting, density, and which row opens focused first."
            }
            Self::Permissions => {
                "Optional Android TV permissions for Continue Watching channels and Home button replacement."
            }
        }
    }

    pub(crate) fn next(self) -> Option<Self> {
        match self {
            Self::Favorites => Some(Self::StarterRows),
            Self::StarterRows => Some(Self::DisplayAndStart),
            Self::DisplayAndStart => Some(Self::Permissions),
            Self::Permissions => None,
        }
    }

    pub(crate) fn prev(self) -> Option<Self> {
        match self {
            Self::Favorites => None,
            Self::StarterRows => Some(Self::Favorites),
            Self::DisplayAndStart => Some(Self::StarterRows),
            Self::Permissions => Some(Self::DisplayAndStart),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnboardingTarget {
    App(usize),
    BuiltinWatchlist,
    BuiltinWatchNext,
    BuiltinTrendingMovies,
    BuiltinTrendingTv,
    Channel { group: usize, channel: usize },
    AmbientGlow,
    CompactUi,
    StartingRow,
    ListingsPermission,
    DefaultHome,
    OverlayPermission,
    AccessibilityOverride,
    ActionBack,
    ActionSkip,
    ActionPrimary,
}

#[derive(Clone, Debug)]
pub(crate) struct OnboardingResult {
    pub(crate) favorites: Vec<String>,
    pub(crate) rows: Vec<RowDefinition>,
    pub(crate) preferred_initial_row: Option<String>,
    pub(crate) glow: bool,
    pub(crate) compact_ui: bool,
}

pub(crate) enum OnboardingFinished {
    Completed(OnboardingResult),
    Skipped,
}

pub(crate) struct OnboardingState {
    pub(crate) step: OnboardingStep,
    pub(crate) apps: Vec<TvApp>,
    pub(crate) selected_favorites: Vec<String>,
    pub(crate) include_watchlist: bool,
    pub(crate) include_watch_next: bool,
    pub(crate) include_trending_movies: bool,
    pub(crate) include_trending_tv: bool,
    pub(crate) provider_groups: Vec<ProviderChannelGroup>,
    pub(crate) selected_channels: BTreeSet<String>,
    pub(crate) glow: bool,
    pub(crate) compact_ui: bool,
    pub(crate) starting_row_id: String,
    pub(crate) focus: OnboardingTarget,
}

impl OnboardingState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new<'a>(
        apps: Vec<TvApp>,
        initial_favorites: Vec<String>,
        discovered_channels: &[ChannelMeta],
        channel_listings: impl IntoIterator<Item = &'a Listing>,
        prefs: &Preferences,
    ) -> Self {
        let provider_groups =
            group_discovered_channels(discovered_channels, channel_listings, |pkg| {
                apps.iter()
                    .find(|app| app.id == pkg)
                    .map(|app| app.label.as_str())
            });
        let initial_focus = if apps.is_empty() {
            OnboardingTarget::ActionPrimary
        } else {
            OnboardingTarget::App(0)
        };
        Self {
            step: OnboardingStep::Favorites,
            apps,
            selected_favorites: initial_favorites,
            include_watchlist: true,
            include_watch_next: true,
            include_trending_movies: true,
            include_trending_tv: true,
            provider_groups,
            selected_channels: BTreeSet::new(),
            glow: prefs.glow,
            compact_ui: prefs.compact_ui,
            starting_row_id: prefs
                .preferred_initial_row
                .clone()
                .unwrap_or_else(|| DEFAULT_INITIAL_ROW.to_owned()),
            focus: initial_focus,
        }
    }

    pub(crate) fn is_favorite(&self, id: &str) -> bool {
        self.selected_favorites.iter().any(|fav| fav == id)
    }

    pub(crate) fn toggle_favorite(&mut self, id: &str) {
        if let Some(pos) = self.selected_favorites.iter().position(|fav| fav == id) {
            self.selected_favorites.remove(pos);
        } else {
            self.selected_favorites.push(id.to_owned());
        }
    }

    pub(crate) fn toggle_channel(&mut self, key: &ChannelKey) {
        let cid = key.canonical_id();
        if !self.selected_channels.remove(&cid) {
            self.selected_channels.insert(cid);
        }
    }

    /// Replaces the discovered-channel snapshot with live state so step 2
    /// reacts to channels that arrive after onboarding opened. Existing
    /// selections are kept (they are keyed by canonical channel id), and focus
    /// is re-clamped in case previously targeted channels disappeared.
    /// Only called from Home's listings refresh, which is Android-only today.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn set_discovered_channels<'a>(
        &mut self,
        channels: &[ChannelMeta],
        channel_listings: impl IntoIterator<Item = &'a Listing>,
    ) {
        let groups = group_discovered_channels(channels, channel_listings, |pkg| {
            self.apps
                .iter()
                .find(|app| app.id == pkg)
                .map(|app| app.label.as_str())
        });
        if groups == self.provider_groups {
            return;
        }
        self.provider_groups = groups;
        let targets = self.step_targets();
        if !targets.contains(&self.focus) {
            self.focus = targets
                .first()
                .copied()
                .unwrap_or(OnboardingTarget::ActionPrimary);
        }
    }

    pub(crate) fn build_rows(&self) -> Vec<RowDefinition> {
        let mut rows = Vec::new();
        if self.include_watchlist {
            rows.push(default_watchlist_row());
        }
        if self.include_watch_next {
            rows.push(RowDefinition {
                id: "watch-next".into(),
                title: "Continue Watching".into(),
                enabled: true,
                source: RowSource::System(SystemRow::WatchNext),
            });
        }
        rows.push(RowDefinition {
            id: "favorites".into(),
            title: "Favorites".into(),
            enabled: true,
            source: RowSource::System(SystemRow::Favorites),
        });
        if self.include_trending_movies {
            rows.push(RowDefinition {
                id: "trending-movies".into(),
                title: "Trending Movies".into(),
                enabled: true,
                source: RowSource::Tmdb(TmdbRowSpec::trending_movies()),
            });
        }
        if self.include_trending_tv {
            rows.push(RowDefinition {
                id: "trending-tv".into(),
                title: "Trending TV".into(),
                enabled: true,
                source: RowSource::Tmdb(TmdbRowSpec::trending_tv()),
            });
        }
        for group in &self.provider_groups {
            for channel in &group.channels {
                if self
                    .selected_channels
                    .contains(&channel.meta.key.canonical_id())
                    && find_channel_row(&rows, &channel.meta.key).is_none()
                {
                    let id = next_row_id(&rows, "channel");
                    rows.push(RowDefinition {
                        id,
                        title: channel.meta.display_name.clone(),
                        enabled: true,
                        source: RowSource::AppChannel(channel.meta.key.clone()),
                    });
                }
            }
        }
        rows
    }

    pub(crate) fn resolved_starting_row(&self, rows: &[RowDefinition]) -> String {
        rows.iter()
            .find(|r| r.enabled && r.id == self.starting_row_id)
            .map(|r| r.id.clone())
            .unwrap_or_else(|| DEFAULT_INITIAL_ROW.to_owned())
    }

    pub(crate) fn cycle_starting_row(&mut self, forward: bool) {
        let rows = self.build_rows();
        if rows.is_empty() {
            return;
        }
        let idx = rows
            .iter()
            .position(|r| r.id == self.starting_row_id)
            .unwrap_or(0);
        let next = if forward {
            (idx + 1) % rows.len()
        } else {
            (idx + rows.len() - 1) % rows.len()
        };
        self.starting_row_id = rows[next].id.clone();
    }

    pub(crate) fn step_targets(&self) -> Vec<OnboardingTarget> {
        let mut targets = match self.step {
            OnboardingStep::Favorites => (0..self.apps.len())
                .map(OnboardingTarget::App)
                .collect::<Vec<_>>(),
            OnboardingStep::StarterRows => {
                let mut list = vec![
                    OnboardingTarget::BuiltinWatchlist,
                    OnboardingTarget::BuiltinWatchNext,
                    OnboardingTarget::BuiltinTrendingMovies,
                    OnboardingTarget::BuiltinTrendingTv,
                ];
                for (g_idx, group) in self.provider_groups.iter().enumerate() {
                    for c_idx in 0..group.channels.len() {
                        list.push(OnboardingTarget::Channel {
                            group: g_idx,
                            channel: c_idx,
                        });
                    }
                }
                list
            }
            OnboardingStep::DisplayAndStart => vec![
                OnboardingTarget::AmbientGlow,
                OnboardingTarget::CompactUi,
                OnboardingTarget::StartingRow,
            ],
            OnboardingStep::Permissions => vec![
                OnboardingTarget::ListingsPermission,
                OnboardingTarget::DefaultHome,
                OnboardingTarget::OverlayPermission,
                OnboardingTarget::AccessibilityOverride,
            ],
        };
        if self.step.prev().is_some() {
            targets.push(OnboardingTarget::ActionBack);
        }
        targets.push(OnboardingTarget::ActionSkip);
        targets.push(OnboardingTarget::ActionPrimary);
        targets
    }

    pub(crate) fn move_focus(&mut self, key: &str) -> bool {
        let targets = self.step_targets();
        let current = targets.iter().position(|t| *t == self.focus).unwrap_or(0);
        match key {
            "up" => {
                if current > 0 {
                    self.focus = targets[current - 1];
                    return true;
                }
            }
            "down" => {
                if current + 1 < targets.len() {
                    self.focus = targets[current + 1];
                    return true;
                }
            }
            "left" | "right" => {
                let forward = key == "right";
                match self.focus {
                    OnboardingTarget::StartingRow => {
                        self.cycle_starting_row(forward);
                        return true;
                    }
                    OnboardingTarget::ActionBack
                    | OnboardingTarget::ActionSkip
                    | OnboardingTarget::ActionPrimary => {
                        let actions: Vec<_> = targets
                            .into_iter()
                            .filter(|t| {
                                matches!(
                                    t,
                                    OnboardingTarget::ActionBack
                                        | OnboardingTarget::ActionSkip
                                        | OnboardingTarget::ActionPrimary
                                )
                            })
                            .collect();
                        if let Some(pos) = actions.iter().position(|t| *t == self.focus) {
                            let next = if forward {
                                (pos + 1).min(actions.len() - 1)
                            } else {
                                pos.saturating_sub(1)
                            };
                            self.focus = actions[next];
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        false
    }

    pub(crate) fn enter_step(&mut self, step: OnboardingStep) {
        self.step = step;
        let targets = self.step_targets();
        self.focus = targets
            .first()
            .copied()
            .unwrap_or(OnboardingTarget::ActionPrimary);
    }

    pub(crate) fn into_result(&self) -> OnboardingResult {
        let rows = self.build_rows();
        let preferred_initial_row = Some(self.resolved_starting_row(&rows));
        OnboardingResult {
            favorites: self.selected_favorites.clone(),
            rows,
            preferred_initial_row,
            glow: self.glow,
            compact_ui: self.compact_ui,
        }
    }
}

pub(crate) struct OnboardingView {
    focus_handle: FocusHandle,
    state: OnboardingState,
    app_artwork: BTreeMap<String, ImageSource>,
    app_banners: BTreeSet<String>,
    screenroom_logo: ImageSource,
    palette: AmbientPalette,
    scroll: ScrollHandle,
    target_indices: Vec<(OnboardingTarget, usize)>,
}

impl EventEmitter<OnboardingFinished> for OnboardingView {}

impl Focusable for OnboardingView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl OnboardingView {
    pub(crate) fn new<'a>(
        apps: Vec<TvApp>,
        initial_favorites: Vec<String>,
        artwork: &BTreeMap<String, AppArtwork>,
        discovered_channels: &[ChannelMeta],
        channel_listings: impl IntoIterator<Item = &'a Listing>,
        prefs: &Preferences,
        screenroom_logo: ImageSource,
        palette: AmbientPalette,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut app_artwork = BTreeMap::new();
        let mut app_banners = BTreeSet::new();
        for (id, art) in artwork {
            app_artwork.insert(id.clone(), ImageSource::Image(art.image.clone()));
            if art.banner {
                app_banners.insert(id.clone());
            }
        }
        Self {
            focus_handle: cx.focus_handle(),
            state: OnboardingState::new(
                apps,
                initial_favorites,
                discovered_channels,
                channel_listings,
                prefs,
            ),
            app_artwork,
            app_banners,
            screenroom_logo,
            palette,
            scroll: ScrollHandle::new(),
            target_indices: Vec::new(),
        }
    }

    /// Feeds late-arriving discovered channels into the wizard so step 2
    /// reflects live listings state; called by Home when listings refresh.
    /// Only Home's Android listings refresh calls this today.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn set_discovered_channels<'a>(
        &mut self,
        channels: &[ChannelMeta],
        channel_listings: impl IntoIterator<Item = &'a Listing>,
        cx: &mut Context<Self>,
    ) {
        self.state
            .set_discovered_channels(channels, channel_listings);
        cx.notify();
    }

    fn sync_scroll(&self) {
        if let Some((_, idx)) = self
            .target_indices
            .iter()
            .find(|(target, _)| *target == self.state.focus)
        {
            self.scroll.scroll_to_item(*idx);
        }
    }

    fn activate_target(&mut self, target: OnboardingTarget, cx: &mut Context<Self>) {
        self.state.focus = target;
        match target {
            OnboardingTarget::App(idx) => {
                if let Some(id) = self.state.apps.get(idx).map(|a| a.id.clone()) {
                    self.state.toggle_favorite(&id);
                }
            }
            OnboardingTarget::BuiltinWatchlist => {
                self.state.include_watchlist = !self.state.include_watchlist;
            }
            OnboardingTarget::BuiltinWatchNext => {
                self.state.include_watch_next = !self.state.include_watch_next;
            }
            OnboardingTarget::BuiltinTrendingMovies => {
                self.state.include_trending_movies = !self.state.include_trending_movies;
            }
            OnboardingTarget::BuiltinTrendingTv => {
                self.state.include_trending_tv = !self.state.include_trending_tv;
            }
            OnboardingTarget::Channel { group, channel } => {
                if let Some(key) = self
                    .state
                    .provider_groups
                    .get(group)
                    .and_then(|g| g.channels.get(channel))
                    .map(|c| c.meta.key.clone())
                {
                    self.state.toggle_channel(&key);
                }
            }
            OnboardingTarget::AmbientGlow => self.state.glow = !self.state.glow,
            OnboardingTarget::CompactUi => self.state.compact_ui = !self.state.compact_ui,
            OnboardingTarget::StartingRow => self.state.cycle_starting_row(true),
            OnboardingTarget::ListingsPermission => {
                #[cfg(target_os = "android")]
                crate::android::request_listings_permission();
                #[cfg(not(target_os = "android"))]
                let _ = ();
            }
            OnboardingTarget::DefaultHome => {
                #[cfg(target_os = "android")]
                crate::android::open_home_setting(
                    crate::preferences::HomeSettingAction::ChooseHome,
                );
                #[cfg(not(target_os = "android"))]
                let _ = ();
            }
            OnboardingTarget::OverlayPermission => {
                #[cfg(target_os = "android")]
                crate::android::open_home_setting(crate::preferences::HomeSettingAction::Overlay);
                #[cfg(not(target_os = "android"))]
                let _ = ();
            }
            OnboardingTarget::AccessibilityOverride => {
                #[cfg(target_os = "android")]
                crate::android::open_home_setting(
                    crate::preferences::HomeSettingAction::Accessibility,
                );
                #[cfg(not(target_os = "android"))]
                let _ = ();
            }
            OnboardingTarget::ActionBack => {
                if let Some(prev) = self.state.step.prev() {
                    self.state.enter_step(prev);
                    self.scroll.scroll_to_item(0);
                }
            }
            OnboardingTarget::ActionSkip => {
                cx.emit(OnboardingFinished::Skipped);
                return;
            }
            OnboardingTarget::ActionPrimary => {
                if let Some(next) = self.state.step.next() {
                    self.state.enter_step(next);
                    self.scroll.scroll_to_item(0);
                } else {
                    cx.emit(OnboardingFinished::Completed(self.state.into_result()));
                    return;
                }
            }
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "up" | "down" | "left" | "right" => {
                if self.state.move_focus(key) {
                    self.sync_scroll();
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" => {
                if !event.is_held {
                    self.activate_target(self.state.focus, cx);
                }
                cx.stop_propagation();
            }
            "escape" => {
                if let Some(prev) = self.state.step.prev() {
                    self.state.enter_step(prev);
                    self.scroll.scroll_to_item(0);
                } else if self.state.focus == OnboardingTarget::ActionSkip {
                    cx.emit(OnboardingFinished::Skipped);
                } else {
                    self.state.focus = OnboardingTarget::ActionSkip;
                    self.sync_scroll();
                }
                cx.notify();
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

impl Render for OnboardingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent_rgb = self.palette.accent;
        let accent = AmbientPalette::to_rgb_u32(accent_rgb);
        let wash_top = rgba(AmbientPalette::to_rgba_u32(
            self.palette.glow_tint,
            if self.state.glow { 0.48 } else { 0.12 },
        ));
        let shadow: Hsla = rgba(0x00000080).into();

        let mut pane: PaneBuilder<AnyElement, OnboardingTarget> = PaneBuilder::new();
        pane.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.25))
                .child(section_eyebrow(self.state.step.eyebrow(), accent_rgb))
                .child(editorial_heading(self.state.step.heading()))
                .child(
                    div()
                        .text_size(rems(0.9))
                        .text_color(rgb(0x9aa7ba))
                        .child(self.state.step.subtitle()),
                )
                .into_any_element(),
        );

        match self.state.step {
            OnboardingStep::Favorites => {
                if self.state.apps.is_empty() {
                    pane.push(
                        div()
                            .px(rems(1.0))
                            .py(rems(0.85))
                            .rounded(rems(0.75))
                            .border_1()
                            .border_color(rgba(0xffffff14))
                            .bg(rgba(0xffffff08))
                            .text_size(rems(0.9))
                            .text_color(rgb(0x9aa7ba))
                            .child("No Leanback TV apps reported yet. You can pin apps later in Settings → Favorites.")
                            .into_any_element(),
                    );
                } else {
                    for (idx, app) in self.state.apps.iter().enumerate() {
                        let target = OnboardingTarget::App(idx);
                        let focused = self.state.focus == target;
                        let pinned = self.state.is_favorite(&app.id);
                        let badge = if let Some(img_src) = self.app_artwork.get(&app.id) {
                            if self.app_banners.contains(&app.id) {
                                div()
                                    .flex_none()
                                    .w(px(56.0))
                                    .h(px(32.0))
                                    .rounded(rems(0.42))
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(rgba(0xffffff1f))
                                    .child(
                                        img(img_src.clone())
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Cover),
                                    )
                            } else {
                                div()
                                    .flex_none()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(rems(0.5))
                                    .overflow_hidden()
                                    .bg(rgba(0xffffff10))
                                    .border_1()
                                    .border_color(rgba(0xffffff1f))
                                    .p(px(3.0))
                                    .child(
                                        img(img_src.clone())
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Contain),
                                    )
                            }
                        } else {
                            app_artwork_badge(None, &app.label, &app.id, accent_rgb)
                        };
                        let row = hairline_row(focused, false, accent_rgb)
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .gap(rems(0.85))
                                    .child(badge)
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .text_size(rems(1.0625))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xf6f4f0))
                                            .child(app.label.clone()),
                                    ),
                            )
                            .child(status_pill(
                                if pinned { "Pinned" } else { "Pin" },
                                pinned,
                                accent_rgb,
                            ));
                        let el = div()
                            .id(format!("ob-app:{}", app.id))
                            .flex_none()
                            .child(row)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.activate_target(target, cx);
                            }))
                            .into_any_element();
                        pane.push_target(target, el);
                    }
                }
            }
            OnboardingStep::StarterRows => {
                pane.push(
                    div()
                        .pt(rems(0.35))
                        .pb(rems(0.2))
                        .px(rems(0.25))
                        .child(section_heading("BUILT-IN SHELVES"))
                        .into_any_element(),
                );
                let builtins = [
                    (
                        OnboardingTarget::BuiltinWatchlist,
                        SourceBadgeKind::SystemWatchlist,
                        "Watchlist",
                        "Local account-free queue for movies, shows, and videos",
                        self.state.include_watchlist,
                    ),
                    (
                        OnboardingTarget::BuiltinWatchNext,
                        SourceBadgeKind::SystemWatchNext,
                        "Continue Watching",
                        "Resume items published to Android TV Watch Next",
                        self.state.include_watch_next,
                    ),
                    (
                        OnboardingTarget::BuiltinTrendingMovies,
                        SourceBadgeKind::Tmdb,
                        "Trending Movies",
                        "Weekly trending films with digital availability filtering",
                        self.state.include_trending_movies,
                    ),
                    (
                        OnboardingTarget::BuiltinTrendingTv,
                        SourceBadgeKind::Tmdb,
                        "Trending TV",
                        "Weekly trending series from TMDB",
                        self.state.include_trending_tv,
                    ),
                ];
                for (target, badge_kind, title, sub, on) in builtins {
                    let focused = self.state.focus == target;
                    let row = hairline_row(focused, false, accent_rgb)
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .items_center()
                                .gap(rems(0.85))
                                .child(source_icon_badge(badge_kind, accent_rgb))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(rems(0.1))
                                        .child(
                                            div()
                                                .text_size(rems(1.0625))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xf6f4f0))
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(0.85))
                                                .text_color(rgb(0x9aa7ba))
                                                .child(sub),
                                        ),
                                ),
                        )
                        .child(tactile_switch(on, accent_rgb));
                    let el = div()
                        .id(format!("ob-builtin:{title}"))
                        .flex_none()
                        .child(row)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.activate_target(target, cx);
                        }))
                        .into_any_element();
                    pane.push_target(target, el);
                }

                if !self.state.provider_groups.is_empty() {
                    pane.push(
                        div()
                            .pt(rems(0.75))
                            .pb(rems(0.2))
                            .px(rems(0.25))
                            .child(section_heading("DETECTED APP CHANNELS"))
                            .into_any_element(),
                    );
                    for (g_idx, group) in self.state.provider_groups.iter().enumerate() {
                        for (c_idx, channel) in group.channels.iter().enumerate() {
                            let target = OnboardingTarget::Channel {
                                group: g_idx,
                                channel: c_idx,
                            };
                            let focused = self.state.focus == target;
                            let on = self
                                .state
                                .selected_channels
                                .contains(&channel.meta.key.canonical_id());
                            let row = hairline_row(focused, false, accent_rgb)
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(rems(0.1))
                                        .child(
                                            div()
                                                .text_size(rems(1.0625))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xf6f4f0))
                                                .child(channel.meta.display_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(0.85))
                                                .text_color(rgb(0x9aa7ba))
                                                .child(group.publisher.clone()),
                                        ),
                                )
                                .child(tactile_switch(on, accent_rgb));
                            let el = div()
                                .id(format!("ob-ch:{g_idx}:{c_idx}"))
                                .flex_none()
                                .child(row)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.activate_target(target, cx);
                                }))
                                .into_any_element();
                            pane.push_target(target, el);
                        }
                    }
                }
            }
            OnboardingStep::DisplayAndStart => {
                let rows = self.state.build_rows();
                let starting_title = rows
                    .iter()
                    .find(|r| r.id == self.state.resolved_starting_row(&rows))
                    .map(|r| r.title.clone())
                    .unwrap_or_else(|| "Favorites".into());

                let items: Vec<(OnboardingTarget, String, &str, AnyElement)> = vec![
                    (
                        OnboardingTarget::AmbientGlow,
                        "Ambient Glow".into(),
                        "Tint backdrop lighting with focused artwork colors",
                        tactile_switch(self.state.glow, accent_rgb).into_any_element(),
                    ),
                    (
                        OnboardingTarget::CompactUi,
                        "Compact UI".into(),
                        "Slightly smaller scale for denser shelves",
                        tactile_switch(self.state.compact_ui, accent_rgb).into_any_element(),
                    ),
                    (
                        OnboardingTarget::StartingRow,
                        "Starting Row".into(),
                        "← / → Row focused first when opening Home",
                        cycler_pill(
                            &starting_title,
                            self.state.focus == OnboardingTarget::StartingRow,
                        )
                        .into_any_element(),
                    ),
                ];

                for (target, title, sub, control) in items {
                    let focused = self.state.focus == target;
                    let row = hairline_row(focused, false, accent_rgb)
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(rems(0.1))
                                .child(
                                    div()
                                        .text_size(rems(1.0625))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0xf6f4f0))
                                        .child(title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(rems(0.85))
                                        .text_color(rgb(0x9aa7ba))
                                        .child(sub),
                                ),
                        )
                        .child(control);
                    let el = div()
                        .id(format!("ob-disp:{title}"))
                        .flex_none()
                        .child(row)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.activate_target(target, cx);
                        }))
                        .into_any_element();
                    pane.push_target(target, el);
                }
            }
            OnboardingStep::Permissions => {
                let perms = [
                    (
                        OnboardingTarget::ListingsPermission,
                        "Android TV Listings Permission",
                        "Allows Watch Next and app recommendation channels to appear on Home",
                        "Grant",
                    ),
                    (
                        OnboardingTarget::DefaultHome,
                        "Default Home App",
                        "Choose Screenroom as your device's Home launcher",
                        "Open",
                    ),
                    (
                        OnboardingTarget::OverlayPermission,
                        "Display Over Other Apps",
                        "Optional: required if using the Home-button Accessibility fallback",
                        "Open",
                    ),
                    (
                        OnboardingTarget::AccessibilityOverride,
                        "Accessibility Home Override",
                        "Optional: opens Screenroom when the OEM launcher intercepts Home (re-enable after APK updates)",
                        "Open",
                    ),
                ];
                for (target, title, sub, pill) in perms {
                    let focused = self.state.focus == target;
                    let row = hairline_row(focused, false, accent_rgb)
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(rems(0.1))
                                .child(
                                    div()
                                        .text_size(rems(1.0625))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0xf6f4f0))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(rems(0.85))
                                        .text_color(rgb(0x9aa7ba))
                                        .child(sub),
                                ),
                        )
                        .child(status_pill(pill, focused, accent_rgb));
                    let el = div()
                        .id(format!("ob-perm:{title}"))
                        .flex_none()
                        .child(row)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.activate_target(target, cx);
                        }))
                        .into_any_element();
                    pane.push_target(target, el);
                }
            }
        }

        // Bottom action bar inside the scrollable stage so D-pad Down reaches it cleanly.
        let primary_label = if self.state.step.next().is_some() {
            "Continue"
        } else {
            "Finish setup"
        };
        let mut action_bar = div()
            .flex_none()
            .pt(rems(1.1))
            .flex()
            .items_center()
            .justify_between()
            .gap(rems(0.75));

        let mut left_actions = div().flex().items_center().gap(rems(0.65));
        if self.state.step.prev().is_some() {
            let back_focused = self.state.focus == OnboardingTarget::ActionBack;
            left_actions = left_actions.child(
                div()
                    .id("ob-act:back")
                    .px(rems(1.05))
                    .py(rems(0.5))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(if back_focused { 0xffffffff } else { 0xffffff22 }))
                    .bg(rgba(if back_focused { 0xffffff28 } else { 0xffffff10 }))
                    .text_size(rems(0.875))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xf6f4f0))
                    .child("‹ Back")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.activate_target(OnboardingTarget::ActionBack, cx);
                    })),
            );
        }
        let skip_focused = self.state.focus == OnboardingTarget::ActionSkip;
        left_actions = left_actions.child(
            div()
                .id("ob-act:skip")
                .px(rems(1.05))
                .py(rems(0.5))
                .rounded_full()
                .border_1()
                .border_color(rgba(if skip_focused { 0xffffffff } else { 0xffffff1a }))
                .bg(rgba(if skip_focused { 0xffffff24 } else { 0xffffff08 }))
                .text_size(rems(0.875))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if skip_focused { 0xf6f4f0 } else { 0x9aa7ba }))
                .child("Skip setup")
                .on_click(cx.listener(|view, _, _, cx| {
                    view.activate_target(OnboardingTarget::ActionSkip, cx);
                })),
        );

        let primary_focused = self.state.focus == OnboardingTarget::ActionPrimary;
        let primary_btn = div()
            .id("ob-act:primary")
            .px(rems(1.4))
            .py(rems(0.55))
            .rounded_full()
            .border_1()
            .border_color(rgba(if primary_focused {
                0xffffffff
            } else {
                0xffffff33
            }))
            .bg(rgb(if primary_focused { 0xf6f4f0 } else { accent }))
            .text_size(rems(0.9))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(crate::theme::BASE_BACKGROUND))
            .child(primary_label)
            .on_click(cx.listener(|view, _, _, cx| {
                view.activate_target(OnboardingTarget::ActionPrimary, cx);
            }));

        action_bar = action_bar.child(left_actions).child(primary_btn);
        let action_targets = self
            .state
            .step_targets()
            .into_iter()
            .filter(|t| {
                matches!(
                    t,
                    OnboardingTarget::ActionBack
                        | OnboardingTarget::ActionSkip
                        | OnboardingTarget::ActionPrimary
                )
            })
            .collect::<Vec<_>>();
        pane.push_targets(action_targets, action_bar.into_any_element());

        let (children, targets) = pane.finish();
        // The pane recorded the exact child index for every rendered target, so
        // sync_scroll matches 1:1 without any manual index arithmetic.
        self.target_indices = targets;

        div()
            .id("screenroom-onboarding")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .absolute()
            .inset_0()
            .bg(rgba(0x0a0d13eb))
            .flex()
            .child(div().absolute().inset_0().bg(linear_gradient(
                135.0,
                linear_color_stop(rgba(0x0a0d13d8), 0.25),
                linear_color_stop(wash_top, 1.0),
            )))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    // LEFT RAIL (28%)
                    .child(
                        div()
                            .w(gpui::relative(0.28))
                            .h_full()
                            .flex_none()
                            .px(rems(1.75))
                            .py(rems(2.25))
                            .bg(rgba(0x0a0d1399))
                            .border_r_1()
                            .border_color(rgba(0xffffff12))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(rems(2.0))
                                    .child(
                                        div()
                                            .px(rems(0.65))
                                            .flex()
                                            .items_center()
                                            .gap(rems(0.85))
                                            .child(
                                                img(self.screenroom_logo.clone())
                                                    .flex_none()
                                                    .w(px(36.0))
                                                    .h(px(36.0))
                                                    .rounded(rems(0.55))
                                                    .object_fit(gpui::ObjectFit::Cover),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .child(section_eyebrow(
                                                        "FIRST-RUN SETUP",
                                                        accent_rgb,
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(rems(1.875))
                                                            .line_height(rems(1.95))
                                                            .font_family(crate::theme::SERIF_FONT)
                                                            .text_color(rgb(0xf6f4f0))
                                                            .child("Welcome"),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(rems(0.35))
                                            .children(OnboardingStep::ALL.into_iter().map(|step| {
                                                let active = self.state.step == step;
                                                let done = step.index() < self.state.step.index();
                                                div()
                                                    .relative()
                                                    .h(rems(2.75))
                                                    .px(rems(1.0))
                                                    .rounded(rems(0.75))
                                                    .bg(if active {
                                                        rgba(0x202938ff)
                                                    } else {
                                                        rgba(0xffffff06)
                                                    })
                                                    .when(active, |el| {
                                                        el.shadow(vec![
                                                            BoxShadow::new(
                                                                px(0.0),
                                                                px(6.0),
                                                                shadow,
                                                            )
                                                            .blur_radius(px(12.0)),
                                                        ])
                                                        .child(focus_ring(0.75, 1.0))
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(rems(0.95))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(if active {
                                                                0xf6f4f0
                                                            } else if done {
                                                                0xc8d2e0
                                                            } else {
                                                                0x9aa7ba
                                                            }))
                                                            .child(step.rail_label()),
                                                    )
                                                    .when(done, |el| {
                                                        el.child(
                                                            div()
                                                                .text_size(rems(0.85))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(rgb(accent))
                                                                .child("✓"),
                                                        )
                                                    })
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .px(rems(0.65))
                                    .text_size(rems(0.8))
                                    .text_color(rgb(0x9aa7ba))
                                    .child("Every step is optional and can be changed later in Settings."),
                            ),
                    )
                    // RIGHT STAGE (72%)
                    .child(
                        div()
                            .id("onboarding-right-pane")
                            .w(gpui::relative(0.72))
                            .h_full()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px(rems(3.25))
                            .py(rems(2.25))
                            .flex()
                            .flex_col()
                            .gap(rems(0.55))
                            .children(children),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    #[test]
    fn onboarding_state_builds_clean_rows_and_starting_row() {
        let apps = vec![
            TvApp {
                id: "com.example.one".into(),
                label: "App One".into(),
            },
            TvApp {
                id: "com.example.two".into(),
                label: "App Two".into(),
            },
        ];
        let channels = vec![ChannelMeta {
            key: ChannelKey::by_display_name("com.example.one", "Featured"),
            channel_id: "1".into(),
            package_name: "com.example.one".into(),
            publisher: "App One".into(),
            display_name: "Featured".into(),
            internal_provider_id: None,
            browsable: true,
        }];
        let mut state = OnboardingState::new(
            apps,
            vec!["com.example.one".into()],
            &channels,
            [],
            &Preferences::default(),
        );
        assert_eq!(state.step, OnboardingStep::Favorites);
        state.toggle_favorite("com.example.two");
        assert_eq!(
            state.selected_favorites,
            vec!["com.example.one", "com.example.two"]
        );

        state.enter_step(OnboardingStep::StarterRows);
        state.include_watch_next = false;
        state.toggle_channel(&channels[0].key);

        state.enter_step(OnboardingStep::DisplayAndStart);
        state.starting_row_id = "trending-movies".into();

        let result = state.into_result();
        assert_eq!(
            result.preferred_initial_row.as_deref(),
            Some("trending-movies")
        );
        let ids: Vec<&str> = result.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "watchlist",
                "favorites",
                "trending-movies",
                "trending-tv",
                "channel-1",
            ]
        );
        let movies_spec = match &result.rows[2].source {
            RowSource::Tmdb(spec) => spec,
            other => panic!("expected Tmdb row, got {other:?}"),
        };
        // Onboarding no longer sets a region: the old Region control was a
        // no-op because Trending presets strip it during sanitization.
        assert_eq!(movies_spec.region, None);
    }

    #[test]
    fn onboarding_step_two_reacts_to_late_arriving_channels() {
        let apps = vec![TvApp {
            id: "com.example.one".into(),
            label: "App One".into(),
        }];
        let mut state = OnboardingState::new(apps, vec![], &[], [], &Preferences::default());
        assert!(state.provider_groups.is_empty());

        state.enter_step(OnboardingStep::StarterRows);
        assert_eq!(
            state.step_targets(),
            vec![
                OnboardingTarget::BuiltinWatchlist,
                OnboardingTarget::BuiltinWatchNext,
                OnboardingTarget::BuiltinTrendingMovies,
                OnboardingTarget::BuiltinTrendingTv,
                OnboardingTarget::ActionBack,
                OnboardingTarget::ActionSkip,
                OnboardingTarget::ActionPrimary,
            ]
        );

        // Listings arrive after onboarding opened: the channels show up and
        // stay targetable without restarting the step.
        let late = ChannelMeta {
            key: ChannelKey::by_display_name("com.example.one", "Featured"),
            channel_id: "1".into(),
            package_name: "com.example.one".into(),
            publisher: "App One".into(),
            display_name: "Featured".into(),
            internal_provider_id: None,
            browsable: true,
        };
        state.set_discovered_channels(&[late.clone()], []);
        assert_eq!(state.provider_groups.len(), 1);
        assert!(state.step_targets().contains(&OnboardingTarget::Channel {
            group: 0,
            channel: 0
        }));

        // Selecting a channel survives a refresh that re-reports the listing.
        state.toggle_channel(&late.key);
        state.set_discovered_channels(&[late], []);
        assert!(
            state.selected_channels.contains(
                &ChannelKey::by_display_name("com.example.one", "Featured").canonical_id()
            )
        );

        // Focus is re-clamped if the targeted channel disappears.
        state.focus = OnboardingTarget::Channel {
            group: 0,
            channel: 0,
        };
        state.set_discovered_channels(&[], []);
        assert_eq!(state.provider_groups.len(), 0);
        assert_ne!(
            state.focus,
            OnboardingTarget::Channel {
                group: 0,
                channel: 0
            }
        );
    }

    #[test]
    fn onboarding_step_two_shows_non_browsable_channels_with_programs() {
        let apps = vec![TvApp {
            id: "com.example.one".into(),
            label: "App One".into(),
        }];
        let key = ChannelKey::by_display_name("com.example.one", "Featured");
        let channel = ChannelMeta {
            key: key.clone(),
            channel_id: "1".into(),
            package_name: "com.example.one".into(),
            publisher: "App One".into(),
            display_name: "Featured".into(),
            internal_provider_id: None,
            browsable: false,
        };
        // Without live listings a non-browsable channel stays hidden.
        let state = OnboardingState::new(
            apps.clone(),
            vec![],
            &[channel.clone()],
            [],
            &Preferences::default(),
        );
        assert!(state.provider_groups.is_empty());

        // Once the listings publish programs for it, it shows up in step 2
        // like it does in Settings instead of being dropped for not being
        // browsable.
        let listing = Listing {
            id: "ch-1-0".into(),
            package: "com.example.one".into(),
            publisher: "App One".into(),
            source: screenroom_core::tv_listings::ListingSource::Channel(key.clone()),
            channel_name: Some("Featured".into()),
            title: "Now Playing".into(),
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
        };
        let mut state = OnboardingState::new(
            apps,
            vec![],
            &[channel.clone()],
            [&listing],
            &Preferences::default(),
        );
        assert_eq!(state.provider_groups.len(), 1);
        assert_eq!(state.provider_groups[0].channels[0].item_count, 1);
        assert_eq!(
            state.provider_groups[0].channels[0].preview_titles,
            vec!["Now Playing".to_owned()]
        );
        state.set_discovered_channels(&[channel], [&listing]);
        assert_eq!(state.provider_groups.len(), 1);
        state.enter_step(OnboardingStep::StarterRows);
        assert!(state.step_targets().contains(&OnboardingTarget::Channel {
            group: 0,
            channel: 0
        }));
    }
}
