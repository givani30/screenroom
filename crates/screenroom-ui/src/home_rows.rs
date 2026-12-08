use std::time::Instant;

use gpui::{
    BoxShadow, Context, Focusable, FontWeight, Hsla, ImageSource, ScrollHandle, Window, div, img,
    prelude::*, px, rems, rgb, rgba,
};
use gpui_kit::component::input::Input;
use screenroom_core::{
    color::AmbientPalette,
    navigation::Route,
    providers::publisher_label,
    rows::{
        RowDefinition, RowSource, SystemRow, TMDB_WATCH_PROVIDERS, TmdbMediaType, TmdbPreset,
        TmdbRowSpec, TmdbSortOrder, ensure_watchlist_row_above_continue_watching, find_channel_row,
        has_system_row, next_row_id, remove_row, rename_row, reset_rows_to_default,
        tmdb_genres_for_media_type, tmdb_sort_orders_for_media_type, tmdb_supports_region,
    },
    tv_listings::{DiscoveredChannel, ProviderChannelGroup, group_discovered_channels},
};

use crate::{Home, modals::modal_button, settings, shelves::focus_ring};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HomeRowsFocus {
    ActiveRow(String),
    AddWatchlist,
    AddWatchNext,
    AddFavorites,
    AddTmdb,
    Provider(String),
    RestoreHidden,
    ResetDefaults,
}

impl Default for HomeRowsFocus {
    fn default() -> Self {
        Self::AddTmdb
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RenameFocus {
    #[default]
    Input,
    Save,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TmdbPicker {
    Genres,
    WatchProviders,
}

#[derive(Clone, Debug)]
pub(crate) struct TmdbDraft {
    pub editing_row_id: Option<String>,
    pub spec: TmdbRowSpec,
    pub custom_title: Option<String>,
    pub editing_name: bool,
}

impl TmdbDraft {
    fn title(&self) -> String {
        self.custom_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.spec.suggested_title())
    }
}

#[derive(Default)]
pub(crate) struct HomeRowsState {
    pub focus: HomeRowsFocus,
    pub scroll: ScrollHandle,
    pub row_action_selected: usize,
    pub rename_focus: RenameFocus,
    pub reset_selected: usize,
    pub provider_selected: usize,
    pub provider_scroll: ScrollHandle,
    pub tmdb_draft: Option<TmdbDraft>,
    pub tmdb_selected: usize,
    pub tmdb_scroll: ScrollHandle,
    pub tmdb_picker: Option<TmdbPicker>,
    pub tmdb_picker_selected: usize,
    pub tmdb_picker_scroll: ScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAction {
    MoveUp,
    MoveDown,
    ToggleVisible,
    Rename,
    ConfigureTmdb,
    SetStartingRow,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TmdbField {
    Title,
    Preset,
    MediaType,
    SortOrder,
    Genres,
    YearMin,
    YearMax,
    MinRating,
    MinVotes,
    WatchProviders,
    Region,
    Limit,
    Save,
    Cancel,
}

const PRESETS: &[TmdbPreset] = &[
    TmdbPreset::Trending,
    TmdbPreset::Popular,
    TmdbPreset::TopRated,
    TmdbPreset::Upcoming,
    TmdbPreset::Discover,
];

const MEDIA_TYPES: &[TmdbMediaType] = &[
    TmdbMediaType::Movie,
    TmdbMediaType::Tv,
    TmdbMediaType::Mixed,
];

const YEAR_OPTIONS: &[Option<u16>] = &[
    None,
    Some(1980),
    Some(1990),
    Some(2000),
    Some(2010),
    Some(2015),
    Some(2020),
    Some(2022),
    Some(2024),
    Some(2025),
    Some(2026),
];

const RATING_OPTIONS: &[Option<f32>] = &[
    None,
    Some(5.0),
    Some(6.0),
    Some(6.5),
    Some(7.0),
    Some(7.5),
    Some(8.0),
    Some(8.5),
];

const VOTE_OPTIONS: &[Option<u32>] = &[None, Some(50), Some(100), Some(250), Some(500), Some(1000)];

const REGION_OPTIONS: &[Option<&str>] = &[
    None,
    Some("US"),
    Some("GB"),
    Some("NL"),
    Some("DE"),
    Some("FR"),
    Some("JP"),
    Some("CA"),
    Some("AU"),
];

const LIMIT_OPTIONS: &[u8] = &[10, 15, 20, 30, 40];

impl Home {
    pub(crate) fn home_rows_open(&self) -> bool {
        matches!(
            self.navigation.route(),
            Route::HomeRows
                | Route::RowActions(_)
                | Route::RenameRow(_)
                | Route::ProviderChannels(_)
                | Route::TmdbRowEditor(_)
                | Route::ResetRowsConfirm
        )
    }

    pub(crate) fn reset_home_rows_transients(&mut self) {
        self.home_rows.tmdb_picker = None;
        if let Some(draft) = self.home_rows.tmdb_draft.as_mut() {
            draft.editing_name = false;
        }
    }

    pub(crate) fn open_home_rows(&mut self, cx: &mut Context<Self>) {
        self.navigation.open(Route::HomeRows);
        self.route_transition = Some(Instant::now());
        self.reset_home_rows_transients();
        self.home_rows.focus = self
            .preferences
            .rows
            .first()
            .map_or(HomeRowsFocus::AddTmdb, |row| {
                HomeRowsFocus::ActiveRow(row.id.clone())
            });
        self.home_rows.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn provider_groups(&self) -> Vec<ProviderChannelGroup> {
        group_discovered_channels(
            &self.discovered_channels,
            self.listings.values(),
            |package| self.launcher.app(package).map(|app| app.label.as_str()),
        )
    }

    /// Returns `(focus_target, exact_child_index)` inside `#home-rows-panel` so
    /// D-pad navigation scrolls directly to each item regardless of section headers.
    fn home_rows_targets(&self, groups: &[ProviderChannelGroup]) -> Vec<(HomeRowsFocus, usize)> {
        let mut targets = Vec::new();
        // Child 0: header, Child 1: ACTIVE HOME ROWS section heading
        let mut idx = 2usize;
        if self.preferences.rows.is_empty() {
            idx += 1; // empty notice
        } else {
            for row in &self.preferences.rows {
                targets.push((HomeRowsFocus::ActiveRow(row.id.clone()), idx));
                idx += 1;
            }
        }
        // ADD ROWS heading + BUILT-IN subheading
        idx += 2;
        if !has_system_row(&self.preferences.rows, SystemRow::Watchlist) {
            targets.push((HomeRowsFocus::AddWatchlist, idx));
            idx += 1;
        }
        if !has_system_row(&self.preferences.rows, SystemRow::WatchNext) {
            targets.push((HomeRowsFocus::AddWatchNext, idx));
            idx += 1;
        }
        if !has_system_row(&self.preferences.rows, SystemRow::Favorites) {
            targets.push((HomeRowsFocus::AddFavorites, idx));
            idx += 1;
        }
        targets.push((HomeRowsFocus::AddTmdb, idx));
        idx += 1;
        // EXTERNAL APP PROVIDERS subheading
        idx += 1;
        if groups.is_empty() {
            idx += 1; // empty notice
        } else {
            for group in groups {
                targets.push((HomeRowsFocus::Provider(group.package_name.clone()), idx));
                idx += 1;
            }
        }
        // MAINTENANCE subheading
        idx += 1;
        targets.push((HomeRowsFocus::RestoreHidden, idx));
        idx += 1;
        targets.push((HomeRowsFocus::ResetDefaults, idx));
        targets
    }

    fn sync_home_rows_scroll(&self, groups: &[ProviderChannelGroup]) {
        let targets = self.home_rows_targets(groups);
        if let Some((_, child_idx)) = targets
            .iter()
            .find(|(focus, _)| *focus == self.home_rows.focus)
        {
            self.home_rows.scroll.scroll_to_item(*child_idx);
        }
    }

    fn row_actions_for(&self, row_id: &str) -> Vec<RowAction> {
        let Some(index) = self
            .preferences
            .rows
            .iter()
            .position(|row| row.id == row_id)
        else {
            return Vec::new();
        };
        let row = &self.preferences.rows[index];
        let is_favorites = matches!(row.source, RowSource::System(SystemRow::Favorites));
        let is_tmdb = matches!(row.source, RowSource::Tmdb(_));
        let mut actions = Vec::new();
        if index > 0 {
            actions.push(RowAction::MoveUp);
        }
        if index + 1 < self.preferences.rows.len() {
            actions.push(RowAction::MoveDown);
        }
        if !is_favorites {
            actions.push(RowAction::ToggleVisible);
        }
        actions.push(RowAction::Rename);
        if is_tmdb {
            actions.push(RowAction::ConfigureTmdb);
        }
        actions.push(RowAction::SetStartingRow);
        if !is_favorites {
            actions.push(RowAction::Remove);
        }
        actions
    }

    fn tmdb_fields_for(draft: &TmdbDraft) -> Vec<TmdbField> {
        let mut fields = vec![TmdbField::Title, TmdbField::Preset, TmdbField::MediaType];
        if draft.spec.preset == TmdbPreset::Discover {
            fields.push(TmdbField::SortOrder);
            fields.push(TmdbField::Genres);
            fields.push(TmdbField::YearMin);
            fields.push(TmdbField::YearMax);
            fields.push(TmdbField::MinRating);
            fields.push(TmdbField::MinVotes);
            fields.push(TmdbField::WatchProviders);
        }
        if tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
            fields.push(TmdbField::Region);
        }
        fields.push(TmdbField::Limit);
        fields.push(TmdbField::Save);
        fields.push(TmdbField::Cancel);
        fields
    }

    fn open_row_actions(&mut self, row_id: String, cx: &mut Context<Self>) {
        self.home_rows.focus = HomeRowsFocus::ActiveRow(row_id.clone());
        self.home_rows.row_action_selected = 0;
        self.navigation.open(Route::RowActions(row_id));
        self.route_transition = Some(Instant::now());
        cx.notify();
    }

    fn open_rename_row(&mut self, row_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let current_title = self
            .preferences
            .rows
            .iter()
            .find(|r| r.id == row_id)
            .map(|r| r.title.clone())
            .unwrap_or_default();
        self.row_name_input
            .update(cx, |input, cx| input.set_value(&current_title, window, cx));
        self.home_rows.rename_focus = RenameFocus::Input;
        self.navigation.open(Route::RenameRow(row_id));
        self.route_transition = Some(Instant::now());
        self.row_name_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(crate) fn commit_row_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Route::RenameRow(row_id) = self.navigation.route().clone() {
            let value = self.row_name_input.read(cx).value();
            if rename_row(&mut self.preferences.rows, &row_id, &value) {
                self.apply_settings(window, cx);
            }
            self.navigation.back();
            self.route_transition = Some(Instant::now());
            self.keyboard_focus.focus(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn commit_tmdb_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self.home_rows.tmdb_draft.as_mut() {
            let value = self.row_name_input.read(cx).value();
            let trimmed = value.trim().to_owned();
            draft.custom_title = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
            draft.editing_name = false;
        }
        self.keyboard_focus.focus(window, cx);
        cx.notify();
    }

    fn open_provider_channels(&mut self, package_name: String, cx: &mut Context<Self>) {
        self.home_rows.focus = HomeRowsFocus::Provider(package_name.clone());
        self.home_rows.provider_selected = 0;
        self.home_rows.provider_scroll.scroll_to_item(0);
        self.navigation.open(Route::ProviderChannels(package_name));
        self.route_transition = Some(Instant::now());
        cx.notify();
    }

    fn open_tmdb_editor(&mut self, row_id: Option<String>, cx: &mut Context<Self>) {
        let draft = if let Some(id) = &row_id {
            let Some(row) = self.preferences.rows.iter().find(|r| r.id == *id) else {
                return;
            };
            let RowSource::Tmdb(spec) = &row.source else {
                return;
            };
            TmdbDraft {
                editing_row_id: Some(id.clone()),
                spec: spec.clone(),
                custom_title: Some(row.title.clone()),
                editing_name: false,
            }
        } else {
            TmdbDraft {
                editing_row_id: None,
                spec: TmdbRowSpec::default(),
                custom_title: None,
                editing_name: false,
            }
        };
        self.home_rows.tmdb_draft = Some(draft);
        self.home_rows.tmdb_selected = 0;
        self.home_rows.tmdb_picker = None;
        self.home_rows.tmdb_scroll.scroll_to_item(0);
        self.navigation.open(Route::TmdbRowEditor(row_id));
        self.route_transition = Some(Instant::now());
        cx.notify();
    }

    fn toggle_discovered_channel(
        &mut self,
        channel: &DiscoveredChannel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing) = find_channel_row(&self.preferences.rows, &channel.meta.key) {
            let id = existing.id.clone();
            if existing.enabled {
                remove_row(
                    &mut self.preferences.rows,
                    &mut self.preferences.preferred_initial_row,
                    &id,
                );
            } else if let Some(row) = self.preferences.rows.iter_mut().find(|r| r.id == id) {
                row.enabled = true;
            }
        } else {
            let id = next_row_id(&self.preferences.rows, "channel");
            let title = channel.meta.display_name.clone();
            self.preferences.rows.push(RowDefinition {
                id,
                title,
                enabled: true,
                source: RowSource::AppChannel(channel.meta.key.clone()),
            });
        }
        self.apply_settings(window, cx);
    }

    fn save_tmdb_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.home_rows.tmdb_draft.take() else {
            return;
        };
        let clean_spec = draft.spec.sanitized();
        let title = draft
            .custom_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| clean_spec.suggested_title());

        let saved_id = if let Some(existing_id) = draft.editing_row_id {
            if let Some(row) = self
                .preferences
                .rows
                .iter_mut()
                .find(|r| r.id == existing_id)
            {
                row.title = title;
                row.source = RowSource::Tmdb(clean_spec.clone());
            }
            self.catalog.invalidate_row(&existing_id);
            #[cfg(target_os = "linux")]
            self.catalog.set_demo_row(
                existing_id.clone(),
                crate::demo::entries_for_tmdb_spec(&clean_spec),
            );
            existing_id
        } else {
            let id = next_row_id(&self.preferences.rows, "tmdb");
            self.preferences.rows.push(RowDefinition {
                id: id.clone(),
                title,
                enabled: true,
                source: RowSource::Tmdb(clean_spec.clone()),
            });
            #[cfg(target_os = "linux")]
            self.catalog
                .set_demo_row(id.clone(), crate::demo::entries_for_tmdb_spec(&clean_spec));
            id
        };

        self.home_rows.focus = HomeRowsFocus::ActiveRow(saved_id);
        self.home_rows.tmdb_picker = None;
        self.apply_settings(window, cx);
        // Pop TmdbRowEditor, and if opened from RowActions, pop RowActions too.
        self.navigation.back();
        if matches!(self.navigation.route(), Route::RowActions(_)) {
            self.navigation.back();
        }
        self.route_transition = Some(Instant::now());
        self.sync_home_rows_scroll(&self.provider_groups());
        cx.notify();
    }

    pub(crate) fn home_rows_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.navigation.route().clone() {
            Route::HomeRows => self.home_rows_main_key(key, window, cx),
            Route::RowActions(row_id) => self.row_actions_key(&row_id, key, window, cx),
            Route::RenameRow(_) => self.rename_row_key(key, window, cx),
            Route::ResetRowsConfirm => self.reset_confirm_key(key, window, cx),
            Route::ProviderChannels(pkg) => self.provider_channels_key(&pkg, key, window, cx),
            Route::TmdbRowEditor(_) => self.tmdb_editor_key(key, window, cx),
            _ => {}
        }
    }

    fn home_rows_main_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let groups = self.provider_groups();
        let targets = self.home_rows_targets(&groups);
        let index = targets
            .iter()
            .position(|(f, _)| *f == self.home_rows.focus)
            .unwrap_or(0);
        match key {
            "up" => {
                if let Some((next, _)) = targets.get(index.saturating_sub(1)) {
                    self.home_rows.focus = next.clone();
                    self.sync_home_rows_scroll(&groups);
                }
            }
            "down" => {
                if let Some((next, _)) =
                    targets.get((index + 1).min(targets.len().saturating_sub(1)))
                {
                    self.home_rows.focus = next.clone();
                    self.sync_home_rows_scroll(&groups);
                }
            }
            "left" | "right" => {
                if let HomeRowsFocus::ActiveRow(row_id) = &self.home_rows.focus.clone() {
                    self.preferences.reorder(row_id, key == "right");
                    self.apply_settings(window, cx);
                    self.sync_home_rows_scroll(&groups);
                }
            }
            "escape" => {
                self.navigation.back();
                self.route_transition = Some(Instant::now());
                self.settings_select = settings::Control::Rows;
                if self.navigation.route() == &Route::Home {
                    self.maybe_match_focused_media(window, cx);
                }
            }
            "enter" => match self.home_rows.focus.clone() {
                HomeRowsFocus::ActiveRow(row_id) => self.open_row_actions(row_id, cx),
                HomeRowsFocus::AddWatchlist => {
                    if let Some(existing) = self
                        .preferences
                        .rows
                        .iter()
                        .find(|r| matches!(r.source, RowSource::System(SystemRow::Watchlist)))
                        .map(|r| r.id.clone())
                    {
                        self.open_row_actions(existing, cx);
                    } else {
                        ensure_watchlist_row_above_continue_watching(&mut self.preferences.rows);
                        if let Some(inserted) = self
                            .preferences
                            .rows
                            .iter()
                            .find(|r| matches!(r.source, RowSource::System(SystemRow::Watchlist)))
                            .map(|r| r.id.clone())
                        {
                            self.home_rows.focus = HomeRowsFocus::ActiveRow(inserted);
                        }
                        self.apply_settings(window, cx);
                        self.sync_home_rows_scroll(&self.provider_groups());
                    }
                }
                HomeRowsFocus::AddWatchNext => {
                    if let Some(existing) = self
                        .preferences
                        .rows
                        .iter()
                        .find(|r| matches!(r.source, RowSource::System(SystemRow::WatchNext)))
                        .map(|r| r.id.clone())
                    {
                        self.open_row_actions(existing, cx);
                    } else {
                        let id = next_row_id(&self.preferences.rows, "watch-next");
                        self.preferences.rows.push(RowDefinition {
                            id: id.clone(),
                            title: "Continue Watching".into(),
                            enabled: true,
                            source: RowSource::System(SystemRow::WatchNext),
                        });
                        self.home_rows.focus = HomeRowsFocus::ActiveRow(id);
                        self.apply_settings(window, cx);
                        self.sync_home_rows_scroll(&self.provider_groups());
                    }
                }
                HomeRowsFocus::AddFavorites => {
                    if let Some(existing) = self
                        .preferences
                        .rows
                        .iter()
                        .find(|r| matches!(r.source, RowSource::System(SystemRow::Favorites)))
                        .map(|r| r.id.clone())
                    {
                        self.open_row_actions(existing, cx);
                    } else {
                        self.preferences.rows.insert(
                            0,
                            RowDefinition {
                                id: "favorites".into(),
                                title: "Favorites".into(),
                                enabled: true,
                                source: RowSource::System(SystemRow::Favorites),
                            },
                        );
                        self.home_rows.focus = HomeRowsFocus::ActiveRow("favorites".into());
                        self.apply_settings(window, cx);
                        self.sync_home_rows_scroll(&self.provider_groups());
                    }
                }
                HomeRowsFocus::AddTmdb => self.open_tmdb_editor(None, cx),
                HomeRowsFocus::Provider(pkg) => self.open_provider_channels(pkg, cx),
                HomeRowsFocus::RestoreHidden => {
                    if !self.preferences.hidden_listings.is_empty() {
                        self.preferences.restore_hidden_listings();
                        self.apply_settings(window, cx);
                    }
                }
                HomeRowsFocus::ResetDefaults => {
                    self.home_rows.reset_selected = 0;
                    self.navigation.open(Route::ResetRowsConfirm);
                    self.route_transition = Some(Instant::now());
                }
            },
            _ => return,
        }
        cx.notify();
    }

    fn row_actions_key(
        &mut self,
        row_id: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let actions = self.row_actions_for(row_id);
        if actions.is_empty() {
            self.navigation.back();
            cx.notify();
            return;
        }
        let selected = self
            .home_rows
            .row_action_selected
            .min(actions.len().saturating_sub(1));
        match key {
            "up" => self.home_rows.row_action_selected = selected.saturating_sub(1),
            "down" => self.home_rows.row_action_selected = (selected + 1).min(actions.len() - 1),
            "escape" => {
                self.navigation.back();
                self.route_transition = Some(Instant::now());
                self.home_rows.focus = HomeRowsFocus::ActiveRow(row_id.to_owned());
            }
            "enter" => match actions[selected] {
                RowAction::MoveUp => {
                    self.preferences.reorder(row_id, false);
                    self.apply_settings(window, cx);
                }
                RowAction::MoveDown => {
                    self.preferences.reorder(row_id, true);
                    self.apply_settings(window, cx);
                }
                RowAction::ToggleVisible => {
                    if let Some(row) = self.preferences.rows.iter_mut().find(|r| r.id == row_id)
                        && !matches!(row.source, RowSource::System(SystemRow::Favorites))
                    {
                        row.enabled = !row.enabled;
                    }
                    self.apply_settings(window, cx);
                }
                RowAction::Rename => self.open_rename_row(row_id.to_owned(), window, cx),
                RowAction::ConfigureTmdb => self.open_tmdb_editor(Some(row_id.to_owned()), cx),
                RowAction::SetStartingRow => {
                    self.preferences.preferred_initial_row = Some(row_id.to_owned());
                    self.apply_settings(window, cx);
                }
                RowAction::Remove => {
                    let old_idx = self
                        .preferences
                        .rows
                        .iter()
                        .position(|r| r.id == row_id)
                        .unwrap_or(0);
                    if remove_row(
                        &mut self.preferences.rows,
                        &mut self.preferences.preferred_initial_row,
                        row_id,
                    ) {
                        self.catalog.remove_row(row_id);
                        self.apply_settings(window, cx);
                        self.navigation.back();
                        self.route_transition = Some(Instant::now());
                        let next_focus = self
                            .preferences
                            .rows
                            .get(old_idx.min(self.preferences.rows.len().saturating_sub(1)))
                            .map_or(HomeRowsFocus::AddTmdb, |r| {
                                HomeRowsFocus::ActiveRow(r.id.clone())
                            });
                        self.home_rows.focus = next_focus;
                        self.sync_home_rows_scroll(&self.provider_groups());
                    }
                }
            },
            _ => return,
        }
        let updated_len = self.row_actions_for(row_id).len();
        if updated_len > 0 {
            self.home_rows.row_action_selected =
                self.home_rows.row_action_selected.min(updated_len - 1);
        }
        cx.notify();
    }

    fn rename_row_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            "up" => {
                if self.home_rows.rename_focus != RenameFocus::Input {
                    self.home_rows.rename_focus = RenameFocus::Input;
                    self.row_name_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                }
            }
            "down" => {
                if self.home_rows.rename_focus == RenameFocus::Input {
                    self.home_rows.rename_focus = RenameFocus::Save;
                    self.keyboard_focus.focus(window, cx);
                }
            }
            "left" => {
                if self.home_rows.rename_focus == RenameFocus::Cancel {
                    self.home_rows.rename_focus = RenameFocus::Save;
                }
            }
            "right" => {
                if self.home_rows.rename_focus == RenameFocus::Save {
                    self.home_rows.rename_focus = RenameFocus::Cancel;
                }
            }
            "escape" => {
                self.keyboard_focus.focus(window, cx);
                self.navigation.back();
                self.route_transition = Some(Instant::now());
            }
            "enter" => match self.home_rows.rename_focus {
                RenameFocus::Input | RenameFocus::Save => self.commit_row_rename(window, cx),
                RenameFocus::Cancel => {
                    self.keyboard_focus.focus(window, cx);
                    self.navigation.back();
                    self.route_transition = Some(Instant::now());
                }
            },
            _ => return,
        }
        cx.notify();
    }

    fn reset_confirm_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            "up" | "left" => self.home_rows.reset_selected = 0,
            "down" | "right" => self.home_rows.reset_selected = 1,
            "escape" => {
                self.navigation.back();
                self.route_transition = Some(Instant::now());
            }
            "enter" => {
                if self.home_rows.reset_selected == 1 {
                    reset_rows_to_default(
                        &mut self.preferences.rows,
                        &mut self.preferences.preferred_initial_row,
                    );
                    #[cfg(target_os = "android")]
                    self.catalog.invalidate_rows();
                    #[cfg(target_os = "linux")]
                    crate::demo::sync_demo_tmdb_rows(self);
                    self.home_rows.focus = self
                        .preferences
                        .rows
                        .first()
                        .map_or(HomeRowsFocus::AddTmdb, |r| {
                            HomeRowsFocus::ActiveRow(r.id.clone())
                        });
                    self.apply_settings(window, cx);
                    self.navigation.back();
                    self.route_transition = Some(Instant::now());
                    self.sync_home_rows_scroll(&self.provider_groups());
                } else {
                    self.navigation.back();
                    self.route_transition = Some(Instant::now());
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn provider_channels_key(
        &mut self,
        package_name: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let groups = self.provider_groups();
        let channels = groups
            .into_iter()
            .find(|g| g.package_name == package_name)
            .map(|g| g.channels)
            .unwrap_or_default();
        if channels.is_empty() {
            if key == "escape" {
                self.navigation.back();
                self.route_transition = Some(Instant::now());
                self.home_rows.focus = HomeRowsFocus::Provider(package_name.to_owned());
                cx.notify();
            }
            return;
        }
        let selected = self
            .home_rows
            .provider_selected
            .min(channels.len().saturating_sub(1));
        match key {
            "up" => {
                self.home_rows.provider_selected = selected.saturating_sub(1);
                self.home_rows
                    .provider_scroll
                    .scroll_to_item(self.home_rows.provider_selected + 1);
            }
            "down" => {
                self.home_rows.provider_selected = (selected + 1).min(channels.len() - 1);
                self.home_rows
                    .provider_scroll
                    .scroll_to_item(self.home_rows.provider_selected + 1);
            }
            "escape" => {
                self.navigation.back();
                self.route_transition = Some(Instant::now());
                self.home_rows.focus = HomeRowsFocus::Provider(package_name.to_owned());
                self.sync_home_rows_scroll(&self.provider_groups());
            }
            "enter" => {
                self.toggle_discovered_channel(&channels[selected], window, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    fn tmdb_editor_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = self.home_rows.tmdb_picker {
            self.tmdb_picker_key(picker, key);
            cx.notify();
            return;
        }
        let Some(draft) = self.home_rows.tmdb_draft.as_ref() else {
            return;
        };
        if draft.editing_name {
            match key {
                "down" | "escape" => self.commit_tmdb_name_edit(window, cx),
                _ => {}
            }
            return;
        }
        let fields = Self::tmdb_fields_for(draft);
        let selected = self
            .home_rows
            .tmdb_selected
            .min(fields.len().saturating_sub(1));
        let current_field = fields[selected];
        match key {
            "up" => {
                self.home_rows.tmdb_selected = selected.saturating_sub(1);
                self.home_rows
                    .tmdb_scroll
                    .scroll_to_item(self.home_rows.tmdb_selected + 1);
            }
            "down" => {
                self.home_rows.tmdb_selected = (selected + 1).min(fields.len() - 1);
                self.home_rows
                    .tmdb_scroll
                    .scroll_to_item(self.home_rows.tmdb_selected + 1);
            }
            "left" | "right" => {
                let forward = key == "right";
                self.cycle_tmdb_field(current_field, forward);
                if let Some(draft) = self.home_rows.tmdb_draft.as_ref() {
                    let updated = Self::tmdb_fields_for(draft);
                    let next_idx = updated
                        .iter()
                        .position(|f| *f == current_field)
                        .unwrap_or(selected.min(updated.len().saturating_sub(1)));
                    self.home_rows.tmdb_selected = next_idx;
                }
            }
            "escape" => {
                self.home_rows.tmdb_draft = None;
                self.home_rows.tmdb_picker = None;
                self.navigation.back();
                self.route_transition = Some(Instant::now());
            }
            "enter" => match current_field {
                TmdbField::Title => {
                    let current = self
                        .home_rows
                        .tmdb_draft
                        .as_ref()
                        .map(TmdbDraft::title)
                        .unwrap_or_default();
                    if let Some(draft) = self.home_rows.tmdb_draft.as_mut() {
                        draft.editing_name = true;
                    }
                    self.row_name_input
                        .update(cx, |input, cx| input.set_value(&current, window, cx));
                    self.row_name_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                }
                TmdbField::Genres => {
                    self.home_rows.tmdb_picker = Some(TmdbPicker::Genres);
                    self.home_rows.tmdb_picker_selected = 0;
                    self.home_rows.tmdb_picker_scroll.scroll_to_item(0);
                }
                TmdbField::WatchProviders => {
                    self.home_rows.tmdb_picker = Some(TmdbPicker::WatchProviders);
                    self.home_rows.tmdb_picker_selected = 0;
                    self.home_rows.tmdb_picker_scroll.scroll_to_item(0);
                }
                TmdbField::Save => {
                    self.save_tmdb_draft(window, cx);
                    return;
                }
                TmdbField::Cancel => {
                    self.home_rows.tmdb_draft = None;
                    self.home_rows.tmdb_picker = None;
                    self.navigation.back();
                    self.route_transition = Some(Instant::now());
                }
                field => {
                    self.cycle_tmdb_field(field, true);
                }
            },
            _ => return,
        }
        cx.notify();
    }

    fn tmdb_picker_key(&mut self, picker: TmdbPicker, key: &str) {
        let Some(draft) = self.home_rows.tmdb_draft.as_mut() else {
            self.home_rows.tmdb_picker = None;
            return;
        };
        let options = match picker {
            TmdbPicker::Genres => tmdb_genres_for_media_type(draft.spec.media_type),
            TmdbPicker::WatchProviders => TMDB_WATCH_PROVIDERS,
        };
        // Items: [0..options.len()] = options, options.len() = "Clear all", options.len() + 1 = "Done"
        let total = options.len() + 2;
        let selected = self.home_rows.tmdb_picker_selected.min(total - 1);
        match key {
            "up" => {
                self.home_rows.tmdb_picker_selected = selected.saturating_sub(1);
                self.home_rows
                    .tmdb_picker_scroll
                    .scroll_to_item(self.home_rows.tmdb_picker_selected);
            }
            "down" => {
                self.home_rows.tmdb_picker_selected = (selected + 1).min(total - 1);
                self.home_rows
                    .tmdb_picker_scroll
                    .scroll_to_item(self.home_rows.tmdb_picker_selected);
            }
            "escape" => {
                self.home_rows.tmdb_picker = None;
            }
            "enter" => {
                if selected < options.len() {
                    let id = options[selected].id;
                    let list = match picker {
                        TmdbPicker::Genres => &mut draft.spec.genres,
                        TmdbPicker::WatchProviders => &mut draft.spec.watch_providers,
                    };
                    if let Some(pos) = list.iter().position(|existing| *existing == id) {
                        list.remove(pos);
                    } else {
                        list.push(id);
                    }
                } else if selected == options.len() {
                    match picker {
                        TmdbPicker::Genres => draft.spec.genres.clear(),
                        TmdbPicker::WatchProviders => draft.spec.watch_providers.clear(),
                    }
                } else {
                    self.home_rows.tmdb_picker = None;
                }
            }
            _ => {}
        }
    }

    fn cycle_tmdb_field(&mut self, field: TmdbField, forward: bool) {
        let Some(draft) = self.home_rows.tmdb_draft.as_mut() else {
            return;
        };
        match field {
            TmdbField::Preset => {
                draft.spec.preset = cycle_slice(PRESETS, &draft.spec.preset, forward);
                if !tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
                    draft.spec.region = None;
                }
            }
            TmdbField::MediaType => {
                draft.spec.media_type = cycle_slice(MEDIA_TYPES, &draft.spec.media_type, forward);
                draft.spec.retain_valid_genres();
                if !tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
                    draft.spec.region = None;
                }
            }
            TmdbField::SortOrder => {
                let sorts = tmdb_sort_orders_for_media_type(draft.spec.media_type);
                draft.spec.sort_order = cycle_slice(sorts, &draft.spec.sort_order, forward);
            }
            TmdbField::YearMin => {
                draft.spec.year_min = cycle_slice(YEAR_OPTIONS, &draft.spec.year_min, forward);
                if let (Some(min), Some(max)) = (draft.spec.year_min, draft.spec.year_max)
                    && min > max
                {
                    draft.spec.year_max = Some(min);
                }
            }
            TmdbField::YearMax => {
                draft.spec.year_max = cycle_slice(YEAR_OPTIONS, &draft.spec.year_max, forward);
                if let (Some(min), Some(max)) = (draft.spec.year_min, draft.spec.year_max)
                    && max < min
                {
                    draft.spec.year_min = Some(max);
                }
            }
            TmdbField::MinRating => {
                draft.spec.min_rating =
                    cycle_slice(RATING_OPTIONS, &draft.spec.min_rating, forward);
            }
            TmdbField::MinVotes => {
                draft.spec.min_votes = cycle_slice(VOTE_OPTIONS, &draft.spec.min_votes, forward);
            }
            TmdbField::Region => {
                let current = draft.spec.region.as_deref();
                let next = cycle_slice(REGION_OPTIONS, &current, forward);
                draft.spec.region = next.map(str::to_owned);
            }
            TmdbField::Limit => {
                draft.spec.limit = cycle_slice(LIMIT_OPTIONS, &draft.spec.limit, forward);
            }
            TmdbField::Title
            | TmdbField::Genres
            | TmdbField::WatchProviders
            | TmdbField::Save
            | TmdbField::Cancel => {}
        }
    }

    pub(crate) fn render_home_rows(
        &self,
        live_accent: [f32; 3],
        live_glow: [f32; 3],
        route_entrance: f32,
        _window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        let route = self.navigation.route();
        if !self.home_rows_open() {
            return None;
        }
        let accent = AmbientPalette::to_rgb_u32(live_accent);
        match route {
            Route::ProviderChannels(package_name) => Some(div().absolute().inset_0().child(
                self.render_provider_channels(package_name, accent, live_glow, route_entrance, cx),
            )),
            Route::TmdbRowEditor(_) => {
                Some(self.render_tmdb_editor(accent, live_glow, route_entrance, cx))
            }
            _ => {
                let base = self.render_home_rows_main(accent, live_glow, route_entrance, cx);
                let overlay = match route {
                    Route::RowActions(row_id) => {
                        Some(self.render_row_actions_modal(row_id, accent, route_entrance, cx))
                    }
                    Route::RenameRow(row_id) => {
                        Some(self.render_rename_modal(row_id, accent, route_entrance, cx))
                    }
                    Route::ResetRowsConfirm => {
                        Some(self.render_reset_confirm_modal(accent, route_entrance, cx))
                    }
                    _ => None,
                };
                Some(
                    div()
                        .absolute()
                        .inset_0()
                        .child(base)
                        .when_some(overlay, |root, modal| root.child(modal)),
                )
            }
        }
    }

    fn render_home_rows_main(
        &self,
        accent: u32,
        live_glow: [f32; 3],
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let groups = self.provider_groups();
        let watchlist_added = has_system_row(&self.preferences.rows, SystemRow::Watchlist);
        let watch_next_added = has_system_row(&self.preferences.rows, SystemRow::WatchNext);
        let favorites_added = has_system_row(&self.preferences.rows, SystemRow::Favorites);
        let hidden_count = self.preferences.hidden_listings.len();

        let panel = settings::panel_surface(live_glow, self.preferences.glow, route_entrance)
            .id("home-rows-panel")
            .overflow_y_scroll()
            .track_scroll(&self.home_rows.scroll)
            .flex()
            .flex_col()
            .gap(rems(0.55))
            .child(panel_header(
                "SETTINGS",
                "Home rows",
                Some("Select a row to configure, or press Left / Right to reorder."),
                accent,
            ))
            .child(section_heading("ACTIVE HOME ROWS"));

        let panel = if self.preferences.rows.is_empty() {
            panel.child(empty_notice("No active rows configured."))
        } else {
            panel.children(self.preferences.rows.iter().map(|row| {
                let focused = self.home_rows.focus == HomeRowsFocus::ActiveRow(row.id.clone());
                let is_starting = self
                    .preferences
                    .preferred_initial_row
                    .as_deref()
                    .is_some_and(|id| id == row.id);
                let live_count = self
                    .shelves
                    .iter()
                    .find(|s| s.id == row.id)
                    .map_or(0, |s| s.items.len());
                let is_empty_on_home = row.enabled && live_count == 0;
                let subtitle = row_attribution(row);
                let icon = match &row.source {
                    RowSource::AppChannel(key) => self
                        .app_artwork
                        .get(&key.package_name)
                        .map(|art| ImageSource::Image(art.image.clone())),
                    _ => None,
                };
                let mut badges = Vec::new();
                if is_starting {
                    badges.push(("Starting row", true));
                }
                if is_empty_on_home {
                    badges.push(("Empty on Home", false));
                }
                let row_id = row.id.clone();
                div().flex_none().max_w(rems(46.0)).child(modal_button(
                    format!("home-row:{}", row.id),
                    focused,
                    editor_row_card(
                        &row.title,
                        Some(&subtitle),
                        icon,
                        None,
                        &badges,
                        if row.enabled { "Visible" } else { "Hidden" },
                        row.enabled,
                        true,
                        focused,
                        accent,
                    ),
                    cx,
                    move |home, _, cx| {
                        home.open_row_actions(row_id.clone(), cx);
                    },
                ))
            }))
        };

        let panel = panel
            .child(section_heading("ADD ROWS"))
            .child(subsection_heading("BUILT-IN"))
            .when(!watchlist_added, |panel| {
                panel.child(div().flex_none().max_w(rems(46.0)).child(modal_button(
                    "add-row:watchlist",
                    self.home_rows.focus == HomeRowsFocus::AddWatchlist,
                    editor_row_card(
                        "Watchlist",
                        Some("Saved movies, shows & channel videos"),
                        None,
                        None,
                        &[],
                        "+ Add",
                        false,
                        false,
                        self.home_rows.focus == HomeRowsFocus::AddWatchlist,
                        accent,
                    ),
                    cx,
                    |home, window, cx| {
                        home.home_rows.focus = HomeRowsFocus::AddWatchlist;
                        home.home_rows_main_key("enter", window, cx);
                    },
                )))
            })
            .when(!watch_next_added, |panel| {
                panel.child(div().flex_none().max_w(rems(46.0)).child(modal_button(
                    "add-row:watch-next",
                    self.home_rows.focus == HomeRowsFocus::AddWatchNext,
                    editor_row_card(
                        "Continue Watching",
                        Some("Android TV Watch Next & resume queue"),
                        None,
                        None,
                        &[],
                        "+ Add",
                        false,
                        false,
                        self.home_rows.focus == HomeRowsFocus::AddWatchNext,
                        accent,
                    ),
                    cx,
                    |home, window, cx| {
                        home.home_rows.focus = HomeRowsFocus::AddWatchNext;
                        home.home_rows_main_key("enter", window, cx);
                    },
                )))
            })
            .when(!favorites_added, |panel| {
                panel.child(div().flex_none().max_w(rems(46.0)).child(modal_button(
                    "add-row:favorites",
                    self.home_rows.focus == HomeRowsFocus::AddFavorites,
                    editor_row_card(
                        "Favorites",
                        Some("Pinned Home apps shelf"),
                        None,
                        None,
                        &[],
                        "+ Add",
                        false,
                        false,
                        self.home_rows.focus == HomeRowsFocus::AddFavorites,
                        accent,
                    ),
                    cx,
                    |home, window, cx| {
                        home.home_rows.focus = HomeRowsFocus::AddFavorites;
                        home.home_rows_main_key("enter", window, cx);
                    },
                )))
            })
            .child(div().flex_none().max_w(rems(46.0)).child(modal_button(
                "add-row:tmdb",
                self.home_rows.focus == HomeRowsFocus::AddTmdb,
                editor_row_card(
                    "TMDB Discovery",
                    Some("Trending, Popular, Top Rated, Upcoming, or custom Discover filters"),
                    None,
                    None,
                    &[],
                    "+ Configure",
                    false,
                    true,
                    self.home_rows.focus == HomeRowsFocus::AddTmdb,
                    accent,
                ),
                cx,
                |home, _, cx| {
                    home.home_rows.focus = HomeRowsFocus::AddTmdb;
                    home.open_tmdb_editor(None, cx);
                },
            )))
            .child(subsection_heading("EXTERNAL APP PROVIDERS"));

        let empty_providers_msg = {
            #[cfg(target_os = "android")]
            if self.listings_permission_denied {
                "TV listings permission is off. Allow access in Settings → Sources."
            } else {
                "No external app channels discovered yet. Check Settings → Sources → Allow TV listings."
            }
            #[cfg(not(target_os = "android"))]
            "No external app channels discovered yet. Check Settings → Sources → Allow TV listings."
        };
        let panel = if groups.is_empty() {
            panel.child(empty_notice(empty_providers_msg))
        } else {
            panel.children(groups.iter().map(|group| {
                let focused =
                    self.home_rows.focus == HomeRowsFocus::Provider(group.package_name.clone());
                let active_count = group
                    .channels
                    .iter()
                    .filter(|ch| find_channel_row(&self.preferences.rows, &ch.meta.key).is_some())
                    .count();
                let channel_preview = group
                    .channels
                    .iter()
                    .take(3)
                    .map(|ch| ch.meta.display_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let subtitle = if active_count > 0 {
                    format!(
                        "{} channels ({} added) · {}",
                        group.channels.len(),
                        active_count,
                        channel_preview
                    )
                } else {
                    format!("{} channels · {}", group.channels.len(), channel_preview)
                };
                let icon = self
                    .app_artwork
                    .get(&group.package_name)
                    .map(|art| ImageSource::Image(art.image.clone()));
                let monogram = icon.is_none().then(|| monogram_for(&group.publisher));
                let pill = if active_count > 0 {
                    format!("{active_count} active")
                } else {
                    "Browse".into()
                };
                let pkg = group.package_name.clone();
                div().flex_none().max_w(rems(46.0)).child(modal_button(
                    format!("provider:{}", group.package_name),
                    focused,
                    editor_row_card(
                        &group.publisher,
                        Some(&subtitle),
                        icon,
                        monogram.as_deref(),
                        &[],
                        &pill,
                        active_count > 0,
                        true,
                        focused,
                        accent,
                    ),
                    cx,
                    move |home, _, cx| {
                        home.open_provider_channels(pkg.clone(), cx);
                    },
                ))
            }))
        };

        panel
            .child(subsection_heading("MAINTENANCE"))
            .child(div().flex_none().max_w(rems(46.0)).child(modal_button(
                "maintenance:restore-hidden",
                self.home_rows.focus == HomeRowsFocus::RestoreHidden,
                editor_row_card(
                    "Restore hidden Continue Watching",
                    Some(if hidden_count > 0 {
                        "Show entries removed from Continue Watching again"
                    } else {
                        "No hidden Continue Watching entries"
                    }),
                    None,
                    None,
                    &[],
                    if hidden_count > 0 { "Restore" } else { "None" },
                    hidden_count > 0,
                    false,
                    self.home_rows.focus == HomeRowsFocus::RestoreHidden,
                    accent,
                ),
                cx,
                |home, window, cx| {
                    home.home_rows.focus = HomeRowsFocus::RestoreHidden;
                    home.home_rows_main_key("enter", window, cx);
                },
            )))
            .child(div().flex_none().max_w(rems(46.0)).child(modal_button(
                "maintenance:reset-defaults",
                self.home_rows.focus == HomeRowsFocus::ResetDefaults,
                editor_row_card(
                    "Reset to default rows",
                    Some("Restore the default Home rows and starting row"),
                    None,
                    None,
                    &[],
                    "Reset",
                    false,
                    true,
                    self.home_rows.focus == HomeRowsFocus::ResetDefaults,
                    accent,
                ),
                cx,
                |home, window, cx| {
                    home.home_rows.focus = HomeRowsFocus::ResetDefaults;
                    home.home_rows_main_key("enter", window, cx);
                },
            )))
    }

    fn render_row_actions_modal(
        &self,
        row_id: &str,
        accent: u32,
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let actions = self.row_actions_for(row_id);
        let selected = self
            .home_rows
            .row_action_selected
            .min(actions.len().saturating_sub(1));
        let row = self.preferences.rows.iter().find(|r| r.id == row_id);
        let title = row.map_or("Row options", |r| r.title.as_str());
        let subtitle = row.map(row_attribution).unwrap_or_default();
        let is_visible = row.is_some_and(|r| r.enabled);
        let is_starting = self
            .preferences
            .preferred_initial_row
            .as_deref()
            .is_some_and(|id| id == row_id);

        settings::modal_scrim(route_entrance).child(
            settings::modal_dialog_frame(28.0, route_entrance)
                .child(
                    div()
                        .pb(rems(0.25))
                        .flex()
                        .flex_col()
                        .gap(rems(0.15))
                        .child(
                            div()
                                .text_size(rems(0.7))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child("ROW OPTIONS"),
                        )
                        .child(settings::panel_heading(title))
                        .child(
                            div()
                                .text_size(rems(0.78))
                                .text_color(rgb(0x9ca6b6))
                                .child(subtitle),
                        ),
                )
                .children(actions.into_iter().enumerate().map(|(index, action)| {
                    let focused = index == selected;
                    let (label, hint) = match action {
                        RowAction::MoveUp => ("Move up", None),
                        RowAction::MoveDown => ("Move down", None),
                        RowAction::ToggleVisible => (
                            if is_visible {
                                "Hide from Home"
                            } else {
                                "Show on Home"
                            },
                            None,
                        ),
                        RowAction::Rename => ("Rename row", None),
                        RowAction::ConfigureTmdb => ("Configure TMDB filters", None),
                        RowAction::SetStartingRow => (
                            if is_starting {
                                "Starting row (active)"
                            } else {
                                "Set as starting row"
                            },
                            Some("Focused first when opening Home"),
                        ),
                        RowAction::Remove => ("Remove row", None),
                    };
                    let row_id = row_id.to_owned();
                    modal_button(
                        format!("row-action:{row_id}:{index}"),
                        focused,
                        settings::dialog_action_row(label, focused, hint),
                        cx,
                        move |home, window, cx| {
                            home.home_rows.row_action_selected = index;
                            home.row_actions_key(&row_id, "enter", window, cx);
                        },
                    )
                })),
        )
    }

    fn render_rename_modal(
        &self,
        row_id: &str,
        accent: u32,
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let current = self
            .preferences
            .rows
            .iter()
            .find(|r| r.id == row_id)
            .map_or("Row", |r| r.title.as_str());
        settings::modal_scrim(route_entrance).child(
            settings::modal_dialog_frame(28.0, route_entrance)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(rems(0.15))
                        .child(
                            div()
                                .text_size(rems(0.7))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child("RENAME ROW"),
                        )
                        .child(settings::panel_heading(current)),
                )
                .child(Input::new(&self.row_name_input))
                .child(
                    div()
                        .flex()
                        .gap(rems(0.75))
                        .child(modal_button(
                            "rename:save",
                            self.home_rows.rename_focus == RenameFocus::Save,
                            pill_button(
                                "Save",
                                self.home_rows.rename_focus == RenameFocus::Save,
                                true,
                            ),
                            cx,
                            |home, window, cx| {
                                home.commit_row_rename(window, cx);
                            },
                        ))
                        .child(modal_button(
                            "rename:cancel",
                            self.home_rows.rename_focus == RenameFocus::Cancel,
                            pill_button(
                                "Cancel",
                                self.home_rows.rename_focus == RenameFocus::Cancel,
                                false,
                            ),
                            cx,
                            |home, window, cx| {
                                home.keyboard_focus.focus(window, cx);
                                home.navigation.back();
                                cx.notify();
                            },
                        )),
                ),
        )
    }

    fn render_reset_confirm_modal(
        &self,
        accent: u32,
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let selected = self.home_rows.reset_selected.min(1);
        settings::modal_scrim(route_entrance).child(
            settings::modal_dialog_frame(28.0, route_entrance)
                .child(
                    div()
                        .pb(rems(0.25))
                        .flex()
                        .flex_col()
                        .gap(rems(0.25))
                        .child(
                            div()
                                .text_size(rems(0.7))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child("RESET HOME ROWS"),
                        )
                        .child(settings::panel_heading("Reset to default rows?"))
                        .child(
                            div()
                                .text_size(rems(0.84))
                                .text_color(rgb(0xb8c2d2))
                                .child("Custom rows, order, and names will be replaced with the default layout. Favorites stay pinned."),
                        ),
                )
                .child(modal_button(
                    "reset-confirm:cancel",
                    selected == 0,
                    settings::dialog_action_row("Cancel", selected == 0, Some("Keep your current rows")),
                    cx,
                    |home, window, cx| {
                        home.home_rows.reset_selected = 0;
                        home.reset_confirm_key("enter", window, cx);
                    },
                ))
                .child(modal_button(
                    "reset-confirm:confirm",
                    selected == 1,
                    settings::dialog_action_row(
                        "Reset Home rows",
                        selected == 1,
                        Some("Restore default Continue Watching, Favorites, and Discovery rows"),
                    ),
                    cx,
                    |home, window, cx| {
                        home.home_rows.reset_selected = 1;
                        home.reset_confirm_key("enter", window, cx);
                    },
                )),
        )
    }

    fn render_provider_channels(
        &self,
        package_name: &str,
        accent: u32,
        live_glow: [f32; 3],
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let group = self
            .provider_groups()
            .into_iter()
            .find(|g| g.package_name == package_name);
        let publisher = group
            .as_ref()
            .map(|g| g.publisher.clone())
            .or_else(|| self.launcher.app(package_name).map(|a| a.label.clone()))
            .unwrap_or_else(|| publisher_label(package_name));
        let channels = group.map(|g| g.channels).unwrap_or_default();
        let selected = self
            .home_rows
            .provider_selected
            .min(channels.len().saturating_sub(1));
        let icon = self
            .app_artwork
            .get(package_name)
            .map(|art| ImageSource::Image(art.image.clone()));

        let panel = settings::panel_surface(live_glow, self.preferences.glow, route_entrance)
            .id("provider-channels-panel")
            .overflow_y_scroll()
            .track_scroll(&self.home_rows.provider_scroll)
            .flex()
            .flex_col()
            .gap(rems(0.6))
            .child(
                div()
                    .flex_none()
                    .pb(rems(0.65))
                    .mb(rems(0.25))
                    .border_b_1()
                    .border_color(rgba(0xffffff12))
                    .flex()
                    .items_center()
                    .gap(rems(0.9))
                    .when_some(icon, |header, src| {
                        header.child(img(src).size(rems(2.75)).rounded(rems(0.5)).flex_none())
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.15))
                            .child(
                                div()
                                    .text_size(rems(0.72))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(accent))
                                    .child("EXTERNAL APP PROVIDER"),
                            )
                            .child(settings::panel_heading(&publisher))
                            .child(
                                div()
                                    .text_size(rems(0.8))
                                    .text_color(rgb(0x98a3b4))
                                    .child("Select a channel to add or remove it from Home."),
                            ),
                    ),
            );

        if channels.is_empty() {
            panel.child(empty_notice(
                "No browsable channels available for this app.",
            ))
        } else {
            panel.children(channels.into_iter().enumerate().map(|(index, channel)| {
                let focused = index == selected;
                let existing = find_channel_row(&self.preferences.rows, &channel.meta.key);
                let (pill, active) = match existing {
                    Some(row) if row.enabled => ("Added", true),
                    Some(_) => ("Hidden · Enable", false),
                    None => ("+ Add", false),
                };
                let preview = if channel.preview_titles.is_empty() {
                    "No items currently published".to_owned()
                } else {
                    format!(
                        "{} items · {}",
                        channel.item_count,
                        channel.preview_titles.join(" · ")
                    )
                };
                div().flex_none().max_w(rems(46.0)).child(modal_button(
                    format!("provider-ch:{package_name}:{index}"),
                    focused,
                    editor_row_card(
                        &channel.meta.display_name,
                        Some(&preview),
                        None,
                        None,
                        &[],
                        pill,
                        active,
                        false,
                        focused,
                        accent,
                    ),
                    cx,
                    move |home, window, cx| {
                        home.home_rows.provider_selected = index;
                        home.provider_channels_key(&channel.meta.package_name, "enter", window, cx);
                    },
                ))
            }))
        }
    }

    fn render_tmdb_editor(
        &self,
        accent: u32,
        live_glow: [f32; 3],
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let Some(draft) = self.home_rows.tmdb_draft.as_ref() else {
            return div();
        };
        let fields = Self::tmdb_fields_for(draft);
        let selected = self
            .home_rows
            .tmdb_selected
            .min(fields.len().saturating_sub(1));
        let heading = if draft.editing_row_id.is_some() {
            "Edit TMDB row"
        } else {
            "New TMDB row"
        };

        let panel = settings::panel_surface(live_glow, self.preferences.glow, route_entrance)
            .id("tmdb-editor-panel")
            .overflow_y_scroll()
            .track_scroll(&self.home_rows.tmdb_scroll)
            .flex()
            .flex_col()
            .gap(rems(0.55))
            .child(panel_header(
                "TMDB DISCOVERY",
                heading,
                Some("Left / Right adjusts options. Enter edits lists or saves."),
                accent,
            ))
            .children(fields.into_iter().enumerate().map(|(index, field)| {
                let focused = index == selected && self.home_rows.tmdb_picker.is_none();
                if field == TmdbField::Title && draft.editing_name {
                    return div()
                        .flex_none()
                        .max_w(rems(46.0))
                        .flex()
                        .flex_col()
                        .gap(rems(0.35))
                        .child(
                            div()
                                .text_size(rems(0.75))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child("ROW TITLE (PRESS ENTER TO APPLY)"),
                        )
                        .child(Input::new(&self.row_name_input))
                        .into_any_element();
                }
                let (title, subtitle, pill, active, chevron) =
                    tmdb_field_presentation(draft, field);
                div()
                    .flex_none()
                    .max_w(rems(46.0))
                    .child(modal_button(
                        format!("tmdb-field:{index}"),
                        focused,
                        editor_row_card(
                            &title,
                            subtitle.as_deref(),
                            None,
                            None,
                            &[],
                            &pill,
                            active,
                            chevron,
                            focused,
                            accent,
                        ),
                        cx,
                        move |home, window, cx| {
                            home.home_rows.tmdb_selected = index;
                            home.tmdb_editor_key("enter", window, cx);
                        },
                    ))
                    .into_any_element()
            }));

        let picker_overlay = self
            .home_rows
            .tmdb_picker
            .map(|picker| self.render_tmdb_picker_modal(picker, draft, accent, route_entrance, cx));

        div()
            .absolute()
            .inset_0()
            .child(panel)
            .when_some(picker_overlay, |root, modal| root.child(modal))
    }

    fn render_tmdb_picker_modal(
        &self,
        picker: TmdbPicker,
        draft: &TmdbDraft,
        accent: u32,
        route_entrance: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let (title, options, chosen): (&str, &[screenroom_core::rows::TmdbOption], &[u32]) =
            match picker {
                TmdbPicker::Genres => (
                    "Select genres",
                    tmdb_genres_for_media_type(draft.spec.media_type),
                    &draft.spec.genres,
                ),
                TmdbPicker::WatchProviders => (
                    "Select streaming providers",
                    TMDB_WATCH_PROVIDERS,
                    &draft.spec.watch_providers,
                ),
            };
        let total = options.len() + 2;
        let selected = self.home_rows.tmdb_picker_selected.min(total - 1);

        settings::modal_scrim(route_entrance).child(
            settings::modal_dialog_frame(30.0, route_entrance)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(rems(0.15))
                        .child(
                            div()
                                .text_size(rems(0.7))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(accent))
                                .child("FILTER OPTIONS"),
                        )
                        .child(settings::panel_heading(title)),
                )
                .child(
                    div()
                        .id("tmdb-picker-list")
                        .max_h(rems(18.0))
                        .overflow_y_scroll()
                        .track_scroll(&self.home_rows.tmdb_picker_scroll)
                        .flex()
                        .flex_col()
                        .gap(rems(0.4))
                        .children(options.iter().enumerate().map(|(index, opt)| {
                            let focused = index == selected;
                            let checked = chosen.contains(&opt.id);
                            let label = if checked {
                                format!("✓  {}", opt.label)
                            } else {
                                opt.label.to_owned()
                            };
                            modal_button(
                                format!("tmdb-opt:{}", opt.id),
                                focused,
                                settings::dialog_action_row(&label, focused, None),
                                cx,
                                move |home, window, cx| {
                                    home.home_rows.tmdb_picker_selected = index;
                                    home.tmdb_editor_key("enter", window, cx);
                                },
                            )
                        }))
                        .child({
                            let idx = options.len();
                            let focused = idx == selected;
                            modal_button(
                                "tmdb-opt:clear",
                                focused,
                                settings::dialog_action_row("Clear all", focused, None),
                                cx,
                                move |home, window, cx| {
                                    home.home_rows.tmdb_picker_selected = idx;
                                    home.tmdb_editor_key("enter", window, cx);
                                },
                            )
                        })
                        .child({
                            let idx = options.len() + 1;
                            let focused = idx == selected;
                            modal_button(
                                "tmdb-opt:done",
                                focused,
                                settings::dialog_action_row("Done", focused, None),
                                cx,
                                move |home, window, cx| {
                                    home.home_rows.tmdb_picker_selected = idx;
                                    home.tmdb_editor_key("enter", window, cx);
                                },
                            )
                        }),
                ),
        )
    }
}

fn tmdb_field_presentation(
    draft: &TmdbDraft,
    field: TmdbField,
) -> (String, Option<String>, String, bool, bool) {
    match field {
        TmdbField::Title => (
            "Row title".into(),
            Some(if draft.custom_title.is_some() {
                "Custom title".into()
            } else {
                "Auto-generated from filters".into()
            }),
            draft.title(),
            draft.custom_title.is_some(),
            true,
        ),
        TmdbField::Preset => (
            "Feed preset".into(),
            Some("TMDB endpoint".into()),
            match draft.spec.preset {
                TmdbPreset::Trending => "Trending",
                TmdbPreset::Popular => "Popular",
                TmdbPreset::TopRated => "Top Rated",
                TmdbPreset::Upcoming => "Upcoming",
                TmdbPreset::Discover => "Discover",
            }
            .into(),
            true,
            false,
        ),
        TmdbField::MediaType => (
            "Media type".into(),
            Some("Movies, TV series, or mixed".into()),
            match draft.spec.media_type {
                TmdbMediaType::Movie => "Movies",
                TmdbMediaType::Tv => "TV",
                TmdbMediaType::Mixed => "Movies & TV",
            }
            .into(),
            true,
            false,
        ),
        TmdbField::SortOrder => (
            "Sort order".into(),
            None,
            match draft.spec.sort_order {
                TmdbSortOrder::PopularityDesc => "Popularity",
                TmdbSortOrder::VoteAverageDesc => "Rating",
                TmdbSortOrder::ReleaseDateDesc => "Release date",
                TmdbSortOrder::RevenueDesc => "Box office",
            }
            .into(),
            true,
            false,
        ),
        TmdbField::Genres => {
            let valid = tmdb_genres_for_media_type(draft.spec.media_type);
            let names: Vec<&str> = draft
                .spec
                .genres
                .iter()
                .filter_map(|id| valid.iter().find(|opt| opt.id == *id).map(|opt| opt.label))
                .collect();
            let pill = if names.is_empty() {
                "Any".into()
            } else if names.len() <= 2 {
                names.join(", ")
            } else {
                format!("{} selected", names.len())
            };
            ("Genres".into(), None, pill, !names.is_empty(), true)
        }
        TmdbField::YearMin => (
            "From year".into(),
            None,
            draft
                .spec
                .year_min
                .map_or_else(|| "Any".into(), |y| y.to_string()),
            draft.spec.year_min.is_some(),
            false,
        ),
        TmdbField::YearMax => (
            "To year".into(),
            None,
            draft
                .spec
                .year_max
                .map_or_else(|| "Any".into(), |y| y.to_string()),
            draft.spec.year_max.is_some(),
            false,
        ),
        TmdbField::MinRating => (
            "Minimum rating".into(),
            None,
            draft
                .spec
                .min_rating
                .map_or_else(|| "Any".into(), |r| format!("★ {r:.1}+")),
            draft.spec.min_rating.is_some(),
            false,
        ),
        TmdbField::MinVotes => (
            "Minimum votes".into(),
            None,
            draft
                .spec
                .min_votes
                .map_or_else(|| "Any".into(), |v| format!("{v}+")),
            draft.spec.min_votes.is_some(),
            false,
        ),
        TmdbField::WatchProviders => {
            let names: Vec<&str> = draft
                .spec
                .watch_providers
                .iter()
                .filter_map(|id| {
                    TMDB_WATCH_PROVIDERS
                        .iter()
                        .find(|opt| opt.id == *id)
                        .map(|opt| opt.label)
                })
                .collect();
            let pill = if names.is_empty() {
                "Any".into()
            } else if names.len() <= 2 {
                names.join(", ")
            } else {
                format!("{} selected", names.len())
            };
            (
                "Streaming providers".into(),
                None,
                pill,
                !names.is_empty(),
                true,
            )
        }
        TmdbField::Region => (
            "Region".into(),
            Some("Applies to release & availability filtering".into()),
            draft.spec.region.clone().unwrap_or_else(|| "Auto".into()),
            draft.spec.region.is_some(),
            false,
        ),
        TmdbField::Limit => (
            "Item limit".into(),
            None,
            format!("{} items", draft.spec.limit),
            true,
            false,
        ),
        TmdbField::Save => (
            if draft.editing_row_id.is_some() {
                "Save changes".into()
            } else {
                "Add row to Home".into()
            },
            None,
            "Save".into(),
            true,
            true,
        ),
        TmdbField::Cancel => ("Cancel".into(), None, "Back".into(), false, false),
    }
}

fn cycle_slice<T: PartialEq + Copy>(items: &[T], current: &T, forward: bool) -> T {
    let idx = items.iter().position(|item| item == current).unwrap_or(0);
    let next = if forward {
        (idx + 1) % items.len()
    } else if idx == 0 {
        items.len() - 1
    } else {
        idx - 1
    };
    items[next]
}

fn row_attribution(row: &RowDefinition) -> String {
    match &row.source {
        RowSource::System(SystemRow::Favorites) => "Built-in · Pinned Home apps".into(),
        RowSource::System(SystemRow::WatchNext) => "Built-in · Android Watch Next".into(),
        RowSource::System(SystemRow::Watchlist) => "Built-in · Saved movies, shows & videos".into(),
        RowSource::AppChannel(key) => format!(
            "{} · {}",
            publisher_label(&key.package_name),
            key.display_name.as_deref().unwrap_or("Channel")
        ),
        RowSource::Tmdb(spec) => spec.summary(),
    }
}

fn monogram_for(label: &str) -> String {
    label
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".into(), |c| c.to_ascii_uppercase().to_string())
}

fn panel_header(eyebrow: &str, title: &str, subtitle: Option<&str>, accent: u32) -> gpui::Div {
    div()
        .flex_none()
        .pb(rems(0.6))
        .mb(rems(0.25))
        .border_b_1()
        .border_color(rgba(0xffffff12))
        .flex()
        .flex_col()
        .gap(rems(0.2))
        .child(
            div()
                .text_size(rems(0.72))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(accent))
                .child(eyebrow.to_owned()),
        )
        .child(settings::panel_heading(title))
        .when_some(subtitle, |header, sub| {
            header.child(
                div()
                    .text_size(rems(0.8125))
                    .text_color(rgb(0x98a3b4))
                    .child(sub.to_owned()),
            )
        })
}

fn section_heading(title: &str) -> gpui::Div {
    div()
        .flex_none()
        .mt(rems(0.35))
        .pl(rems(0.2))
        .text_size(rems(0.74))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x96a2b5))
        .child(title.to_owned())
}

fn subsection_heading(title: &str) -> gpui::Div {
    div()
        .flex_none()
        .mt(rems(0.2))
        .pl(rems(0.2))
        .text_size(rems(0.68))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x7c889b))
        .child(title.to_owned())
}

fn empty_notice(text: &str) -> gpui::Div {
    div()
        .flex_none()
        .max_w(rems(46.0))
        .rounded(rems(0.625))
        .border_1()
        .border_color(rgba(0xffffff12))
        .bg(rgba(0x131922b8))
        .px(rems(1.05))
        .py(rems(0.85))
        .text_size(rems(0.84))
        .text_color(rgb(0x9ca6b6))
        .child(text.to_owned())
}

fn pill_button(label: &str, focused: bool, primary: bool) -> gpui::Div {
    div()
        .px(rems(1.1))
        .py(rems(0.5))
        .rounded_full()
        .border_1()
        .border_color(rgba(if focused { 0xffffffff } else { 0xffffff22 }))
        .bg(if focused {
            rgb(0xf4f2ee)
        } else if primary {
            rgba(0x263042ee)
        } else {
            rgba(0x141a24c4)
        })
        .text_size(rems(0.875))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if focused { 0x0a0d13 } else { 0xe6ebf4 }))
        .child(label.to_owned())
}

#[allow(clippy::too_many_arguments)]
fn editor_row_card(
    title: &str,
    subtitle: Option<&str>,
    icon: Option<ImageSource>,
    monogram: Option<&str>,
    badges: &[(&str, bool)],
    pill_label: &str,
    pill_active: bool,
    chevron: bool,
    focused: bool,
    accent: u32,
) -> gpui::Div {
    let shadow: Hsla = rgba(0x00000066).into();
    div()
        .relative()
        .flex()
        .items_center()
        .gap_3()
        .px(rems(1.05))
        .py(rems(0.75))
        .rounded(rems(0.625))
        .border_1()
        .border_color(rgba(if focused { 0xeef3fbdd } else { 0xffffff12 }))
        .bg(if focused {
            rgba(0x222b3ae8)
        } else {
            rgba(0x141a24c4)
        })
        .when(focused, |tile| {
            tile.shadow(vec![
                BoxShadow::new(px(0.0), px(5.0), shadow).blur_radius(px(10.0)),
            ])
        })
        .when_some(icon, |tile, src| {
            tile.child(img(src).size(rems(2.0)).rounded(rems(0.35)).flex_none())
        })
        .when_some(monogram, |tile, letter| {
            tile.child(
                div()
                    .size(rems(2.0))
                    .rounded(rems(0.35))
                    .bg(rgba(0xffffff14))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(rems(0.875))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xe6ebf4))
                    .child(letter.to_owned()),
            )
        })
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rems(0.15))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rems(0.45))
                        .child(
                            div()
                                .text_size(rems(0.95))
                                .line_height(rems(1.2))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if focused { 0xf8f6f2 } else { 0xe6ebf4 }))
                                .child(title.to_owned()),
                        )
                        .children(badges.iter().map(|&(label, is_accent)| {
                            div()
                                .px(rems(0.45))
                                .py(rems(0.1))
                                .rounded_full()
                                .bg(rgba(if is_accent { 0xffffff1c } else { 0xffffff10 }))
                                .text_size(rems(0.65))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if is_accent { accent } else { 0x9aa5b6 }))
                                .child(label.to_owned())
                        })),
                )
                .when_some(subtitle, |col, sub| {
                    col.child(
                        div()
                            .text_size(rems(0.75))
                            .line_height(rems(1.02))
                            .text_color(rgb(if focused { 0xbcc6d6 } else { 0x8f9aad }))
                            .child(sub.to_owned()),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(rems(0.35))
                .px(rems(0.65))
                .py(rems(0.22))
                .rounded_full()
                .border_1()
                .border_color(rgba(if pill_active { 0xffffff28 } else { 0xffffff14 }))
                .bg(if pill_active {
                    rgba(0xffffff1a)
                } else {
                    rgba(0x0b0f16aa)
                })
                .when(pill_active, |pill| {
                    pill.child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(accent)))
                })
                .child(
                    div()
                        .text_size(rems(0.75))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if pill_active { 0xf4f2ee } else { 0x9aa5b6 }))
                        .child(pill_label.to_owned()),
                ),
        )
        .when(chevron, |tile| {
            tile.child(
                div()
                    .text_size(rems(1.2))
                    .text_color(rgb(if focused { 0xf4f2ee } else { 0x7c889b }))
                    .child("›"),
            )
        })
        .when(focused, |tile| tile.child(focus_ring(0.625, 1.0)))
}
