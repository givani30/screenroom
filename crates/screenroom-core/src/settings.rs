use std::collections::BTreeMap;

use crate::rows::{RowDefinition, TmdbRowSpec, reorder_row};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphicsBackend {
    #[default]
    Auto,
    Vulkan,
    Gles,
}

impl GraphicsBackend {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Vulkan, Self::Gles];

    pub fn from_stored(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "vulkan" => Self::Vulkan,
            "gles" | "opengl" | "opengl es" => Self::Gles,
            _ => Self::Auto,
        }
    }

    pub fn as_stored(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Gles => "gles",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Vulkan => "Vulkan",
            Self::Gles => "OpenGL ES",
        }
    }

    pub fn cycle(self, delta: i32) -> Self {
        let idx = Self::ALL
            .iter()
            .position(|candidate| *candidate == self)
            .unwrap_or(0) as i32;
        let len = Self::ALL.len() as i32;
        let next = (idx + delta).rem_euclid(len) as usize;
        Self::ALL[next]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingsSection {
    #[default]
    Appearance,
    HomeRows,
    Favorites,
    Sources,
    System,
    Credits,
}

impl SettingsSection {
    pub const ALL: [Self; 6] = [
        Self::Appearance,
        Self::HomeRows,
        Self::Favorites,
        Self::Sources,
        Self::System,
        Self::Credits,
    ];

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|candidate| *candidate == self)
            .unwrap_or(0)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::HomeRows => "Home Rows",
            Self::Favorites => "Favorites",
            Self::Sources => "Sources",
            Self::System => "Home & System",
            Self::Credits => "Credits",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Appearance => "Wallpaper, glow & density",
            Self::HomeRows => "Shelves, TMDB & channels",
            Self::Favorites => "Pinned Home apps & order",
            Self::Sources => "TMDB & TV listings",
            Self::System => "Launcher, override & advanced",
            Self::Credits => "Licenses & attribution",
        }
    }

    pub fn default_target(self) -> SettingsTarget {
        match self {
            Self::Appearance => SettingsTarget::WallpaperStrip,
            Self::HomeRows => SettingsTarget::AddTmdb,
            Self::Favorites => SettingsTarget::PinnedStrip,
            Self::Sources => SettingsTarget::RefreshCatalog,
            Self::System => SettingsTarget::DefaultHome,
            Self::Credits => SettingsTarget::CreditsTop,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsFocusZone {
    #[default]
    Rail,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmdbEditorField {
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenameModalFocus {
    #[default]
    Input,
    Save,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmdbPickerKind {
    Genres,
    WatchProviders,
}

#[derive(Clone, Debug)]
pub struct TmdbDraft {
    pub editing_row_id: Option<String>,
    pub spec: TmdbRowSpec,
    pub custom_title: Option<String>,
}

impl TmdbDraft {
    pub fn title(&self) -> String {
        self.custom_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.spec.suggested_title())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsTarget {
    // Appearance
    WallpaperStrip,
    AmbientGlow,
    CompactUi,
    Clock24,
    ReduceMotion,
    // Home Rows
    ActiveRow(String),
    AddWatchlist,
    AddWatchNext,
    AddFavorites,
    AddTmdb,
    Provider(String),
    RestoreHiddenListings,
    RestoreHiddenMedia,
    ResetRows,
    // Favorites
    PinnedStrip,
    InstalledApp(String),
    // Sources
    RefreshCatalog,
    ListingsPermission,
    SyncNow,
    SourcesRestoreHiddenMedia,
    // System
    DefaultHome,
    OverlayPermission,
    AccessibilityOverride,
    AndroidSettings,
    GraphicsBackend,
    ClearCache,
    // Credits
    CreditsTop,
    // Sub-views
    ProviderChannel(usize),
    TmdbField(TmdbEditorField),
}

#[derive(Clone, Debug)]
pub enum SettingsSubView {
    ProviderChannels {
        package_name: String,
        return_target: SettingsTarget,
    },
    TmdbEditor {
        draft: TmdbDraft,
        return_target: SettingsTarget,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsModal {
    RowOptions {
        row_id: String,
        selected: usize,
        return_target: SettingsTarget,
    },
    RenameRow {
        row_id: String,
        focus: RenameModalFocus,
        return_target: SettingsTarget,
    },
    TmdbTitle {
        focus: RenameModalFocus,
        return_target: SettingsTarget,
    },
    ResetConfirm {
        selected: usize,
        return_target: SettingsTarget,
    },
    TmdbPicker {
        kind: TmdbPickerKind,
        selected: usize,
        return_target: SettingsTarget,
    },
    PinnedAppOptions {
        app_id: String,
        selected: usize,
        return_target: SettingsTarget,
    },
}

impl SettingsModal {
    pub fn return_target(&self) -> &SettingsTarget {
        match self {
            Self::RowOptions { return_target, .. }
            | Self::RenameRow { return_target, .. }
            | Self::TmdbTitle { return_target, .. }
            | Self::ResetConfirm { return_target, .. }
            | Self::TmdbPicker { return_target, .. }
            | Self::PinnedAppOptions { return_target, .. } => return_target,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RowReorderMode {
    pub row_id: String,
    pub snapshot: Vec<RowDefinition>,
}

#[derive(Clone, Debug)]
pub struct FavoritesMoveMode {
    pub app_id: String,
    pub snapshot: Vec<String>,
}

/// The Back/Esc unwind steps for the two-pane settings surface, in the fixed
/// order the key handler applies them: active modal first, then an active
/// reorder/move session, then the drill-in sub-view, and finally the rail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsBackAction {
    ModalClosed,
    RowReorderReverted,
    FavoritesMoveReverted {
        app_id: String,
        snapshot: Vec<String>,
    },
    SubViewClosed,
    ReturnedToRail,
}

#[derive(Clone, Debug)]
pub struct SettingsState {
    pub section: SettingsSection,
    pub focus_zone: SettingsFocusZone,
    pub focus_target: SettingsTarget,
    pub section_focus_memory: BTreeMap<SettingsSection, SettingsTarget>,
    pub sub_view: Option<SettingsSubView>,
    pub modal: Option<SettingsModal>,
    pub row_reorder: Option<RowReorderMode>,
    pub fav_move: Option<FavoritesMoveMode>,
    pub wallpaper_index: usize,
    pub pinned_strip_index: usize,
    pub focused_app_id: Option<String>,
}

impl Default for SettingsState {
    fn default() -> Self {
        let mut section_focus_memory = BTreeMap::new();
        for section in SettingsSection::ALL {
            section_focus_memory.insert(section, section.default_target());
        }
        Self {
            section: SettingsSection::Appearance,
            focus_zone: SettingsFocusZone::Rail,
            focus_target: SettingsSection::Appearance.default_target(),
            section_focus_memory,
            sub_view: None,
            modal: None,
            row_reorder: None,
            fav_move: None,
            wallpaper_index: 0,
            pinned_strip_index: 0,
            focused_app_id: None,
        }
    }
}

impl SettingsState {
    pub fn select_section(&mut self, section: SettingsSection, enter_right: bool) -> bool {
        let changed = self.section != section || self.sub_view.is_some();
        self.section = section;
        self.sub_view = None;
        self.modal = None;
        self.row_reorder = None;
        self.fav_move = None;
        if enter_right {
            self.enter_right_pane();
        } else {
            self.focus_zone = SettingsFocusZone::Rail;
            self.focus_target = self
                .section_focus_memory
                .get(&section)
                .cloned()
                .unwrap_or_else(|| section.default_target());
        }
        changed
    }

    pub fn enter_right_pane(&mut self) {
        self.focus_zone = SettingsFocusZone::Right;
        self.focus_target = self
            .section_focus_memory
            .get(&self.section)
            .cloned()
            .unwrap_or_else(|| self.section.default_target());
    }

    pub fn return_to_rail(&mut self) {
        self.focus_zone = SettingsFocusZone::Rail;
    }

    pub fn move_rail(&mut self, delta: i32) -> bool {
        let current = self.section.index() as i32;
        let max_idx = (SettingsSection::ALL.len() - 1) as i32;
        let next = (current + delta).clamp(0, max_idx) as usize;
        let next_section = SettingsSection::ALL[next];
        if next_section == self.section && self.sub_view.is_none() {
            return false;
        }
        self.select_section(next_section, false)
    }

    pub fn move_vertical(&mut self, targets: &[SettingsTarget], delta: i32) {
        if targets.is_empty() {
            return;
        }
        let current = targets
            .iter()
            .position(|candidate| *candidate == self.focus_target);
        let next_idx = match current {
            Some(idx) => {
                let max_idx = (targets.len() - 1) as i32;
                (idx as i32 + delta).clamp(0, max_idx) as usize
            }
            None => 0,
        };
        let target = targets[next_idx].clone();
        self.focus_target = target.clone();
        self.remember_focus(target);
    }

    pub fn remember_focus(&mut self, target: SettingsTarget) {
        if self.sub_view.is_none() {
            self.section_focus_memory.insert(self.section, target);
        }
    }

    pub fn close_modal(&mut self) {
        if let Some(modal) = self.modal.take() {
            let ret = modal.return_target().clone();
            self.focus_zone = SettingsFocusZone::Right;
            self.focus_target = ret.clone();
            self.remember_focus(ret);
        }
    }

    pub fn close_sub_view(&mut self) {
        if let Some(sub_view) = self.sub_view.take() {
            let ret = match sub_view {
                SettingsSubView::ProviderChannels { return_target, .. }
                | SettingsSubView::TmdbEditor { return_target, .. } => return_target,
            };
            self.focus_zone = SettingsFocusZone::Right;
            self.focus_target = ret.clone();
            self.remember_focus(ret);
        }
    }

    pub fn enter_row_reorder(&mut self, row_id: String, rows: &[RowDefinition]) {
        self.modal = None;
        self.row_reorder = Some(RowReorderMode {
            row_id: row_id.clone(),
            snapshot: rows.to_vec(),
        });
        self.focus_zone = SettingsFocusZone::Right;
        let target = SettingsTarget::ActiveRow(row_id);
        self.focus_target = target.clone();
        self.remember_focus(target);
    }

    pub fn shift_reordering_row(&mut self, rows: &mut [RowDefinition], delta: i32) -> bool {
        let Some(mode) = self.row_reorder.as_ref() else {
            return false;
        };
        if delta == 0 {
            return false;
        }
        reorder_row(rows, &mode.row_id, delta > 0)
    }

    pub fn commit_row_reorder(&mut self) -> Option<String> {
        let mode = self.row_reorder.take()?;
        let target = SettingsTarget::ActiveRow(mode.row_id.clone());
        self.focus_zone = SettingsFocusZone::Right;
        self.focus_target = target.clone();
        self.remember_focus(target);
        Some(mode.row_id)
    }

    pub fn cancel_row_reorder(&mut self, rows: &mut Vec<RowDefinition>) -> bool {
        let Some(mode) = self.row_reorder.take() else {
            return false;
        };
        *rows = mode.snapshot;
        let target = SettingsTarget::ActiveRow(mode.row_id);
        self.focus_zone = SettingsFocusZone::Right;
        self.focus_target = target.clone();
        self.remember_focus(target);
        true
    }

    /// Runs one Back/Esc unwind step: modal → reorder/move session → sub-view →
    /// rail. Returns the step that was applied, or `None` when nothing was open
    /// (the rail's own Back pops the settings route and is the caller's job).
    pub fn back_step(&mut self, rows: &mut Vec<RowDefinition>) -> Option<SettingsBackAction> {
        if self.modal.is_some() {
            self.close_modal();
            return Some(SettingsBackAction::ModalClosed);
        }
        if self.row_reorder.is_some() {
            self.cancel_row_reorder(rows);
            return Some(SettingsBackAction::RowReorderReverted);
        }
        if self.fav_move.is_some() {
            let (app_id, snapshot) = self.cancel_fav_move()?;
            return Some(SettingsBackAction::FavoritesMoveReverted { app_id, snapshot });
        }
        if self.sub_view.is_some() {
            self.close_sub_view();
            return Some(SettingsBackAction::SubViewClosed);
        }
        if self.focus_zone == SettingsFocusZone::Right {
            self.focus_zone = SettingsFocusZone::Rail;
            return Some(SettingsBackAction::ReturnedToRail);
        }
        None
    }

    /// Moves a horizontal strip selection one step. `←` on the first tile hands
    /// focus back to the rail; `→` on the last tile and any other move clamps
    /// inside the strip. Returns the new selection, or `None` at a strip edge.
    pub fn move_strip(&mut self, index: usize, count: usize, forward: bool) -> Option<usize> {
        if forward {
            return (index + 1 < count).then_some(index + 1);
        }
        if index == 0 {
            self.return_to_rail();
            return None;
        }
        Some(index - 1)
    }

    pub fn enter_fav_move(&mut self, app_id: String, favorites: &[String]) {
        self.modal = None;
        self.fav_move = Some(FavoritesMoveMode {
            app_id: app_id.clone(),
            snapshot: favorites.to_vec(),
        });
        self.focused_app_id = Some(app_id);
        self.focus_zone = SettingsFocusZone::Right;
        self.focus_target = SettingsTarget::PinnedStrip;
        self.remember_focus(SettingsTarget::PinnedStrip);
    }

    pub fn commit_fav_move(&mut self) -> Option<String> {
        let mode = self.fav_move.take()?;
        self.focus_zone = SettingsFocusZone::Right;
        self.focus_target = SettingsTarget::PinnedStrip;
        self.remember_focus(SettingsTarget::PinnedStrip);
        Some(mode.app_id)
    }

    pub fn cancel_fav_move(&mut self) -> Option<(String, Vec<String>)> {
        let mode = self.fav_move.take()?;
        self.focus_zone = SettingsFocusZone::Right;
        self.focus_target = SettingsTarget::PinnedStrip;
        self.remember_focus(SettingsTarget::PinnedStrip);
        Some((mode.app_id, mode.snapshot))
    }

    pub fn reset_transients(&mut self) {
        self.modal = None;
        self.row_reorder = None;
        self.fav_move = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::default_rows;

    #[test]
    fn graphics_backend_parses_formats_and_cycles() {
        assert_eq!(GraphicsBackend::from_stored("auto"), GraphicsBackend::Auto);
        assert_eq!(
            GraphicsBackend::from_stored("Vulkan"),
            GraphicsBackend::Vulkan
        );
        assert_eq!(GraphicsBackend::from_stored("GLES"), GraphicsBackend::Gles);
        assert_eq!(
            GraphicsBackend::from_stored("OpenGL ES"),
            GraphicsBackend::Gles
        );
        assert_eq!(
            GraphicsBackend::from_stored("unknown"),
            GraphicsBackend::Auto
        );

        // Every stored spelling round-trips through the parser.
        for backend in GraphicsBackend::ALL {
            assert_eq!(GraphicsBackend::from_stored(backend.as_stored()), backend);
        }

        assert_eq!(GraphicsBackend::Auto.cycle(1), GraphicsBackend::Vulkan);
        assert_eq!(GraphicsBackend::Vulkan.cycle(1), GraphicsBackend::Gles);
        assert_eq!(GraphicsBackend::Gles.cycle(1), GraphicsBackend::Auto);
        assert_eq!(GraphicsBackend::Auto.cycle(-1), GraphicsBackend::Gles);
    }

    #[test]
    fn rail_and_right_pane_preserve_per_section_focus_memory() {
        let mut state = SettingsState::default();
        assert_eq!(state.focus_zone, SettingsFocusZone::Rail);
        assert_eq!(state.section, SettingsSection::Appearance);

        state.enter_right_pane();
        assert_eq!(state.focus_zone, SettingsFocusZone::Right);
        assert_eq!(state.focus_target, SettingsTarget::WallpaperStrip);

        let appearance_targets = vec![
            SettingsTarget::WallpaperStrip,
            SettingsTarget::AmbientGlow,
            SettingsTarget::CompactUi,
            SettingsTarget::Clock24,
            SettingsTarget::ReduceMotion,
        ];
        state.move_vertical(&appearance_targets, 2);
        assert_eq!(state.focus_target, SettingsTarget::CompactUi);

        state.return_to_rail();
        assert_eq!(state.focus_zone, SettingsFocusZone::Rail);
        assert!(state.move_rail(1));
        assert_eq!(state.section, SettingsSection::HomeRows);

        state.enter_right_pane();
        assert_eq!(state.focus_target, SettingsTarget::AddTmdb);

        state.return_to_rail();
        assert!(state.move_rail(-1));
        assert_eq!(state.section, SettingsSection::Appearance);
        state.enter_right_pane();
        assert_eq!(state.focus_target, SettingsTarget::CompactUi);
    }

    #[test]
    fn row_reorder_mode_shifts_commits_and_reverts_snapshot() {
        let mut rows = default_rows();
        let first_id = rows[0].id.clone();
        let second_id = rows[1].id.clone();
        let mut state = SettingsState::default();
        state.select_section(SettingsSection::HomeRows, true);

        state.enter_row_reorder(first_id.clone(), &rows);
        assert!(state.row_reorder.is_some());
        assert!(!state.shift_reordering_row(&mut rows, -1));
        assert!(state.shift_reordering_row(&mut rows, 1));
        assert_eq!(rows[0].id, second_id);
        assert_eq!(rows[1].id, first_id);

        assert!(state.cancel_row_reorder(&mut rows));
        assert!(state.row_reorder.is_none());
        assert_eq!(rows[0].id, first_id);
        assert_eq!(rows[1].id, second_id);
        assert_eq!(
            state.focus_target,
            SettingsTarget::ActiveRow(first_id.clone())
        );

        state.enter_row_reorder(first_id.clone(), &rows);
        assert!(state.shift_reordering_row(&mut rows, 1));
        assert_eq!(state.commit_row_reorder(), Some(first_id.clone()));
        assert_eq!(rows[1].id, first_id);
    }

    #[test]
    fn favorites_move_mode_and_modal_unwind_restore_exact_targets() {
        let mut state = SettingsState::default();
        state.select_section(SettingsSection::Favorites, true);
        let favorites = vec!["app.a".to_owned(), "app.b".to_owned(), "app.c".to_owned()];

        state.enter_fav_move("app.b".to_owned(), &favorites);
        assert!(state.fav_move.is_some());
        let (app_id, restored) = state.cancel_fav_move().unwrap();
        assert_eq!(app_id, "app.b");
        assert_eq!(restored, favorites);
        assert_eq!(state.focus_target, SettingsTarget::PinnedStrip);

        state.enter_fav_move("app.a".to_owned(), &favorites);
        assert_eq!(state.commit_fav_move(), Some("app.a".to_owned()));

        state.select_section(SettingsSection::HomeRows, true);
        let origin = SettingsTarget::ActiveRow("favorites".into());
        state.modal = Some(SettingsModal::RowOptions {
            row_id: "favorites".into(),
            selected: 0,
            return_target: origin.clone(),
        });
        state.close_modal();
        assert!(state.modal.is_none());
        assert_eq!(state.focus_target, origin);

        state.sub_view = Some(SettingsSubView::ProviderChannels {
            package_name: "com.stremio.one".into(),
            return_target: SettingsTarget::Provider("com.stremio.one".into()),
        });
        state.close_sub_view();
        assert!(state.sub_view.is_none());
        assert_eq!(
            state.focus_target,
            SettingsTarget::Provider("com.stremio.one".into())
        );
    }

    #[test]
    fn horizontal_strips_return_to_the_rail_only_from_the_first_tile() {
        let mut state = SettingsState::default();
        state.select_section(SettingsSection::Appearance, true);
        assert_eq!(state.focus_zone, SettingsFocusZone::Right);

        // ← on the first tile hands focus back to the rail.
        assert_eq!(state.move_strip(0, 6, false), None);
        assert_eq!(state.focus_zone, SettingsFocusZone::Rail);

        // From the rail again, → walks the strip with clamped edges.
        state.enter_right_pane();
        assert_eq!(state.move_strip(0, 6, true), Some(1));
        assert_eq!(state.move_strip(1, 6, true), Some(2));

        // → on the last tile stays put instead of exiting the strip.
        assert_eq!(state.move_strip(5, 6, true), None);
        assert_eq!(state.focus_zone, SettingsFocusZone::Right);

        // ← walks back, and on the first tile hands focus to the rail.
        assert_eq!(state.move_strip(2, 6, false), Some(1));
        assert_eq!(state.move_strip(0, 6, false), None);
        assert_eq!(state.focus_zone, SettingsFocusZone::Rail);

        // An empty strip also falls back to the rail on ←, and never moves.
        let mut favorites_state = SettingsState::default();
        favorites_state.select_section(SettingsSection::Favorites, true);
        assert_eq!(favorites_state.move_strip(0, 0, true), None);
        assert_eq!(favorites_state.move_strip(0, 0, false), None);
        assert_eq!(favorites_state.focus_zone, SettingsFocusZone::Rail);
    }

    #[test]
    fn back_unwinds_modal_then_reorder_then_move_then_subview_then_rail() {
        let mut rows = default_rows();
        let row_id = rows[0].id.clone();
        let mut state = SettingsState::default();
        state.select_section(SettingsSection::HomeRows, true);

        // With the right pane focused and nothing stacked, Back hands focus to
        // the rail; on the rail itself it pops the route (the caller's job).
        assert_eq!(
            state.back_step(&mut rows),
            Some(SettingsBackAction::ReturnedToRail)
        );
        assert_eq!(state.focus_zone, SettingsFocusZone::Rail);
        assert_eq!(state.back_step(&mut rows), None);

        state.enter_right_pane();

        // Stack every layer: modal above reorder above move above sub-view.
        // `enter_row_reorder` clears any modal, so the modal goes on last.
        state.enter_row_reorder(row_id.clone(), &rows);
        state.sub_view = Some(SettingsSubView::ProviderChannels {
            package_name: "com.stremio.one".into(),
            return_target: SettingsTarget::Provider("com.stremio.one".into()),
        });
        state.fav_move = Some(FavoritesMoveMode {
            app_id: "app.a".into(),
            snapshot: vec!["app.a".into(), "app.b".into()],
        });
        state.modal = Some(SettingsModal::RowOptions {
            row_id: row_id.clone(),
            selected: 0,
            return_target: SettingsTarget::ActiveRow(row_id.clone()),
        });

        // 1. modal closes first, restoring its return target.
        assert_eq!(
            state.back_step(&mut rows),
            Some(SettingsBackAction::ModalClosed)
        );
        assert!(state.modal.is_none());
        assert_eq!(
            state.focus_target,
            SettingsTarget::ActiveRow(row_id.clone())
        );

        // 2. reorder mode reverts next, restoring the snapshot rows.
        let snapshot_first = state
            .row_reorder
            .as_ref()
            .map(|mode| mode.snapshot[0].id.clone())
            .unwrap();
        state.shift_reordering_row(&mut rows, 1);

        assert!(matches!(
            state.back_step(&mut rows),
            Some(SettingsBackAction::RowReorderReverted)
        ));
        assert!(state.row_reorder.is_none());
        assert_eq!(rows[0].id, snapshot_first);

        // 3. favorites move mode reverts with its snapshot.
        let Some(SettingsBackAction::FavoritesMoveReverted { app_id, snapshot }) =
            state.back_step(&mut rows)
        else {
            panic!("expected FavoritesMoveReverted");
        };
        assert_eq!(app_id, "app.a");
        assert_eq!(snapshot, vec!["app.a".to_owned(), "app.b".to_owned()]);
        assert!(state.fav_move.is_none());

        // 4. the sub-view closes next, restoring its return target.
        assert_eq!(
            state.back_step(&mut rows),
            Some(SettingsBackAction::SubViewClosed)
        );
        assert!(state.sub_view.is_none());
        assert_eq!(
            state.focus_target,
            SettingsTarget::Provider("com.stremio.one".into())
        );

        // 5. then the right pane returns to the rail.
        assert_eq!(
            state.back_step(&mut rows),
            Some(SettingsBackAction::ReturnedToRail)
        );
        assert_eq!(state.focus_zone, SettingsFocusZone::Rail);

        // 6. and Back on the rail pops the settings route in the caller.
        assert_eq!(state.back_step(&mut rows), None);
    }
}
