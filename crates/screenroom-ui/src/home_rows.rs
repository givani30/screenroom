use gpui::{
    AnyElement, Context, Focusable, FontWeight, Window, div, linear_color_stop, linear_gradient,
    prelude::*, px, rems, rgb, rgba,
};
use gpui_kit::component::input::Input;
use screenroom_core::{
    color::AmbientPalette,
    providers::publisher_label,
    rows::{
        RowDefinition, RowSource, SystemRow, TMDB_WATCH_PROVIDERS, TmdbMediaType, TmdbPreset,
        TmdbRowSpec, TmdbSortOrder, ensure_watchlist_row_above_continue_watching, find_channel_row,
        has_system_row, next_row_id, remove_row, rename_row, reset_rows_to_default,
        tmdb_genres_for_media_type, tmdb_sort_orders_for_media_type, tmdb_supports_region,
    },
    settings::{
        RenameModalFocus, SettingsFocusZone, SettingsModal, SettingsSubView, SettingsTarget,
        TmdbDraft, TmdbEditorField, TmdbPickerKind,
    },
    tv_listings::{DiscoveredChannel, ProviderChannelGroup, group_discovered_channels},
};

use crate::{
    Home,
    modals::modal_button,
    settings,
    ten_foot::{
        SourceBadgeKind, accent_badge, app_artwork_badge, cycler_pill, editorial_heading,
        hairline_row, section_eyebrow, section_heading, source_icon_badge, status_pill,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAction {
    Reorder,
    ToggleVisible,
    Rename,
    ConfigureTmdb,
    SetStartingRow,
    Remove,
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
    pub(crate) fn provider_groups(&self) -> Vec<ProviderChannelGroup> {
        group_discovered_channels(
            &self.discovered_channels,
            self.listings.values(),
            |package| self.launcher.app(package).map(|app| app.label.as_str()),
        )
    }

    /// Returns `(target, child_index)` pairs matching the exact flat children
    /// rendered inside `#settings-right-pane` for Home Rows.
    pub(crate) fn home_rows_targets(&self) -> Vec<(SettingsTarget, usize)> {
        let groups = self.provider_groups();
        let mut targets = Vec::new();
        // 0: header, 1: ACTIVE HOME ROWS heading
        let mut idx = 2usize;
        if self.preferences.rows.is_empty() {
            idx += 1;
        } else {
            for row in &self.preferences.rows {
                targets.push((SettingsTarget::ActiveRow(row.id.clone()), idx));
                idx += 1;
            }
        }
        // ADD ROWS heading
        idx += 1;
        if !has_system_row(&self.preferences.rows, SystemRow::Watchlist) {
            targets.push((SettingsTarget::AddWatchlist, idx));
            idx += 1;
        }
        if !has_system_row(&self.preferences.rows, SystemRow::WatchNext) {
            targets.push((SettingsTarget::AddWatchNext, idx));
            idx += 1;
        }
        if !has_system_row(&self.preferences.rows, SystemRow::Favorites) {
            targets.push((SettingsTarget::AddFavorites, idx));
            idx += 1;
        }
        targets.push((SettingsTarget::AddTmdb, idx));
        idx += 1;

        // EXTERNAL APP PROVIDERS heading
        idx += 1;
        if groups.is_empty() {
            idx += 1;
        } else {
            for group in &groups {
                targets.push((SettingsTarget::Provider(group.package_name.clone()), idx));
                idx += 1;
            }
        }

        // MAINTENANCE heading
        idx += 1;
        targets.push((SettingsTarget::RestoreHiddenListings, idx));
        idx += 1;
        targets.push((SettingsTarget::RestoreHiddenMedia, idx));
        idx += 1;
        targets.push((SettingsTarget::ResetRows, idx));
        targets
    }

    pub(crate) fn provider_channels_targets(
        &self,
        package_name: &str,
    ) -> Vec<(SettingsTarget, usize)> {
        let groups = self.provider_groups();
        let channels_len = groups
            .into_iter()
            .find(|g| g.package_name == package_name)
            .map_or(0, |g| g.channels.len());
        // 0: header, then one child per channel
        (0..channels_len)
            .map(|i| (SettingsTarget::ProviderChannel(i), i + 1))
            .collect()
    }

    pub(crate) fn tmdb_editor_targets(&self) -> Vec<(SettingsTarget, usize)> {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = &self.settings.sub_view else {
            return Vec::new();
        };
        let fields = Self::tmdb_fields_for(draft);
        // 0: header, 1: live miniature shelf preview, then one child per field
        fields
            .into_iter()
            .enumerate()
            .map(|(i, field)| (SettingsTarget::TmdbField(field), i + 2))
            .collect()
    }

    fn tmdb_fields_for(draft: &TmdbDraft) -> Vec<TmdbEditorField> {
        let mut fields = vec![
            TmdbEditorField::Title,
            TmdbEditorField::Preset,
            TmdbEditorField::MediaType,
        ];
        if draft.spec.preset == TmdbPreset::Discover {
            fields.extend([
                TmdbEditorField::SortOrder,
                TmdbEditorField::Genres,
                TmdbEditorField::YearMin,
                TmdbEditorField::YearMax,
                TmdbEditorField::MinRating,
                TmdbEditorField::MinVotes,
                TmdbEditorField::WatchProviders,
            ]);
        }
        if tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
            fields.push(TmdbEditorField::Region);
        }
        fields.push(TmdbEditorField::Limit);
        fields.push(TmdbEditorField::Save);
        fields.push(TmdbEditorField::Cancel);
        fields
    }

    pub(crate) fn row_actions_for(&self, row_id: &str) -> Vec<RowAction> {
        let Some(row) = self.preferences.rows.iter().find(|r| r.id == row_id) else {
            return Vec::new();
        };
        let is_favorites = matches!(row.source, RowSource::System(SystemRow::Favorites));
        let mut actions = vec![RowAction::Reorder];
        if !is_favorites {
            actions.push(RowAction::ToggleVisible);
        }
        actions.push(RowAction::Rename);
        if matches!(row.source, RowSource::Tmdb(_)) {
            actions.push(RowAction::ConfigureTmdb);
        }
        actions.push(RowAction::SetStartingRow);
        if !is_favorites {
            actions.push(RowAction::Remove);
        }
        actions
    }

    pub(crate) fn open_row_options(&mut self, row_id: String, cx: &mut Context<Self>) {
        let target = SettingsTarget::ActiveRow(row_id.clone());
        self.settings.focus_zone = SettingsFocusZone::Right;
        self.settings.focus_target = target.clone();
        self.settings.remember_focus(target.clone());
        self.settings.modal = Some(SettingsModal::RowOptions {
            row_id,
            selected: 0,
            return_target: target,
        });
        self.route_transition = Some(std::time::Instant::now());
        cx.notify();
    }

    pub(crate) fn open_provider_channels(
        &mut self,
        package_name: String,
        return_target: SettingsTarget,
        cx: &mut Context<Self>,
    ) {
        self.settings.sub_view = Some(SettingsSubView::ProviderChannels {
            package_name,
            return_target,
        });
        self.settings.focus_zone = SettingsFocusZone::Right;
        self.settings.focus_target = SettingsTarget::ProviderChannel(0);
        self.settings_scroll_reset();
        self.trigger_settings_pane_enter(cx);
        cx.notify();
    }

    pub(crate) fn open_tmdb_editor(
        &mut self,
        row_id: Option<String>,
        return_target: SettingsTarget,
        cx: &mut Context<Self>,
    ) {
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
            }
        } else {
            TmdbDraft {
                editing_row_id: None,
                spec: TmdbRowSpec::default(),
                custom_title: None,
            }
        };
        self.settings.modal = None;
        self.settings.sub_view = Some(SettingsSubView::TmdbEditor {
            draft,
            return_target,
        });
        self.settings.focus_zone = SettingsFocusZone::Right;
        self.settings.focus_target = SettingsTarget::TmdbField(TmdbEditorField::Title);
        self.settings_scroll_reset();
        self.trigger_settings_pane_enter(cx);
        cx.notify();
    }

    pub(crate) fn home_rows_activate_target(
        &mut self,
        target: &SettingsTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target.clone() {
            SettingsTarget::ActiveRow(row_id) => {
                if self.settings.row_reorder.is_some() {
                    if let Some(id) = self.settings.commit_row_reorder() {
                        let title = self
                            .preferences
                            .rows
                            .iter()
                            .find(|r| r.id == id)
                            .map(|r| r.title.clone())
                            .unwrap_or_else(|| "row".into());
                        self.apply_settings(window, cx);
                        self.show_settings_toast(format!("Saved position for \"{title}\""), cx);
                    }
                } else {
                    self.open_row_options(row_id, cx);
                }
            }
            SettingsTarget::AddWatchlist => {
                if !has_system_row(&self.preferences.rows, SystemRow::Watchlist) {
                    ensure_watchlist_row_above_continue_watching(&mut self.preferences.rows);
                    if let Some(inserted) = self
                        .preferences
                        .rows
                        .iter()
                        .find(|r| matches!(r.source, RowSource::System(SystemRow::Watchlist)))
                        .map(|r| r.id.clone())
                    {
                        let next = SettingsTarget::ActiveRow(inserted);
                        self.settings.focus_target = next.clone();
                        self.settings.remember_focus(next);
                    }
                    self.apply_settings(window, cx);
                    self.show_settings_toast("Added Watchlist to Home", cx);
                }
            }
            SettingsTarget::AddWatchNext => {
                if !has_system_row(&self.preferences.rows, SystemRow::WatchNext) {
                    let id = next_row_id(&self.preferences.rows, "watch-next");
                    self.preferences.rows.push(RowDefinition {
                        id: id.clone(),
                        title: "Continue Watching".into(),
                        enabled: true,
                        source: RowSource::System(SystemRow::WatchNext),
                    });
                    let next = SettingsTarget::ActiveRow(id);
                    self.settings.focus_target = next.clone();
                    self.settings.remember_focus(next);
                    self.apply_settings(window, cx);
                    self.show_settings_toast("Added Continue Watching", cx);
                }
            }
            SettingsTarget::AddFavorites => {
                if !has_system_row(&self.preferences.rows, SystemRow::Favorites) {
                    self.preferences.rows.insert(
                        0,
                        RowDefinition {
                            id: "favorites".into(),
                            title: "Favorites".into(),
                            enabled: true,
                            source: RowSource::System(SystemRow::Favorites),
                        },
                    );
                    let next = SettingsTarget::ActiveRow("favorites".into());
                    self.settings.focus_target = next.clone();
                    self.settings.remember_focus(next);
                    self.apply_settings(window, cx);
                    self.show_settings_toast("Added Favorites", cx);
                }
            }
            SettingsTarget::AddTmdb => {
                self.open_tmdb_editor(None, SettingsTarget::AddTmdb, cx);
            }
            SettingsTarget::Provider(pkg) => {
                self.open_provider_channels(pkg.clone(), SettingsTarget::Provider(pkg), cx);
            }
            SettingsTarget::RestoreHiddenListings => {
                let count = self.preferences.hidden_listings.len();
                if count > 0 {
                    self.preferences.restore_hidden_listings();
                    self.apply_settings(window, cx);
                    self.show_settings_toast(
                        format!("Restored {count} Continue Watching entries"),
                        cx,
                    );
                }
            }
            SettingsTarget::RestoreHiddenMedia => {
                let count = self.preferences.restore_hidden_media();
                if count > 0 {
                    self.apply_settings(window, cx);
                    self.show_settings_toast(format!("Restored {count} recommendations"), cx);
                }
            }
            SettingsTarget::ResetRows => {
                self.settings.modal = Some(SettingsModal::ResetConfirm {
                    selected: 0,
                    return_target: SettingsTarget::ResetRows,
                });
                self.route_transition = Some(std::time::Instant::now());
            }
            SettingsTarget::ProviderChannel(index) => {
                if let Some(SettingsSubView::ProviderChannels { package_name, .. }) =
                    self.settings.sub_view.clone()
                {
                    let channels = self
                        .provider_groups()
                        .into_iter()
                        .find(|g| g.package_name == package_name)
                        .map(|g| g.channels)
                        .unwrap_or_default();
                    if let Some(channel) = channels.get(index) {
                        let added = self.toggle_discovered_channel(channel, window, cx);
                        let name = &channel.meta.display_name;
                        self.show_settings_toast(
                            if added {
                                format!("Added \"{name}\" to Home")
                            } else {
                                format!("Removed \"{name}\"")
                            },
                            cx,
                        );
                    }
                }
            }
            SettingsTarget::TmdbField(field) => match field {
                TmdbEditorField::Title => {
                    let current = match &self.settings.sub_view {
                        Some(SettingsSubView::TmdbEditor { draft, .. }) => draft.title(),
                        _ => String::new(),
                    };
                    self.row_name_input
                        .update(cx, |input, cx| input.set_value(&current, window, cx));
                    self.settings.modal = Some(SettingsModal::TmdbTitle {
                        focus: RenameModalFocus::Input,
                        return_target: SettingsTarget::TmdbField(TmdbEditorField::Title),
                    });
                    self.row_name_input
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                }
                TmdbEditorField::Genres => {
                    self.settings.modal = Some(SettingsModal::TmdbPicker {
                        kind: TmdbPickerKind::Genres,
                        selected: 0,
                        return_target: SettingsTarget::TmdbField(TmdbEditorField::Genres),
                    });
                }
                TmdbEditorField::WatchProviders => {
                    self.settings.modal = Some(SettingsModal::TmdbPicker {
                        kind: TmdbPickerKind::WatchProviders,
                        selected: 0,
                        return_target: SettingsTarget::TmdbField(TmdbEditorField::WatchProviders),
                    });
                }
                TmdbEditorField::Save => {
                    self.save_tmdb_draft(window, cx);
                }
                TmdbEditorField::Cancel => {
                    self.settings.close_sub_view();
                    self.settings_scroll_reset();
                    self.trigger_settings_pane_enter(cx);
                }
                other => {
                    self.cycle_tmdb_editor_field(other, true, cx);
                }
            },
            _ => {}
        }
    }

    pub(crate) fn execute_row_action(
        &mut self,
        row_id: &str,
        action: RowAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            RowAction::Reorder => {
                self.settings
                    .enter_row_reorder(row_id.to_owned(), &self.preferences.rows);
                self.show_settings_toast(
                    "Reorder Mode: ↑ ↓ to move · Enter to save · Esc to cancel",
                    cx,
                );
            }
            RowAction::ToggleVisible => {
                let mut label = None;
                if let Some(row) = self.preferences.rows.iter_mut().find(|r| r.id == row_id)
                    && !matches!(row.source, RowSource::System(SystemRow::Favorites))
                {
                    row.enabled = !row.enabled;
                    label = Some((row.title.clone(), row.enabled));
                }
                self.settings.close_modal();
                self.apply_settings(window, cx);
                if let Some((title, visible)) = label {
                    self.show_settings_toast(
                        format!("{title}: {}", if visible { "Visible" } else { "Hidden" }),
                        cx,
                    );
                }
            }
            RowAction::Rename => {
                let current_title = self
                    .preferences
                    .rows
                    .iter()
                    .find(|r| r.id == row_id)
                    .map(|r| r.title.clone())
                    .unwrap_or_default();
                self.row_name_input
                    .update(cx, |input, cx| input.set_value(&current_title, window, cx));
                self.settings.modal = Some(SettingsModal::RenameRow {
                    row_id: row_id.to_owned(),
                    focus: RenameModalFocus::Input,
                    return_target: SettingsTarget::ActiveRow(row_id.to_owned()),
                });
                self.row_name_input
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window, cx);
            }
            RowAction::ConfigureTmdb => {
                self.open_tmdb_editor(
                    Some(row_id.to_owned()),
                    SettingsTarget::ActiveRow(row_id.to_owned()),
                    cx,
                );
            }
            RowAction::SetStartingRow => {
                let title = self
                    .preferences
                    .rows
                    .iter()
                    .find(|r| r.id == row_id)
                    .map(|r| r.title.clone())
                    .unwrap_or_else(|| "row".into());
                self.preferences.preferred_initial_row = Some(row_id.to_owned());
                self.settings.close_modal();
                self.apply_settings(window, cx);
                self.show_settings_toast(format!("Starting row: {title}"), cx);
            }
            RowAction::Remove => {
                let old_idx = self
                    .preferences
                    .rows
                    .iter()
                    .position(|r| r.id == row_id)
                    .unwrap_or(0);
                let removed_title = self
                    .preferences
                    .rows
                    .iter()
                    .find(|r| r.id == row_id)
                    .map(|r| r.title.clone())
                    .unwrap_or_default();
                if remove_row(
                    &mut self.preferences.rows,
                    &mut self.preferences.preferred_initial_row,
                    row_id,
                ) {
                    self.catalog.remove_row(row_id);
                    self.settings.modal = None;
                    let next_target = self
                        .preferences
                        .rows
                        .get(old_idx.min(self.preferences.rows.len().saturating_sub(1)))
                        .map_or(SettingsTarget::AddTmdb, |r| {
                            SettingsTarget::ActiveRow(r.id.clone())
                        });
                    self.settings.focus_zone = SettingsFocusZone::Right;
                    self.settings.focus_target = next_target.clone();
                    self.settings.remember_focus(next_target);
                    self.apply_settings(window, cx);
                    self.show_settings_toast(format!("Removed \"{removed_title}\""), cx);
                }
            }
        }
    }

    pub(crate) fn commit_row_rename_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(SettingsModal::RenameRow { row_id, .. }) = self.settings.modal.clone() {
            let value = self.row_name_input.read(cx).value();
            let trimmed = value.trim().to_owned();
            if rename_row(&mut self.preferences.rows, &row_id, &trimmed) {
                self.apply_settings(window, cx);
                self.show_settings_toast(format!("Renamed to \"{trimmed}\""), cx);
            }
            self.settings.close_modal();
            self.keyboard_focus.focus(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn commit_tmdb_title_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(SettingsModal::TmdbTitle { .. }) = self.settings.modal {
            let value = self.row_name_input.read(cx).value();
            let trimmed = value.trim().to_owned();
            if let Some(SettingsSubView::TmdbEditor { draft, .. }) = self.settings.sub_view.as_mut()
            {
                draft.custom_title = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
            }
            self.settings.close_modal();
            self.keyboard_focus.focus(window, cx);
            cx.notify();
        }
    }

    fn toggle_discovered_channel(
        &mut self,
        channel: &DiscoveredChannel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let added =
            if let Some(existing) = find_channel_row(&self.preferences.rows, &channel.meta.key) {
                let id = existing.id.clone();
                if existing.enabled {
                    remove_row(
                        &mut self.preferences.rows,
                        &mut self.preferences.preferred_initial_row,
                        &id,
                    );
                    false
                } else {
                    if let Some(row) = self.preferences.rows.iter_mut().find(|r| r.id == id) {
                        row.enabled = true;
                    }
                    true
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
                true
            };
        self.apply_settings(window, cx);
        added
    }

    fn save_tmdb_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = self.settings.sub_view.take() else {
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

        let is_edit = draft.editing_row_id.is_some();
        let saved_id = if let Some(existing_id) = draft.editing_row_id {
            if let Some(row) = self
                .preferences
                .rows
                .iter_mut()
                .find(|r| r.id == existing_id)
            {
                row.title = title.clone();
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
                title: title.clone(),
                enabled: true,
                source: RowSource::Tmdb(clean_spec.clone()),
            });
            #[cfg(target_os = "linux")]
            self.catalog
                .set_demo_row(id.clone(), crate::demo::entries_for_tmdb_spec(&clean_spec));
            id
        };

        let target = SettingsTarget::ActiveRow(saved_id);
        self.settings.modal = None;
        self.settings.focus_zone = SettingsFocusZone::Right;
        self.settings.focus_target = target.clone();
        self.settings.remember_focus(target);
        self.apply_settings(window, cx);
        self.trigger_settings_pane_enter(cx);
        self.show_settings_toast(
            if is_edit {
                format!("Updated \"{title}\"")
            } else {
                format!("Added \"{title}\" to Home")
            },
            cx,
        );
    }

    pub(crate) fn cycle_tmdb_editor_field(
        &mut self,
        field: TmdbEditorField,
        forward: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = self.settings.sub_view.as_mut()
        else {
            return;
        };
        match field {
            TmdbEditorField::Preset => {
                draft.spec.preset = cycle_slice(PRESETS, &draft.spec.preset, forward);
                if !tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
                    draft.spec.region = None;
                }
            }
            TmdbEditorField::MediaType => {
                draft.spec.media_type = cycle_slice(MEDIA_TYPES, &draft.spec.media_type, forward);
                draft.spec.retain_valid_genres();
                if !tmdb_supports_region(draft.spec.preset, draft.spec.media_type) {
                    draft.spec.region = None;
                }
            }
            TmdbEditorField::SortOrder => {
                let sorts = tmdb_sort_orders_for_media_type(draft.spec.media_type);
                draft.spec.sort_order = cycle_slice(sorts, &draft.spec.sort_order, forward);
            }
            TmdbEditorField::YearMin => {
                draft.spec.year_min = cycle_slice(YEAR_OPTIONS, &draft.spec.year_min, forward);
                if let (Some(min), Some(max)) = (draft.spec.year_min, draft.spec.year_max)
                    && min > max
                {
                    draft.spec.year_max = Some(min);
                }
            }
            TmdbEditorField::YearMax => {
                draft.spec.year_max = cycle_slice(YEAR_OPTIONS, &draft.spec.year_max, forward);
                if let (Some(min), Some(max)) = (draft.spec.year_min, draft.spec.year_max)
                    && max < min
                {
                    draft.spec.year_min = Some(max);
                }
            }
            TmdbEditorField::MinRating => {
                draft.spec.min_rating =
                    cycle_slice(RATING_OPTIONS, &draft.spec.min_rating, forward);
            }
            TmdbEditorField::MinVotes => {
                draft.spec.min_votes = cycle_slice(VOTE_OPTIONS, &draft.spec.min_votes, forward);
            }
            TmdbEditorField::Region => {
                let mut current = draft.spec.region.as_deref();
                current = cycle_slice(REGION_OPTIONS, &current, forward);
                draft.spec.region = current.map(str::to_owned);
            }
            TmdbEditorField::Limit => {
                draft.spec.limit = cycle_slice(LIMIT_OPTIONS, &draft.spec.limit, forward);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn handle_home_rows_modal_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(modal) = self.settings.modal.clone() else {
            return false;
        };
        match modal {
            SettingsModal::RowOptions {
                row_id, selected, ..
            } => {
                let actions = self.row_actions_for(&row_id);
                if actions.is_empty() {
                    self.settings.close_modal();
                    return true;
                }
                let idx = selected.min(actions.len() - 1);
                match key {
                    "up" => {
                        if let Some(SettingsModal::RowOptions { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = idx.saturating_sub(1);
                        }
                    }
                    "down" => {
                        if let Some(SettingsModal::RowOptions { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = (idx + 1).min(actions.len() - 1);
                        }
                    }
                    "escape" => self.settings.close_modal(),
                    "enter" => self.execute_row_action(&row_id, actions[idx], window, cx),
                    _ => return false,
                }
                true
            }
            SettingsModal::RenameRow { focus, .. } | SettingsModal::TmdbTitle { focus, .. } => {
                // Both rename-style modals share identical navigation; only
                // the commit action differs.
                let is_row_rename =
                    matches!(self.settings.modal, Some(SettingsModal::RenameRow { .. }));
                match key {
                    "up" => {
                        if focus != RenameModalFocus::Input {
                            if let Some(modal) =
                                rename_modal_focus_mut(self.settings.modal.as_mut())
                            {
                                *modal = RenameModalFocus::Input;
                            }
                            self.row_name_input
                                .read(cx)
                                .focus_handle(cx)
                                .focus(window, cx);
                        }
                    }
                    "down" => {
                        if focus == RenameModalFocus::Input {
                            if let Some(modal) =
                                rename_modal_focus_mut(self.settings.modal.as_mut())
                            {
                                *modal = RenameModalFocus::Save;
                            }
                            self.keyboard_focus.focus(window, cx);
                        }
                    }
                    "left" => {
                        if focus == RenameModalFocus::Cancel
                            && let Some(modal) =
                                rename_modal_focus_mut(self.settings.modal.as_mut())
                        {
                            *modal = RenameModalFocus::Save;
                        }
                    }
                    "right" => {
                        if focus == RenameModalFocus::Save
                            && let Some(modal) =
                                rename_modal_focus_mut(self.settings.modal.as_mut())
                        {
                            *modal = RenameModalFocus::Cancel;
                        }
                    }
                    "escape" => {
                        self.settings.close_modal();
                        self.keyboard_focus.focus(window, cx);
                    }
                    "enter" => match focus {
                        RenameModalFocus::Input | RenameModalFocus::Save => {
                            if is_row_rename {
                                self.commit_row_rename_modal(window, cx);
                            } else {
                                self.commit_tmdb_title_modal(window, cx);
                            }
                        }
                        RenameModalFocus::Cancel => {
                            self.settings.close_modal();
                            self.keyboard_focus.focus(window, cx);
                        }
                    },
                    _ => return false,
                }
                true
            }
            SettingsModal::ResetConfirm { selected, .. } => {
                match key {
                    "up" | "left" => {
                        if let Some(SettingsModal::ResetConfirm { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = 0;
                        }
                    }
                    "down" | "right" => {
                        if let Some(SettingsModal::ResetConfirm { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = 1;
                        }
                    }
                    "escape" => self.settings.close_modal(),
                    "enter" => {
                        if selected == 1 {
                            reset_rows_to_default(
                                &mut self.preferences.rows,
                                &mut self.preferences.preferred_initial_row,
                            );
                            #[cfg(target_os = "android")]
                            self.catalog.invalidate_rows();
                            #[cfg(target_os = "linux")]
                            crate::demo::sync_demo_tmdb_rows(self);
                            self.settings.modal = None;
                            let next_target = self
                                .preferences
                                .rows
                                .first()
                                .map_or(SettingsTarget::AddTmdb, |r| {
                                    SettingsTarget::ActiveRow(r.id.clone())
                                });
                            self.settings.focus_zone = SettingsFocusZone::Right;
                            self.settings.focus_target = next_target.clone();
                            self.settings.remember_focus(next_target);
                            self.apply_settings(window, cx);
                            self.show_settings_toast("Rows reset to defaults", cx);
                        } else {
                            self.settings.close_modal();
                        }
                    }
                    _ => return false,
                }
                true
            }
            SettingsModal::TmdbPicker { kind, selected, .. } => {
                let media_type = match &self.settings.sub_view {
                    Some(SettingsSubView::TmdbEditor { draft, .. }) => draft.spec.media_type,
                    _ => TmdbMediaType::Movie,
                };
                let options = match kind {
                    TmdbPickerKind::Genres => tmdb_genres_for_media_type(media_type),
                    TmdbPickerKind::WatchProviders => TMDB_WATCH_PROVIDERS,
                };
                let total = options.len() + 2;
                let idx = selected.min(total - 1);
                match key {
                    "up" | "left" => {
                        if let Some(SettingsModal::TmdbPicker { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = idx.saturating_sub(1);
                        }
                    }
                    "down" | "right" => {
                        if let Some(SettingsModal::TmdbPicker { selected, .. }) =
                            self.settings.modal.as_mut()
                        {
                            *selected = (idx + 1).min(total - 1);
                        }
                    }
                    "escape" => self.settings.close_modal(),
                    "enter" => {
                        if idx < options.len() {
                            let opt_id = options[idx].id;
                            if let Some(SettingsSubView::TmdbEditor { draft, .. }) =
                                self.settings.sub_view.as_mut()
                            {
                                let list = match kind {
                                    TmdbPickerKind::Genres => &mut draft.spec.genres,
                                    TmdbPickerKind::WatchProviders => {
                                        &mut draft.spec.watch_providers
                                    }
                                };
                                if let Some(pos) =
                                    list.iter().position(|existing| *existing == opt_id)
                                {
                                    list.remove(pos);
                                } else {
                                    list.push(opt_id);
                                }
                            }
                        } else if idx == options.len() {
                            if let Some(SettingsSubView::TmdbEditor { draft, .. }) =
                                self.settings.sub_view.as_mut()
                            {
                                match kind {
                                    TmdbPickerKind::Genres => draft.spec.genres.clear(),
                                    TmdbPickerKind::WatchProviders => {
                                        draft.spec.watch_providers.clear()
                                    }
                                }
                            }
                        } else {
                            self.settings.close_modal();
                        }
                    }
                    _ => return false,
                }
                true
            }
            SettingsModal::PinnedAppOptions { .. } => false,
        }
    }

    pub(crate) fn render_home_rows_right_pane(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let groups = self.provider_groups();
        let reordering_id = self
            .settings
            .row_reorder
            .as_ref()
            .map(|mode| mode.row_id.as_str());
        let modal_open = self.settings.modal.is_some();
        let right_focused = self.settings.focus_zone == SettingsFocusZone::Right && !modal_open;
        let mut children: Vec<AnyElement> = Vec::new();

        // Child 0: Editorial header
        children.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow("HOME LAYOUT", accent_rgb))
                .child(editorial_heading("Home Rows"))
                .into_any_element(),
        );

        // Child 1: ACTIVE HOME ROWS heading
        children.push(
            div()
                .flex_none()
                .pt(rems(0.4))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("ACTIVE HOME ROWS"))
                .into_any_element(),
        );

        if self.preferences.rows.is_empty() {
            children.push(
                div()
                    .flex_none()
                    .px(rems(1.0))
                    .py(rems(0.75))
                    .rounded(rems(0.75))
                    .border_1()
                    .border_color(rgba(0xffffff14))
                    .bg(rgba(0xffffff08))
                    .text_size(rems(0.875))
                    .text_color(rgb(0x9aa7ba))
                    .child("No active rows configured.")
                    .into_any_element(),
            );
        } else {
            for row in &self.preferences.rows {
                let target = SettingsTarget::ActiveRow(row.id.clone());
                let focused = right_focused && self.settings.focus_target == target;
                let is_reordering = reordering_id == Some(row.id.as_str());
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
                let is_empty = row.enabled && live_count == 0;
                let sub = if is_reordering {
                    "↑ ↓ Move row · Enter Save · Esc Cancel".to_owned()
                } else {
                    row_subtitle(row)
                };
                let badge_el = match &row.source {
                    RowSource::System(SystemRow::Favorites) => {
                        source_icon_badge(SourceBadgeKind::SystemFavorites, accent_rgb)
                    }
                    RowSource::System(SystemRow::Watchlist) => {
                        source_icon_badge(SourceBadgeKind::SystemWatchlist, accent_rgb)
                    }
                    RowSource::System(SystemRow::WatchNext) => {
                        source_icon_badge(SourceBadgeKind::SystemWatchNext, accent_rgb)
                    }
                    RowSource::Tmdb(_) => source_icon_badge(SourceBadgeKind::Tmdb, accent_rgb),
                    RowSource::AppChannel(key) => {
                        let label = self
                            .launcher
                            .app(&key.package_name)
                            .map(|app| app.label.as_str())
                            .unwrap_or(&row.title);
                        app_artwork_badge(
                            self.app_artwork.get(&key.package_name),
                            label,
                            &key.package_name,
                            accent_rgb,
                        )
                    }
                };

                let row_id = row.id.clone();
                let card = hairline_row(focused, is_reordering, accent_rgb)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(rems(0.85))
                            .child(badge_el)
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
                                            .gap(rems(0.5))
                                            .child(
                                                div()
                                                    .text_size(rems(1.0625))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(if focused || is_reordering {
                                                        0xf8f6f2
                                                    } else {
                                                        0xf0f2f6
                                                    }))
                                                    .child(row.title.clone()),
                                            )
                                            .when(is_starting, |el| {
                                                el.child(accent_badge(
                                                    "Starting row",
                                                    true,
                                                    accent_rgb,
                                                ))
                                            })
                                            .when(is_empty, |el| {
                                                el.child(accent_badge("Empty", false, accent_rgb))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(rems(0.875))
                                            .text_color(rgb(if focused || is_reordering {
                                                0xc8d2e0
                                            } else {
                                                0x9aa7ba
                                            }))
                                            .child(sub),
                                    ),
                            ),
                    )
                    .child(if is_reordering {
                        let accent = AmbientPalette::to_rgb_u32(accent_rgb);
                        div()
                            .flex_none()
                            .px(rems(0.75))
                            .py(rems(0.25))
                            .rounded_full()
                            .bg(rgb(accent))
                            .text_size(rems(0.8125))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(crate::theme::BASE_BACKGROUND))
                            .child("↑ ↓ Moving")
                            .into_any_element()
                    } else {
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(rems(0.65))
                            .child(status_pill(
                                if row.enabled { "Visible" } else { "Hidden" },
                                row.enabled,
                                accent_rgb,
                            ))
                            .child(
                                div()
                                    .text_size(rems(1.125))
                                    .text_color(rgb(0x9aa7ba))
                                    .child("›"),
                            )
                            .into_any_element()
                    });

                children.push(
                    modal_button(
                        format!("sr-row:{}", row.id),
                        focused,
                        card,
                        cx,
                        move |home, window, cx| {
                            home.home_rows_activate_target(
                                &SettingsTarget::ActiveRow(row_id.clone()),
                                window,
                                cx,
                            );
                        },
                    )
                    .into_any_element(),
                );
            }
        }

        // ADD ROWS heading
        children.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("ADD ROWS"))
                .into_any_element(),
        );

        if !has_system_row(&self.preferences.rows, SystemRow::Watchlist) {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::AddWatchlist;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(rems(0.85))
                        .child(source_icon_badge(
                            SourceBadgeKind::SystemWatchlist,
                            accent_rgb,
                        ))
                        .child(
                            div().flex().flex_col().gap(rems(0.1)).child(
                                div()
                                    .text_size(rems(1.0625))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf6f4f0))
                                    .child("Watchlist"),
                            ),
                        ),
                )
                .child(status_pill("+ Add", false, accent_rgb));
            children.push(
                modal_button("sr-add:watchlist", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(&SettingsTarget::AddWatchlist, window, cx);
                })
                .into_any_element(),
            );
        }

        if !has_system_row(&self.preferences.rows, SystemRow::WatchNext) {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::AddWatchNext;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(rems(0.85))
                        .child(source_icon_badge(
                            SourceBadgeKind::SystemWatchNext,
                            accent_rgb,
                        ))
                        .child(
                            div().flex().flex_col().gap(rems(0.1)).child(
                                div()
                                    .text_size(rems(1.0625))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf6f4f0))
                                    .child("Continue Watching"),
                            ),
                        ),
                )
                .child(status_pill("+ Add", false, accent_rgb));
            children.push(
                modal_button("sr-add:watch-next", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(&SettingsTarget::AddWatchNext, window, cx);
                })
                .into_any_element(),
            );
        }

        if !has_system_row(&self.preferences.rows, SystemRow::Favorites) {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::AddFavorites;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(rems(0.85))
                        .child(source_icon_badge(
                            SourceBadgeKind::SystemFavorites,
                            accent_rgb,
                        ))
                        .child(
                            div().flex().flex_col().gap(rems(0.1)).child(
                                div()
                                    .text_size(rems(1.0625))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf6f4f0))
                                    .child("Favorites"),
                            ),
                        ),
                )
                .child(status_pill("+ Add", false, accent_rgb));
            children.push(
                modal_button("sr-add:favorites", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(&SettingsTarget::AddFavorites, window, cx);
                })
                .into_any_element(),
            );
        }

        {
            let focused = right_focused && self.settings.focus_target == SettingsTarget::AddTmdb;
            let row = hairline_row(focused, false, accent_rgb)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(rems(0.85))
                        .child(source_icon_badge(SourceBadgeKind::Tmdb, accent_rgb))
                        .child(
                            div().flex().flex_col().gap(rems(0.1)).child(
                                div()
                                    .text_size(rems(1.0625))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf6f4f0))
                                    .child("New TMDB Discovery Row"),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(rems(0.65))
                        .child(status_pill("+ Configure", false, accent_rgb))
                        .child(
                            div()
                                .text_size(rems(1.125))
                                .text_color(rgb(0x9aa7ba))
                                .child("›"),
                        ),
                );
            children.push(
                modal_button("sr-add:tmdb", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(&SettingsTarget::AddTmdb, window, cx);
                })
                .into_any_element(),
            );
        }

        // EXTERNAL APP PROVIDERS heading
        children.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("EXTERNAL APP PROVIDERS"))
                .into_any_element(),
        );

        if groups.is_empty() {
            #[cfg(target_os = "android")]
            let denied = self.listings_permission_denied;
            #[cfg(not(target_os = "android"))]
            let denied = false;
            let notice = if denied {
                "TV listings permission is off. Enable Android TV Listings in Sources to browse external app channels."
            } else {
                "No external app channels discovered yet. Check Sources → Android TV Listings."
            };
            children.push(
                div()
                    .flex_none()
                    .px(rems(1.0))
                    .py(rems(0.75))
                    .rounded(rems(0.75))
                    .border_1()
                    .border_color(rgba(if denied { 0xf59e0b40 } else { 0xffffff14 }))
                    .bg(rgba(if denied { 0xf59e0b1a } else { 0xffffff08 }))
                    .text_size(rems(0.875))
                    .text_color(rgb(if denied { 0xfde68a } else { 0x9aa7ba }))
                    .child(notice)
                    .into_any_element(),
            );
        } else {
            for group in &groups {
                let target = SettingsTarget::Provider(group.package_name.clone());
                let focused = right_focused && self.settings.focus_target == target;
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
                let pill = if active_count > 0 {
                    format!("{active_count} active")
                } else {
                    "Browse".into()
                };
                let pkg = group.package_name.clone();
                let row = hairline_row(focused, false, accent_rgb)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(rems(0.85))
                            .child(app_artwork_badge(
                                self.app_artwork.get(&group.package_name),
                                &group.publisher,
                                &group.package_name,
                                accent_rgb,
                            ))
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
                                            .child(group.publisher.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(rems(0.875))
                                            .text_color(rgb(0x9aa7ba))
                                            .child(subtitle),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(rems(0.65))
                            .child(status_pill(&pill, active_count > 0, accent_rgb))
                            .child(
                                div()
                                    .text_size(rems(1.125))
                                    .text_color(rgb(0x9aa7ba))
                                    .child("›"),
                            ),
                    );
                children.push(
                    modal_button(
                        format!("sr-prov:{}", group.package_name),
                        focused,
                        row,
                        cx,
                        move |home, window, cx| {
                            home.home_rows_activate_target(
                                &SettingsTarget::Provider(pkg.clone()),
                                window,
                                cx,
                            );
                        },
                    )
                    .into_any_element(),
                );
            }
        }

        // MAINTENANCE heading
        children.push(
            div()
                .flex_none()
                .pt(rems(0.85))
                .pb(rems(0.25))
                .px(rems(0.25))
                .child(section_heading("MAINTENANCE"))
                .into_any_element(),
        );

        let hidden_listings = self.preferences.hidden_listings.len();
        {
            let focused = right_focused
                && self.settings.focus_target == SettingsTarget::RestoreHiddenListings;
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
                                .child("Restore hidden Continue Watching"),
                        )
                        .when(hidden_listings > 0, |col| {
                            col.child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(format!(
                                        "{hidden_listings} hidden entries can be restored"
                                    )),
                            )
                        }),
                )
                .child(status_pill(
                    if hidden_listings > 0 {
                        "Restore"
                    } else {
                        "None"
                    },
                    hidden_listings > 0,
                    accent_rgb,
                ));
            children.push(
                modal_button("sr-maint:listings", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(
                        &SettingsTarget::RestoreHiddenListings,
                        window,
                        cx,
                    );
                })
                .into_any_element(),
            );
        }

        let hidden_media = self.preferences.hidden_media_count();
        {
            let focused =
                right_focused && self.settings.focus_target == SettingsTarget::RestoreHiddenMedia;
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
                                .child("Restore hidden recommendations"),
                        )
                        .when(hidden_media > 0, |col| {
                            col.child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(format!("{hidden_media} hidden items can be restored")),
                            )
                        }),
                )
                .child(status_pill(
                    if hidden_media > 0 { "Restore" } else { "None" },
                    hidden_media > 0,
                    accent_rgb,
                ));
            children.push(
                modal_button("sr-maint:media", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(&SettingsTarget::RestoreHiddenMedia, window, cx);
                })
                .into_any_element(),
            );
        }

        {
            let focused = right_focused && self.settings.focus_target == SettingsTarget::ResetRows;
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
                                .child("Reset to default rows"),
                        )
                        .child(
                            div()
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child("Restore default Home rows and starting row"),
                        ),
                )
                .child(
                    div()
                        .text_size(rems(0.875))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x9aa7ba))
                        .child("Reset ›"),
                );
            children.push(
                modal_button("sr-maint:reset", focused, row, cx, |home, window, cx| {
                    home.home_rows_activate_target(&SettingsTarget::ResetRows, window, cx);
                })
                .into_any_element(),
            );
        }

        children
    }

    pub(crate) fn render_provider_channels_right_pane(
        &self,
        package_name: &str,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let group = self
            .provider_groups()
            .into_iter()
            .find(|g| g.package_name == package_name);
        let publisher = group
            .as_ref()
            .map(|g| g.publisher.clone())
            .unwrap_or_else(|| publisher_label(package_name));
        let channels = group.map(|g| g.channels).unwrap_or_default();
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();

        let mut children: Vec<AnyElement> = Vec::new();
        children.push(
            div()
                .flex_none()
                .pb(rems(0.75))
                .flex()
                .flex_col()
                .gap(rems(0.35))
                .child(section_eyebrow(
                    &format!("HOME ROWS › {}", publisher.to_uppercase()),
                    accent_rgb,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rems(0.75))
                        .child(app_artwork_badge(
                            self.app_artwork.get(package_name),
                            &publisher,
                            package_name,
                            accent_rgb,
                        ))
                        .child(editorial_heading(&format!("{publisher} Channels"))),
                )
                .child(
                    div().text_size(rems(0.9)).text_color(rgb(0x9aa7ba)).child(
                        "Select a channel to add or remove it from Home. Press Esc to return.",
                    ),
                )
                .into_any_element(),
        );

        for (index, channel) in channels.iter().enumerate() {
            let focused = right_focused
                && self.settings.focus_target == SettingsTarget::ProviderChannel(index);
            let added = find_channel_row(&self.preferences.rows, &channel.meta.key)
                .is_some_and(|row| row.enabled);
            let subtitle = if channel.preview_titles.is_empty() {
                "No items currently published".to_owned()
            } else {
                format!(
                    "{} items · {}",
                    channel.item_count,
                    channel.preview_titles.join(" · ")
                )
            };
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
                                .text_size(rems(0.875))
                                .text_color(rgb(0x9aa7ba))
                                .child(subtitle),
                        ),
                )
                .child(status_pill(
                    if added { "Added" } else { "+ Add" },
                    added,
                    accent_rgb,
                ));
            children.push(
                modal_button(
                    format!("sr-ch:{package_name}:{index}"),
                    focused,
                    row,
                    cx,
                    move |home, window, cx| {
                        home.home_rows_activate_target(
                            &SettingsTarget::ProviderChannel(index),
                            window,
                            cx,
                        );
                    },
                )
                .into_any_element(),
            );
        }

        children
    }

    pub(crate) fn render_tmdb_editor_right_pane(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(SettingsSubView::TmdbEditor { draft, .. }) = &self.settings.sub_view else {
            return Vec::new();
        };
        let right_focused =
            self.settings.focus_zone == SettingsFocusZone::Right && self.settings.modal.is_none();
        let is_edit = draft.editing_row_id.is_some();
        let title_display = draft.title();
        let summary = draft.spec.summary();
        let preview_items = tmdb_preview_samples(&draft.spec);
        let fields = Self::tmdb_fields_for(draft);

        let mut children: Vec<AnyElement> = Vec::new();

        // Child 0: Header
        children.push(
            div()
                .flex_none()
                .pb(rems(0.5))
                .flex()
                .flex_col()
                .gap(rems(0.2))
                .child(section_eyebrow(
                    if is_edit {
                        "HOME ROWS › EDIT TMDB ROW"
                    } else {
                        "HOME ROWS › NEW TMDB ROW"
                    },
                    accent_rgb,
                ))
                .child(editorial_heading(if is_edit {
                    "Edit TMDB Row"
                } else {
                    "New TMDB Row"
                }))
                .into_any_element(),
        );

        // Child 1: Live miniature shelf preview
        children.push(
            div()
                .flex_none()
                .p(rems(1.0))
                .mb(rems(0.35))
                .rounded(rems(0.75))
                .bg(rgba(0xffffff08))
                .border_1()
                .border_color(rgba(0xffffff14))
                .flex()
                .flex_col()
                .gap(rems(0.65))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(rems(0.75))
                        .child(
                            div()
                                .text_size(rems(1.5))
                                .line_height(rems(1.6))
                                .font_family(crate::theme::SERIF_FONT)
                                .text_color(rgb(0xf6f4f0))
                                .child(title_display.clone()),
                        )
                        .child(
                            div()
                                .text_size(rems(0.8125))
                                .text_color(rgb(0x9aa7ba))
                                .child(summary),
                        ),
                )
                .child(if preview_items.is_empty() {
                    div()
                        .py(rems(0.65))
                        .text_size(rems(0.875))
                        .text_color(rgb(0x9aa7ba))
                        .child("No sample titles match these filters.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .gap(rems(0.65))
                        .children(preview_items.into_iter().take(4).map(|item| {
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h(px(88.0))
                                .rounded(rems(0.5))
                                .overflow_hidden()
                                .border_1()
                                .border_color(rgba(0xffffff1f))
                                .bg(linear_gradient(
                                    135.0,
                                    linear_color_stop(rgb(item.color_a), 0.0),
                                    linear_color_stop(rgb(item.color_b), 1.0),
                                ))
                                .child(div().absolute().inset_0().bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d1300), 0.3),
                                    linear_color_stop(rgba(0x0a0d13e6), 1.0),
                                )))
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(rems(0.4))
                                        .left(rems(0.55))
                                        .right(rems(0.45))
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(rems(0.75))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xf6f4f0))
                                                .child(item.title),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(0.65))
                                                .text_color(rgb(0xc8d2e0))
                                                .child(format!(
                                                    "{} · ★ {:.1}",
                                                    item.year, item.rating
                                                )),
                                        ),
                                )
                        }))
                        .into_any_element()
                })
                .into_any_element(),
        );

        // Children 2..N: Field rows
        for field in fields {
            let target = SettingsTarget::TmdbField(field);
            let focused = right_focused && self.settings.focus_target == target;
            let label = tmdb_field_label(field, is_edit);
            let subtitle = tmdb_field_subtitle(field, draft);
            let val = tmdb_field_value(field, draft);

            let right_el: AnyElement = match field {
                TmdbEditorField::Title => div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(rems(0.5))
                    .child(
                        div()
                            .text_size(rems(0.9375))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf6f4f0))
                            .child(title_display.clone()),
                    )
                    .child(
                        div()
                            .text_size(rems(1.125))
                            .text_color(rgb(0x9aa7ba))
                            .child("›"),
                    )
                    .into_any_element(),
                TmdbEditorField::Genres | TmdbEditorField::WatchProviders => {
                    let active = val != "Any";
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(rems(0.55))
                        .child(status_pill(&val, active, accent_rgb))
                        .child(
                            div()
                                .text_size(rems(1.125))
                                .text_color(rgb(0x9aa7ba))
                                .child("›"),
                        )
                        .into_any_element()
                }
                TmdbEditorField::Save => status_pill("Save", true, accent_rgb).into_any_element(),
                TmdbEditorField::Cancel => div()
                    .text_size(rems(0.875))
                    .text_color(rgb(0x9aa7ba))
                    .child("Back")
                    .into_any_element(),
                _ => cycler_pill(&val, focused).into_any_element(),
            };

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
                                .child(label),
                        )
                        .when_some(subtitle, |col, sub| {
                            col.child(
                                div()
                                    .text_size(rems(0.85))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(sub),
                            )
                        }),
                )
                .child(right_el);

            children.push(
                modal_button(
                    format!("sr-tmdb:{field:?}"),
                    focused,
                    row,
                    cx,
                    move |home, window, cx| {
                        home.home_rows_activate_target(
                            &SettingsTarget::TmdbField(field),
                            window,
                            cx,
                        );
                    },
                )
                .into_any_element(),
            );
        }

        children
    }

    pub(crate) fn render_home_rows_modal(
        &self,
        accent_rgb: [f32; 3],
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        let modal = self.settings.modal.as_ref()?;
        let accent = AmbientPalette::to_rgb_u32(accent_rgb);
        let sheet = match modal {
            SettingsModal::RowOptions {
                row_id, selected, ..
            } => {
                let row = self.preferences.rows.iter().find(|r| r.id == *row_id)?;
                let actions = self.row_actions_for(row_id);
                let idx = (*selected).min(actions.len().saturating_sub(1));
                let row_id_owned = row_id.clone();

                settings::modal_dialog_frame(30.0, 1.0)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.2))
                            .child(section_eyebrow("ROW OPTIONS", accent_rgb))
                            .child(editorial_heading(&row.title))
                            .child(
                                div()
                                    .text_size(rems(0.875))
                                    .text_color(rgb(0x9aa7ba))
                                    .child(row_subtitle(row)),
                            ),
                    )
                    .child(div().flex().flex_col().gap(rems(0.25)).children(
                        actions.into_iter().enumerate().map(|(i, action)| {
                            let focused = i == idx;
                            let (label, hint, danger) = row_action_presentation(
                                action,
                                row.enabled,
                                self.preferences.preferred_initial_row.as_deref()
                                    == Some(row.id.as_str()),
                            );
                            let r_id = row_id_owned.clone();
                            let card = hairline_row(focused, false, accent_rgb)
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(rems(0.08))
                                        .child(
                                            div()
                                                .text_size(rems(1.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(if danger {
                                                    0xfca5a5
                                                } else {
                                                    0xf6f4f0
                                                }))
                                                .child(label),
                                        )
                                        .when_some(hint, |col, h| {
                                            col.child(
                                                div()
                                                    .text_size(rems(0.8125))
                                                    .text_color(rgb(0x9aa7ba))
                                                    .child(h),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(rems(1.0))
                                        .text_color(rgb(0x9aa7ba))
                                        .child("›"),
                                );
                            modal_button(
                                format!("sr-row-act:{i}"),
                                focused,
                                card,
                                cx,
                                move |home, window, cx| {
                                    home.execute_row_action(&r_id, action, window, cx);
                                },
                            )
                        }),
                    ))
            }
            SettingsModal::RenameRow { focus, .. } | SettingsModal::TmdbTitle { focus, .. } => {
                let is_tmdb = matches!(modal, SettingsModal::TmdbTitle { .. });
                settings::modal_dialog_frame(30.0, 1.0)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.2))
                            .child(section_eyebrow(
                                if is_tmdb {
                                    "TMDB ROW TITLE"
                                } else {
                                    "RENAME ROW"
                                },
                                accent_rgb,
                            ))
                            .child(editorial_heading("Enter row title")),
                    )
                    .child(
                        div()
                            .rounded(rems(0.65))
                            .border_1()
                            .border_color(rgba(if *focus == RenameModalFocus::Input {
                                0xf6f9ffeb
                            } else {
                                0xffffff29
                            }))
                            .child(Input::new(&self.row_name_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.75))
                            .child(modal_button(
                                "sr-rename:save",
                                *focus == RenameModalFocus::Save,
                                div()
                                    .px(rems(1.25))
                                    .py(rems(0.5))
                                    .rounded_full()
                                    .bg(rgb(if *focus == RenameModalFocus::Save {
                                        0xf6f4f0
                                    } else {
                                        0x263042
                                    }))
                                    .text_size(rems(0.875))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(if *focus == RenameModalFocus::Save {
                                        0x0a0d13
                                    } else {
                                        0xf6f4f0
                                    }))
                                    .child("Save"),
                                cx,
                                move |home, window, cx| {
                                    if is_tmdb {
                                        home.commit_tmdb_title_modal(window, cx);
                                    } else {
                                        home.commit_row_rename_modal(window, cx);
                                    }
                                },
                            ))
                            .child(modal_button(
                                "sr-rename:cancel",
                                *focus == RenameModalFocus::Cancel,
                                div()
                                    .px(rems(1.1))
                                    .py(rems(0.5))
                                    .rounded_full()
                                    .bg(rgba(if *focus == RenameModalFocus::Cancel {
                                        0xffffff29
                                    } else {
                                        0xffffff14
                                    }))
                                    .text_size(rems(0.875))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xe6ebf4))
                                    .child("Cancel"),
                                cx,
                                |home, window, cx| {
                                    home.settings.close_modal();
                                    home.keyboard_focus.focus(window, cx);
                                    cx.notify();
                                },
                            )),
                    )
            }
            SettingsModal::ResetConfirm { selected, .. } => {
                let idx = (*selected).min(1);
                settings::modal_dialog_frame(30.0, 1.0)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.25))
                            .child(section_eyebrow("RESET HOME ROWS", accent_rgb))
                            .child(editorial_heading("Reset to default rows?"))
                            .child(
                                div()
                                    .text_size(rems(0.9))
                                    .text_color(rgb(0x9aa7ba))
                                    .child("Custom rows, order, and names will be replaced with the default layout. Favorites stay pinned."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.25))
                            .child(modal_button(
                                "sr-reset:cancel",
                                idx == 0,
                                hairline_row(idx == 0, false, accent_rgb)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(rems(1.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(0xf6f4f0))
                                                    .child("Cancel"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(rems(0.8125))
                                                    .text_color(rgb(0x9aa7ba))
                                                    .child("Keep your current rows"),
                                            ),
                                    )
                                    .child(div().text_color(rgb(0x9aa7ba)).child("›")),
                                cx,
                                |home, _, cx| {
                                    home.settings.close_modal();
                                    cx.notify();
                                },
                            ))
                            .child(modal_button(
                                "sr-reset:confirm",
                                idx == 1,
                                hairline_row(idx == 1, false, accent_rgb)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(rems(1.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(0xfca5a5))
                                                    .child("Reset Home rows"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(rems(0.8125))
                                                    .text_color(rgb(0x9aa7ba))
                                                    .child("Restore default Continue Watching, Favorites, and Discovery rows"),
                                            ),
                                    )
                                    .child(div().text_color(rgb(0x9aa7ba)).child("›")),
                                cx,
                                |home, window, cx| {
                                    if let Some(SettingsModal::ResetConfirm { selected, .. }) =
                                        home.settings.modal.as_mut()
                                    {
                                        *selected = 1;
                                    }
                                    home.handle_home_rows_modal_key("enter", window, cx);
                                    cx.notify();
                                },
                            )),
                    )
            }
            SettingsModal::TmdbPicker { kind, selected, .. } => {
                let (media_type, chosen): (TmdbMediaType, &[u32]) = match &self.settings.sub_view {
                    Some(SettingsSubView::TmdbEditor { draft, .. }) => match kind {
                        TmdbPickerKind::Genres => (draft.spec.media_type, &draft.spec.genres),
                        TmdbPickerKind::WatchProviders => {
                            (draft.spec.media_type, &draft.spec.watch_providers)
                        }
                    },
                    _ => (TmdbMediaType::Movie, &[]),
                };
                let options = match kind {
                    TmdbPickerKind::Genres => tmdb_genres_for_media_type(media_type),
                    TmdbPickerKind::WatchProviders => TMDB_WATCH_PROVIDERS,
                };
                let idx = (*selected).min(options.len() + 1);
                let kind_val = *kind;

                settings::modal_dialog_frame(34.0, 1.0)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.2))
                            .child(section_eyebrow("FILTER OPTIONS", accent_rgb))
                            .child(editorial_heading(match kind {
                                TmdbPickerKind::Genres => "Select Genres",
                                TmdbPickerKind::WatchProviders => "Select Streaming Providers",
                            })),
                    )
                    .child(div().flex().flex_wrap().gap(rems(0.5)).children(
                        options.iter().enumerate().map(|(i, opt)| {
                            let on = chosen.contains(&opt.id);
                            let focused = i == idx;
                            let opt_id = opt.id;
                            let pill = div()
                                .px(rems(0.85))
                                .py(rems(0.35))
                                .rounded_full()
                                .border_1()
                                .border_color(rgba(if focused {
                                    0xffffffff
                                } else if on {
                                    0xffffff66
                                } else {
                                    0xffffff1f
                                }))
                                .bg(rgba(if focused {
                                    0xf6f4f0ff
                                } else if on {
                                    0xffffff26
                                } else {
                                    0xffffff0a
                                }))
                                .text_size(rems(0.875))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if focused {
                                    0x0a0d13
                                } else if on {
                                    0xf6f4f0
                                } else {
                                    0x9aa7ba
                                }))
                                .child(if on {
                                    format!("✓ {}", opt.label)
                                } else {
                                    opt.label.to_owned()
                                });
                            modal_button(
                                format!("sr-pick:{i}"),
                                focused,
                                pill,
                                cx,
                                move |home, _, cx| {
                                    if let Some(SettingsSubView::TmdbEditor { draft, .. }) =
                                        home.settings.sub_view.as_mut()
                                    {
                                        let list = match kind_val {
                                            TmdbPickerKind::Genres => &mut draft.spec.genres,
                                            TmdbPickerKind::WatchProviders => {
                                                &mut draft.spec.watch_providers
                                            }
                                        };
                                        if let Some(pos) =
                                            list.iter().position(|existing| *existing == opt_id)
                                        {
                                            list.remove(pos);
                                        } else {
                                            list.push(opt_id);
                                        }
                                    }
                                    cx.notify();
                                },
                            )
                        }),
                    ))
                    .child(
                        div()
                            .pt(rems(0.75))
                            .border_t_1()
                            .border_color(rgba(0xffffff14))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(modal_button(
                                "sr-pick:clear",
                                idx == options.len(),
                                div()
                                    .px(rems(0.85))
                                    .py(rems(0.35))
                                    .rounded_full()
                                    .bg(rgba(if idx == options.len() {
                                        0xffffff26
                                    } else {
                                        0xffffff08
                                    }))
                                    .text_size(rems(0.875))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(if idx == options.len() {
                                        accent
                                    } else {
                                        0x9aa7ba
                                    }))
                                    .child("Clear all"),
                                cx,
                                move |home, _, cx| {
                                    if let Some(SettingsSubView::TmdbEditor { draft, .. }) =
                                        home.settings.sub_view.as_mut()
                                    {
                                        match kind_val {
                                            TmdbPickerKind::Genres => draft.spec.genres.clear(),
                                            TmdbPickerKind::WatchProviders => {
                                                draft.spec.watch_providers.clear()
                                            }
                                        }
                                    }
                                    cx.notify();
                                },
                            ))
                            .child(modal_button(
                                "sr-pick:done",
                                idx == options.len() + 1,
                                div()
                                    .px(rems(1.25))
                                    .py(rems(0.4))
                                    .rounded_full()
                                    .bg(rgb(if idx == options.len() + 1 {
                                        0xf6f4f0
                                    } else {
                                        0x263042
                                    }))
                                    .text_size(rems(0.875))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(if idx == options.len() + 1 {
                                        0x0a0d13
                                    } else {
                                        0xf6f4f0
                                    }))
                                    .child("Done"),
                                cx,
                                |home, _, cx| {
                                    home.settings.close_modal();
                                    cx.notify();
                                },
                            )),
                    )
            }
            SettingsModal::PinnedAppOptions { .. } => return None,
        };

        Some(settings::modal_scrim(1.0).child(sheet))
    }
}

fn rename_modal_focus_mut(modal: Option<&mut SettingsModal>) -> Option<&mut RenameModalFocus> {
    match modal {
        Some(SettingsModal::RenameRow { focus, .. } | SettingsModal::TmdbTitle { focus, .. }) => {
            Some(focus)
        }
        _ => None,
    }
}

fn row_subtitle(row: &RowDefinition) -> String {
    match &row.source {
        RowSource::System(SystemRow::Watchlist) => "Built-in · Watchlist".into(),
        RowSource::System(SystemRow::WatchNext) => "Built-in · Android Watch Next".into(),
        RowSource::System(SystemRow::Favorites) => "Built-in · Pinned Home apps".into(),
        RowSource::AppChannel(key) => {
            format!(
                "{} · {}",
                publisher_label(&key.package_name),
                key.display_name.as_deref().unwrap_or("Channel")
            )
        }
        RowSource::Tmdb(spec) => spec.summary(),
    }
}

fn row_action_presentation(
    action: RowAction,
    enabled: bool,
    is_starting: bool,
) -> (String, Option<String>, bool) {
    match action {
        RowAction::Reorder => (
            "Reorder row".into(),
            Some("Use ↑ / ↓ in the list to change position".into()),
            false,
        ),
        RowAction::ToggleVisible => (
            if enabled {
                "Hide from Home".into()
            } else {
                "Show on Home".into()
            },
            None,
            false,
        ),
        RowAction::Rename => ("Rename row".into(), None, false),
        RowAction::ConfigureTmdb => ("Configure TMDB filters".into(), None, false),
        RowAction::SetStartingRow => (
            if is_starting {
                "Starting row (active)".into()
            } else {
                "Set as starting row".into()
            },
            Some("Focused first when opening Home".into()),
            false,
        ),
        RowAction::Remove => ("Remove row".into(), None, true),
    }
}

fn tmdb_field_label(field: TmdbEditorField, is_edit: bool) -> &'static str {
    match field {
        TmdbEditorField::Title => "Row Title",
        TmdbEditorField::Preset => "Feed Preset",
        TmdbEditorField::MediaType => "Media Type",
        TmdbEditorField::SortOrder => "Sort Order",
        TmdbEditorField::Genres => "Genres",
        TmdbEditorField::YearMin => "From Year",
        TmdbEditorField::YearMax => "To Year",
        TmdbEditorField::MinRating => "Minimum Rating",
        TmdbEditorField::MinVotes => "Minimum Votes",
        TmdbEditorField::WatchProviders => "Streaming Providers",
        TmdbEditorField::Region => "Region",
        TmdbEditorField::Limit => "Item Limit",
        TmdbEditorField::Save => {
            if is_edit {
                "Save Changes"
            } else {
                "Add Row to Home"
            }
        }
        TmdbEditorField::Cancel => "Cancel",
    }
}

fn tmdb_field_subtitle(field: TmdbEditorField, draft: &TmdbDraft) -> Option<&'static str> {
    match field {
        TmdbEditorField::Title => Some(if draft.custom_title.is_some() {
            "Custom title"
        } else {
            "Auto-generated from filters"
        }),
        TmdbEditorField::Preset => Some("TMDB endpoint"),
        TmdbEditorField::MediaType => Some("Movies, TV series, or mixed"),
        TmdbEditorField::Region => Some("Applies to release & availability filtering"),
        _ => None,
    }
}

fn tmdb_field_value(field: TmdbEditorField, draft: &TmdbDraft) -> String {
    match field {
        TmdbEditorField::Title => draft.title(),
        TmdbEditorField::Preset => match draft.spec.preset {
            TmdbPreset::Trending => "Trending".into(),
            TmdbPreset::Popular => "Popular".into(),
            TmdbPreset::TopRated => "Top Rated".into(),
            TmdbPreset::Upcoming => "Upcoming".into(),
            TmdbPreset::Discover => "Discover".into(),
        },
        TmdbEditorField::MediaType => match draft.spec.media_type {
            TmdbMediaType::Movie => "Movies".into(),
            TmdbMediaType::Tv => "TV".into(),
            TmdbMediaType::Mixed => "Movies & TV".into(),
        },
        TmdbEditorField::SortOrder => match draft.spec.sort_order {
            TmdbSortOrder::PopularityDesc => "Popularity".into(),
            TmdbSortOrder::VoteAverageDesc => "Rating".into(),
            TmdbSortOrder::ReleaseDateDesc => "Release Date".into(),
            TmdbSortOrder::RevenueDesc => "Box Office".into(),
        },
        TmdbEditorField::Genres => {
            if draft.spec.genres.is_empty() {
                "Any".into()
            } else {
                let options = tmdb_genres_for_media_type(draft.spec.media_type);
                let names: Vec<_> = draft
                    .spec
                    .genres
                    .iter()
                    .filter_map(|id| options.iter().find(|o| o.id == *id).map(|o| o.label))
                    .collect();
                if names.len() <= 2 {
                    names.join(", ")
                } else {
                    format!("{} selected", names.len())
                }
            }
        }
        TmdbEditorField::YearMin => draft
            .spec
            .year_min
            .map_or_else(|| "Any".into(), |y| y.to_string()),
        TmdbEditorField::YearMax => draft
            .spec
            .year_max
            .map_or_else(|| "Any".into(), |y| y.to_string()),
        TmdbEditorField::MinRating => draft
            .spec
            .min_rating
            .map_or_else(|| "Any".into(), |r| format!("★ {r:.1}+")),
        TmdbEditorField::MinVotes => draft
            .spec
            .min_votes
            .map_or_else(|| "Any".into(), |v| format!("{v}+")),
        TmdbEditorField::WatchProviders => {
            if draft.spec.watch_providers.is_empty() {
                "Any".into()
            } else {
                let names: Vec<_> = draft
                    .spec
                    .watch_providers
                    .iter()
                    .filter_map(|id| {
                        TMDB_WATCH_PROVIDERS
                            .iter()
                            .find(|o| o.id == *id)
                            .map(|o| o.label)
                    })
                    .collect();
                if names.len() <= 2 {
                    names.join(", ")
                } else {
                    format!("{} selected", names.len())
                }
            }
        }
        TmdbEditorField::Region => draft.spec.region.clone().unwrap_or_else(|| "Auto".into()),
        TmdbEditorField::Limit => format!("{} items", draft.spec.limit),
        TmdbEditorField::Save | TmdbEditorField::Cancel => String::new(),
    }
}

fn cycle_slice<T: PartialEq + Clone>(options: &[T], current: &T, forward: bool) -> T {
    let idx = options.iter().position(|item| item == current).unwrap_or(0);
    let next = if forward {
        (idx + 1) % options.len()
    } else {
        (idx + options.len() - 1) % options.len()
    };
    options[next].clone()
}

/// Canonical sample titles shared with the Linux demo fixtures (`demo.rs`):
/// one table describing the seven sample movies/shows used across the UI.
pub(crate) struct PreviewSample {
    // Only the Linux demo fixtures consume the TMDB id and overview text.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) tmdb_id: u64,
    pub(crate) title: &'static str,
    pub(crate) media_type: TmdbMediaType,
    pub(crate) year: u16,
    pub(crate) rating: f32,
    pub(crate) votes: u32,
    pub(crate) genre_ids: &'static [u32],
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) overview: &'static str,
    pub(crate) color_a: u32,
    pub(crate) color_b: u32,
}

pub(crate) const PREVIEW_SAMPLES: &[PreviewSample] = &[
    PreviewSample {
        tmdb_id: 693134,
        title: "Dune: Part Two",
        overview: "Paul Atreides unites with Chani and the Fremen while seeking revenge against the conspirators who destroyed his family.",
        media_type: TmdbMediaType::Movie,
        year: 2024,
        rating: 8.2,
        votes: 4800,
        genre_ids: &[878, 12, 18],
        color_a: 0x6e3a12,
        color_b: 0xc97d2a,
    },
    PreviewSample {
        tmdb_id: 335984,
        title: "Blade Runner 2049",
        overview: "A young blade runner's discovery of a long-buried secret leads him to track down former blade runner Rick Deckard.",
        media_type: TmdbMediaType::Movie,
        year: 2017,
        rating: 7.9,
        votes: 13200,
        genre_ids: &[878, 9648, 18],
        color_a: 0x124c66,
        color_b: 0x2898b2,
    },
    PreviewSample {
        tmdb_id: 872585,
        title: "Oppenheimer",
        overview: "The story of J. Robert Oppenheimer's role in the development of the atomic bomb during World War II.",
        media_type: TmdbMediaType::Movie,
        year: 2023,
        rating: 8.1,
        votes: 8900,
        genre_ids: &[18, 36],
        color_a: 0x882616,
        color_b: 0xd66224,
    },
    PreviewSample {
        tmdb_id: 157336,
        title: "Interstellar",
        overview: "A team of explorers travels through a wormhole in space in an attempt to ensure humanity's survival.",
        media_type: TmdbMediaType::Movie,
        year: 2014,
        rating: 8.4,
        votes: 34500,
        genre_ids: &[12, 18, 878],
        color_a: 0x142c60,
        color_b: 0x4476ba,
    },
    PreviewSample {
        tmdb_id: 126308,
        title: "Shōgun",
        overview: "In Japan in the year 1600, Lord Yoshii Toranaga fights for his life as his enemies on the Council of Regents unite against him.",
        media_type: TmdbMediaType::Tv,
        year: 2024,
        rating: 8.5,
        votes: 2100,
        genre_ids: &[18, 10768],
        color_a: 0x701822,
        color_b: 0xb03834,
    },
    PreviewSample {
        tmdb_id: 94997,
        title: "Pluto",
        overview: "When the world's seven most advanced robots and their human allies are murdered one by one, Inspector Gesicht discovers he is also in danger.",
        media_type: TmdbMediaType::Tv,
        year: 2023,
        rating: 8.1,
        votes: 620,
        genre_ids: &[16, 10765, 9648],
        color_a: 0x165448,
        color_b: 0x34a286,
    },
    PreviewSample {
        tmdb_id: 95396,
        title: "Dark Matter",
        overview: "A physicist is abducted into an alternate version of his life and must navigate a labyrinth of realities to return home.",
        media_type: TmdbMediaType::Tv,
        year: 2024,
        rating: 7.8,
        votes: 540,
        genre_ids: &[10765, 18],
        color_a: 0x38206c,
        color_b: 0x7448bc,
    },
];

fn tmdb_preview_samples(spec: &TmdbRowSpec) -> Vec<&'static PreviewSample> {
    let mut items: Vec<&PreviewSample> = PREVIEW_SAMPLES
        .iter()
        .filter(|item| match spec.media_type {
            TmdbMediaType::Movie => item.media_type == TmdbMediaType::Movie,
            TmdbMediaType::Tv => item.media_type == TmdbMediaType::Tv,
            TmdbMediaType::Mixed => true,
        })
        .collect();
    if spec.preset == TmdbPreset::Discover {
        items.retain(|item| {
            let genre_ok =
                spec.genres.is_empty() || spec.genres.iter().any(|g| item.genre_ids.contains(g));
            let min_y_ok = spec.year_min.is_none_or(|y| item.year >= y);
            let max_y_ok = spec.year_max.is_none_or(|y| item.year <= y);
            let rating_ok = spec.min_rating.is_none_or(|r| item.rating >= r);
            let votes_ok = spec.min_votes.is_none_or(|v| item.votes >= v);
            genre_ok && min_y_ok && max_y_ok && rating_ok && votes_ok
        });
        match spec.sort_order {
            TmdbSortOrder::VoteAverageDesc => {
                items.sort_by(|a, b| b.rating.total_cmp(&a.rating));
            }
            TmdbSortOrder::ReleaseDateDesc => {
                items.sort_by(|a, b| b.year.cmp(&a.year));
            }
            _ => {}
        }
    }
    items
}

#[cfg(test)]
mod tmdb_picker_tests {
    use std::borrow::Cow;

    use gpui::AppContext as _;
    use gpui_kit;
    use screenroom_core::settings::{
        SettingsModal, SettingsSection, SettingsSubView, SettingsTarget, TmdbEditorField,
    };

    use super::tmdb_genres_for_media_type;
    use crate::Home;

    /// Boots a headless `Home` window the way `open_home` does, so modal state
    /// and key dispatch behave like the real fixture. Returns the view plus a
    /// visual test context bound to the caller's `TestAppContext`.
    fn launch_home<'a>(
        cx: &'a mut gpui::TestAppContext,
    ) -> (gpui::Entity<Home>, &'a mut gpui::VisualTestContext) {
        cx.update(|app| {
            gpui_kit::init(app);
            crate::Theme::change(crate::ThemeMode::Dark, None, app);
            let manrope: &[&[u8]] = &[
                include_bytes!("../assets/manrope-400.ttf"),
                include_bytes!("../assets/manrope-500.ttf"),
                include_bytes!("../assets/manrope-600.ttf"),
                include_bytes!("../assets/manrope-700.ttf"),
            ];
            let _ = app
                .text_system()
                .add_fonts(manrope.iter().copied().map(Cow::Borrowed).collect());
            let _ = app
                .text_system()
                .add_fonts(vec![Cow::Borrowed(include_bytes!(
                    "../assets/instrument_serif.ttf"
                ))]);
        });
        let (home, cx) = cx.add_window_view(|window, cx| Home::new(window, cx));
        // open_home focuses the root focus handle after building the view;
        // key dispatch needs it focused.
        let focus = cx.update_entity(&home, |home, _| home.keyboard_focus.clone());
        cx.update(|window, app| focus.focus(window, app));
        (home, cx)
    }

    /// Opens Settings → Home Rows → the New TMDB Row editor, then the genre
    /// picker modal — the same flow as the TV report.
    fn open_genre_picker(cx: &mut gpui::VisualTestContext, home: &gpui::Entity<Home>) {
        home.update_in(cx, |home, window, cx| {
            home.open_settings(SettingsSection::HomeRows, true, cx);
            home.home_rows_activate_target(&SettingsTarget::AddTmdb, window, cx);
            assert!(
                matches!(
                    home.settings.sub_view,
                    Some(SettingsSubView::TmdbEditor { .. })
                ),
                "TMDB editor should be open"
            );
            home.home_rows_activate_target(
                &SettingsTarget::TmdbField(TmdbEditorField::Genres),
                window,
                cx,
            );
            assert!(
                matches!(home.settings.modal, Some(SettingsModal::TmdbPicker { .. })),
                "genre picker modal should be open"
            );
        });
    }

    /// TV report: with the genre picker open, OK on a genre pill toggles that
    /// pill, OK on "Done" closes the picker, and Back dismisses only the
    /// picker (the TMDB editor stays open).
    #[gpui::test]
    fn picker_responds_to_remote_ok_and_back(cx: &mut gpui::TestAppContext) {
        let (home, cx) = launch_home(cx);
        cx.update(|window, app| window.draw(app).clear(app));
        open_genre_picker(cx, &home);
        cx.update(|window, app| window.draw(app).clear(app));

        // Move to the second pill and press OK.
        cx.simulate_keystrokes("down enter");
        let (selected, genres, media_type) = cx.update_entity(&home, |home, _| {
            let selected = match home.settings.modal {
                Some(SettingsModal::TmdbPicker { selected, .. }) => selected,
                _ => panic!("genre picker should still be open"),
            };
            let genres = match &home.settings.sub_view {
                Some(SettingsSubView::TmdbEditor { draft, .. }) => draft.spec.genres.clone(),
                _ => panic!("TMDB editor should still be open"),
            };
            let media_type = match &home.settings.sub_view {
                Some(SettingsSubView::TmdbEditor { draft, .. }) => draft.spec.media_type,
                _ => unreachable!(),
            };
            (selected, genres, media_type)
        });
        let expected = tmdb_genres_for_media_type(media_type)[1].id;
        assert_eq!(selected, 1, "OK must not reset the picker selection");
        assert_eq!(genres, vec![expected], "OK must toggle the focused pill");

        // OK on "Done" closes the picker and keeps the editor open.
        cx.update_entity(&home, |home, _| {
            let count = match &home.settings.sub_view {
                Some(SettingsSubView::TmdbEditor { draft, .. }) => {
                    tmdb_genres_for_media_type(draft.spec.media_type).len()
                }
                _ => panic!("TMDB editor should still be open"),
            };
            if let Some(SettingsModal::TmdbPicker { selected, .. }) = home.settings.modal.as_mut() {
                *selected = count + 1; // index of the Done button
            }
        });
        cx.simulate_keystrokes("enter");
        let picker_state = cx.update_entity(&home, |home, _| {
            (
                home.settings.modal.is_some(),
                home.settings.sub_view.is_some(),
            )
        });
        assert!(!picker_state.0, "OK on Done must close the picker");
        assert!(picker_state.1, "Done must keep the TMDB editor open");

        // Back dismisses only the picker, not the whole editor.
        open_genre_picker(cx, &home);
        cx.simulate_keystrokes("escape");
        let back_state = cx.update_entity(&home, |home, _| {
            (
                home.settings.modal.is_some(),
                home.settings.sub_view.is_some(),
            )
        });
        assert!(!back_state.0, "Back must dismiss the picker");
        assert!(back_state.1, "Back must keep the TMDB editor open");
    }
}
