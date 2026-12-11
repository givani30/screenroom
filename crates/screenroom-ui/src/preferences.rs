//! User preferences: in-memory state, the host-facing snapshot format, and the
//! `Home` persistence entry points that push changes to the Android host.

use std::collections::{BTreeMap, BTreeSet};

use screenroom_core::{
    cache_policy::{DEFAULT_MEDIA_CACHE_MAX_BYTES, clamp_media_cache_limit},
    library::{LibraryState, MediaKey, WatchlistItem},
    rows::{
        DEFAULT_INITIAL_ROW, ROWS_SCHEMA_VERSION, RowDefinition, default_rows,
        ensure_favorites_row, ensure_watchlist_row_above_continue_watching, migrate_legacy_rows,
    },
    settings::GraphicsBackend,
    tv_listings::{CatalogKind, Listing},
};
use serde::{Deserialize, Serialize};

use crate::Home;

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeSettingAction {
    ChooseHome,
    Overlay,
    Accessibility,
}

#[derive(Clone, Debug)]
pub struct Preferences {
    pub completed_onboarding: bool,
    pub compact_ui: bool,
    pub clock24: bool,
    pub glow: bool,
    pub reduce_motion: bool,
    pub graphics_backend: GraphicsBackend,
    pub media_cache_bytes: u64,
    /// User-selected bound for the artwork disk cache (Settings > Home &
    /// System). Always kept clamped to the supported range.
    pub media_cache_max_bytes: u64,
    pub wallpaper: String,
    pub rows: Vec<RowDefinition>,
    pub preferred_initial_row: Option<String>,
    pub hidden_listings: BTreeMap<String, i64>,
    pub library: LibraryState,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            completed_onboarding: false,
            compact_ui: false,
            clock24: true,
            glow: true,
            reduce_motion: false,
            graphics_backend: GraphicsBackend::Auto,
            media_cache_bytes: 0,
            media_cache_max_bytes: DEFAULT_MEDIA_CACHE_MAX_BYTES,
            wallpaper: crate::wallpapers::DEFAULT_WALLPAPER_ID.to_owned(),
            rows: default_rows(),
            preferred_initial_row: Some(DEFAULT_INITIAL_ROW.to_owned()),
            hidden_listings: BTreeMap::new(),
            library: LibraryState::default(),
        }
    }
}

/// The preferences as they travel to the Android host (and any other JSON
/// persistence layer). Field defaults keep snapshots saved by older builds
/// loading cleanly: missing booleans fall back to their historical values and
/// unknown graphics backends fall back to `Auto`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn default_true() -> bool {
    true
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn default_media_cache_max_bytes() -> u64 {
    DEFAULT_MEDIA_CACHE_MAX_BYTES
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct StoredPreferences {
    #[serde(default = "default_true")]
    pub(crate) completed_onboarding: bool,
    pub(crate) compact_ui: bool,
    pub(crate) clock24: bool,
    pub(crate) glow: bool,
    pub(crate) reduce_motion: bool,
    pub(crate) graphics_backend: String,
    pub(crate) media_cache_bytes: u64,
    #[serde(default = "default_media_cache_max_bytes")]
    pub(crate) media_cache_max_bytes: u64,
    pub(crate) wallpaper: String,
    #[serde(default)]
    pub(crate) rows: Vec<RowDefinition>,
    pub(crate) preferred_initial_row: Option<String>,
    #[serde(default, skip_serializing)]
    pub(crate) hidden_rows: BTreeSet<String>,
    #[serde(default, skip_serializing)]
    pub(crate) discovery_row_order: Vec<String>,
    #[serde(default)]
    pub(crate) rows_schema_version: u32,
    pub(crate) hidden_listings: BTreeMap<String, i64>,
}

impl Default for StoredPreferences {
    fn default() -> Self {
        Self {
            completed_onboarding: false,
            compact_ui: false,
            clock24: true,
            glow: true,
            reduce_motion: false,
            graphics_backend: "auto".to_owned(),
            media_cache_bytes: 0,
            media_cache_max_bytes: DEFAULT_MEDIA_CACHE_MAX_BYTES,
            wallpaper: crate::wallpapers::DEFAULT_WALLPAPER_ID.to_owned(),
            rows: Vec::new(),
            preferred_initial_row: Some(DEFAULT_INITIAL_ROW.to_owned()),
            hidden_rows: BTreeSet::new(),
            discovery_row_order: Vec::new(),
            rows_schema_version: 0,
            hidden_listings: BTreeMap::new(),
        }
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl StoredPreferences {
    pub(crate) fn into_preferences(self) -> Preferences {
        let mut rows = if self.rows.is_empty() {
            if !self.hidden_rows.is_empty() || !self.discovery_row_order.is_empty() {
                migrate_legacy_rows(&self.hidden_rows, &self.discovery_row_order)
            } else {
                default_rows()
            }
        } else {
            let mut rows = self.rows;
            if self.rows_schema_version < ROWS_SCHEMA_VERSION {
                ensure_watchlist_row_above_continue_watching(&mut rows);
            }
            rows
        };
        ensure_favorites_row(&mut rows);
        let preferred_initial_row = match self.preferred_initial_row {
            Some(ref id) if id.trim().is_empty() => Some(DEFAULT_INITIAL_ROW.to_owned()),
            other => other,
        };
        Preferences {
            completed_onboarding: self.completed_onboarding,
            compact_ui: self.compact_ui,
            clock24: self.clock24,
            glow: self.glow,
            reduce_motion: self.reduce_motion,
            graphics_backend: GraphicsBackend::from_stored(&self.graphics_backend),
            media_cache_bytes: self.media_cache_bytes,
            media_cache_max_bytes: clamp_media_cache_limit(self.media_cache_max_bytes),
            wallpaper: self.wallpaper,
            rows,
            preferred_initial_row,
            hidden_listings: self.hidden_listings,
            library: LibraryState::default(),
        }
    }

    pub(crate) fn from_preferences(prefs: &Preferences) -> Self {
        Self {
            completed_onboarding: prefs.completed_onboarding,
            compact_ui: prefs.compact_ui,
            clock24: prefs.clock24,
            glow: prefs.glow,
            reduce_motion: prefs.reduce_motion,
            graphics_backend: prefs.graphics_backend.as_stored().to_owned(),
            media_cache_bytes: prefs.media_cache_bytes,
            media_cache_max_bytes: prefs.media_cache_max_bytes,
            wallpaper: prefs.wallpaper.clone(),
            rows: prefs.rows.clone(),
            preferred_initial_row: prefs.preferred_initial_row.clone(),
            hidden_rows: BTreeSet::new(),
            discovery_row_order: Vec::new(),
            rows_schema_version: ROWS_SCHEMA_VERSION,
            hidden_listings: prefs.hidden_listings.clone(),
        }
    }
}

/// Result of the Android SAF import flow, reported by the Kotlin host through
/// `nativeBackupImportFinished`. Distinguishing cancellation from failure keeps
/// a dismissed picker silent instead of showing a spurious error toast.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BackupImportOutcome {
    /// The user dismissed the picker; importing nothing is intended.
    Cancelled,
    /// No activity handles the document picker.
    NoPicker,
    /// The picked file could not be read.
    ReadFailed,
    /// The picked file's contents.
    Payload(String),
}

/// Outcome of the Android SAF backup export, reported by the Kotlin host.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BackupExportOutcome {
    /// The backup file was written.
    Saved,
    /// The user dismissed the create-document picker; exporting nothing is
    /// intended, so this stays silent.
    Cancelled,
    /// No activity handles the create-document picker.
    NoPicker,
    /// The picked location could not be written.
    WriteFailed,
}

impl Preferences {
    /// Serializes the full user state (preferences, Watchlist/hidden media,
    /// and pinned apps) into the backup JSON document. The preferences half
    /// goes through `StoredPreferences`, the same snapshot the Android host
    /// persists, so backup and device storage never drift apart.
    pub(crate) fn backup_payload(&self, favorites: &[String]) -> Result<String, String> {
        let created_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_millis() as i64)
            .unwrap_or(0);
        let backup = screenroom_core::backup::create_backup(
            created_at,
            (&StoredPreferences::from_preferences(self)).into(),
            self.library.clone(),
            favorites.to_vec(),
        );
        screenroom_core::backup::backup_to_json(&backup).map_err(|error| error.to_string())
    }

    /// Restores a backup document through the same migration path startup
    /// uses (`StoredPreferences::into_preferences`), then leaves the caller
    /// to persist the result. Returns the pinned-app order from the backup
    /// for the launcher, or a human-readable error for toast display.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn restored_from_backup(&mut self, payload: &str) -> Result<Vec<String>, String> {
        use screenroom_core::backup::BackupError;
        let backup = screenroom_core::backup::parse_backup(payload).map_err(|error| match error {
            BackupError::UnsupportedVersion { found, supported } => format!(
                "Backup schema version {found} is newer than this build supports (up to {supported}); update Screenroom, then import again"
            ),
            error => format!("Could not read backup: {error}"),
        })?;
        let stored: StoredPreferences = backup.preferences.into();
        let mut preferences = stored.into_preferences();
        preferences.library = backup.library;
        *self = preferences;
        Ok(backup.favorites)
    }

    pub fn is_listing_hidden(&self, id: &str, played: Option<i64>) -> bool {
        self.hidden_listings
            .get(id)
            .is_some_and(|&hidden_at| played.unwrap_or(0) <= hidden_at)
    }

    pub fn hide_listing(&mut self, id: String, played: Option<i64>) {
        self.hidden_listings.insert(id, played.unwrap_or(0));
    }

    pub fn restore_hidden_listings(&mut self) {
        self.hidden_listings.clear();
    }

    pub fn add_to_watchlist(&mut self, item: WatchlistItem) -> bool {
        self.library.add_to_watchlist(item)
    }

    pub fn remove_from_watchlist(&mut self, key: &MediaKey) -> bool {
        self.library.remove_from_watchlist(key)
    }

    pub fn is_in_watchlist(&self, key: &MediaKey) -> bool {
        self.library.is_in_watchlist(key)
    }

    pub fn is_listing_in_watchlist(
        &self,
        listing: &Listing,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> bool {
        self.library.is_listing_in_watchlist(listing, matched_tmdb)
    }

    pub fn hide_media(&mut self, key: MediaKey) -> bool {
        self.library.hide_media(key)
    }

    pub fn unhide_media(&mut self, key: &MediaKey) -> bool {
        self.library.unhide_media(key)
    }

    pub fn is_media_hidden(&self, key: &MediaKey) -> bool {
        self.library.is_media_hidden(key)
    }

    pub fn is_listing_media_hidden(
        &self,
        listing: &Listing,
        matched_tmdb: Option<(CatalogKind, u64)>,
    ) -> bool {
        self.library.is_listing_media_hidden(listing, matched_tmdb)
    }

    pub fn restore_hidden_media(&mut self) -> usize {
        self.library.restore_hidden_media()
    }

    pub fn hidden_media_count(&self) -> usize {
        self.library.hidden_media_count()
    }

    pub fn visible_watchlist<'a>(
        &'a self,
        is_package_installed: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a WatchlistItem> {
        self.library.visible_watchlist(is_package_installed)
    }
}

impl From<&StoredPreferences> for screenroom_core::backup::StoredPreferencesSnapshot {
    fn from(stored: &StoredPreferences) -> Self {
        Self {
            completed_onboarding: stored.completed_onboarding,
            compact_ui: stored.compact_ui,
            clock24: stored.clock24,
            glow: stored.glow,
            reduce_motion: stored.reduce_motion,
            graphics_backend: stored.graphics_backend.clone(),
            media_cache_bytes: stored.media_cache_bytes,
            media_cache_max_bytes: stored.media_cache_max_bytes,
            wallpaper: stored.wallpaper.clone(),
            rows: stored.rows.clone(),
            preferred_initial_row: stored.preferred_initial_row.clone(),
            hidden_rows: stored.hidden_rows.clone(),
            discovery_row_order: stored.discovery_row_order.clone(),
            rows_schema_version: stored.rows_schema_version,
            hidden_listings: stored.hidden_listings.clone(),
        }
    }
}

impl From<screenroom_core::backup::StoredPreferencesSnapshot> for StoredPreferences {
    fn from(snapshot: screenroom_core::backup::StoredPreferencesSnapshot) -> Self {
        Self {
            completed_onboarding: snapshot.completed_onboarding,
            compact_ui: snapshot.compact_ui,
            clock24: snapshot.clock24,
            glow: snapshot.glow,
            reduce_motion: snapshot.reduce_motion,
            graphics_backend: snapshot.graphics_backend,
            media_cache_bytes: snapshot.media_cache_bytes,
            media_cache_max_bytes: snapshot.media_cache_max_bytes,
            wallpaper: snapshot.wallpaper,
            rows: snapshot.rows,
            preferred_initial_row: snapshot.preferred_initial_row,
            hidden_rows: snapshot.hidden_rows,
            discovery_row_order: snapshot.discovery_row_order,
            rows_schema_version: snapshot.rows_schema_version,
            hidden_listings: snapshot.hidden_listings,
        }
    }
}

impl Home {
    pub(crate) fn finish_settings_change(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.sync_clock(cx);
        self.sync_wallpaper(cx);
        self.sync_shelves();
        #[cfg(target_os = "android")]
        self.ensure_nearby_tmdb_rows(false, window, cx);
        #[cfg(not(target_os = "android"))]
        let _ = window;
        cx.notify();
    }

    pub(crate) fn apply_preferences(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        #[cfg(target_os = "android")]
        crate::android::save_preferences(&self.preferences);
        self.finish_settings_change(window, cx);
    }

    pub(crate) fn apply_library(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        #[cfg(target_os = "android")]
        if let Ok(payload) = serde_json::to_string(&self.preferences.library) {
            cx.background_executor()
                .spawn(async move {
                    crate::android::save_library_payload(&payload);
                })
                .detach();
        }
        self.finish_settings_change(window, cx);
    }

    /// Settings > System: "Back up to file…". Serializes the snapshot and
    /// hands it to the Android host, which asks the user where to save it via
    /// the SAF create-document picker. The completion toast arrives through
    /// `HostEvent::BackupExported` once the host has written the file.
    pub(crate) fn begin_backup_export(&mut self, cx: &mut gpui::Context<Self>) {
        match self
            .preferences
            .backup_payload(self.launcher.favorite_ids())
        {
            Ok(payload) => {
                #[cfg(target_os = "android")]
                crate::android::begin_backup_export(&payload);
                #[cfg(not(target_os = "android"))]
                {
                    let _ = payload;
                    self.show_settings_toast("Backup & restore runs on the Android TV app", cx);
                }
            }
            Err(error) => self.show_settings_toast(format!("Could not build backup: {error}"), cx),
        }
    }

    /// Settings > System: "Restore from backup…". Opens the SAF open-document
    /// picker on Android; the picked file's contents come back through
    /// `HostEvent::BackupImported`.
    pub(crate) fn begin_backup_import(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "android")]
        {
            let _ = cx;
            crate::android::begin_backup_import();
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = cx;
            self.show_settings_toast("Backup & restore runs on the Android TV app", cx);
        }
    }

    /// Applies the result of the Android SAF import flow. A user cancellation
    /// stays silent; a missing picker and a read failure each get their own
    /// message. A successful read is applied by `restore_backup_state`.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn backup_import_finished(
        &mut self,
        outcome: crate::preferences::BackupImportOutcome,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let payload = match outcome {
            BackupImportOutcome::Cancelled => return,
            BackupImportOutcome::NoPicker => {
                self.show_settings_toast(
                    "No file picker is installed; install a documents app to import a backup",
                    cx,
                );
                return;
            }
            BackupImportOutcome::ReadFailed => {
                self.show_settings_toast("Could not read the selected backup file", cx);
                return;
            }
            BackupImportOutcome::Payload(payload) => payload,
        };
        // Capture the pre-restore cache bound before `restored_from_backup`
        // overwrites the live preferences with the backup's values.
        let previous_media_cache_max_bytes = self.preferences.media_cache_max_bytes;
        match self.preferences.restored_from_backup(&payload) {
            Err(error) => self.show_settings_toast(error, cx),
            Ok(favorites) => {
                self.restore_backup_state(favorites, previous_media_cache_max_bytes, window, cx)
            }
        }
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn restore_backup_state(
        &mut self,
        favorites: Vec<String>,
        // Underscore-prefixed so non-Android builds (which never enforce the
        // artwork cache) do not warn about the unused parameter.
        _previous_media_cache_max_bytes: u64,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.launcher.restore_favorites(favorites);
        #[cfg(target_os = "android")]
        {
            crate::android::save_preferences(&self.preferences);
            if let Ok(library_payload) = serde_json::to_string(&self.preferences.library) {
                cx.background_executor()
                    .spawn(async move {
                        crate::android::save_library_payload(&library_payload);
                    })
                    .detach();
            }
            crate::android::save_favorites(self.launcher.favorite_ids());
            // Restored rows may carry changed filters or row sets; drop the
            // catalog's cached row state so it re-queries instead of showing
            // pre-restore entries until its freshness window expires.
            self.catalog.invalidate_rows();
        }
        self.finish_settings_change(window, cx);
        // Keep the settings surface consistent with the restored state.
        let (wallpaper_id, _) = crate::wallpapers::set(&self.preferences.wallpaper);
        self.settings.wallpaper_index = crate::wallpapers::SETS
            .iter()
            .position(|(id, _)| *id == wallpaper_id)
            .unwrap_or(0);
        // If the restore shrank the media cache limit, enforce it right away
        // (the same behavior as the Settings cache-limit cycler), so the
        // restored bound is not just cosmetic until the next startup sweep.
        // Either way, re-measure the on-device cache size: the restore
        // overwrote the live `media_cache_bytes` readout with the source
        // device's value, so without a refresh Settings keeps showing that
        // stale number until the tab is re-entered.
        #[cfg(target_os = "android")]
        {
            let sweep = if self.preferences.media_cache_max_bytes < _previous_media_cache_max_bytes
            {
                let directory = crate::android::artwork_cache_dir();
                let max_bytes = self.preferences.media_cache_max_bytes;
                Some(cx.background_executor().spawn(async move {
                    crate::artwork::enforce_artwork_cache(
                        directory,
                        max_bytes,
                        screenroom_core::cache_policy::max_files_for_bytes(max_bytes),
                    )
                }))
            } else {
                None
            };
            cx.spawn(async move |home, cx| {
                if let Some(sweep) = sweep {
                    let _ = sweep.await;
                }
                let _ = home.update(cx, |home, cx| home.refresh_media_cache_size(cx));
            })
            .detach();
        }
        self.show_settings_toast("Backup restored", cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Preferences, StoredPreferences};
    use crate::wallpapers::DEFAULT_WALLPAPER_ID;
    use screenroom_core::rows::default_rows;
    use screenroom_core::settings::GraphicsBackend;

    #[test]
    fn stored_preferences_round_trip_and_default_backwards_compatible() {
        let mut prefs = Preferences::default();
        assert!(!prefs.reduce_motion);
        assert_eq!(prefs.graphics_backend, GraphicsBackend::Auto);

        prefs.reduce_motion = true;
        prefs.graphics_backend = GraphicsBackend::Vulkan;

        let stored = StoredPreferences::from_preferences(&prefs);
        assert_eq!(stored.graphics_backend, "vulkan");

        let json = serde_json::to_string(&stored).unwrap();
        let restored: StoredPreferences = serde_json::from_str(&json).unwrap();
        assert!(restored.reduce_motion);
        assert_eq!(restored.graphics_backend, "vulkan");
    }

    #[test]
    fn onboarding_flag_migrates_true_for_legacy_json_and_false_for_fresh_install() {
        let fresh = Preferences::default();
        assert!(!fresh.completed_onboarding);
        assert!(
            !StoredPreferences::default()
                .into_preferences()
                .completed_onboarding
        );

        let legacy = r#"{
            "compactUi": false,
            "clock24": true,
            "glow": true,
            "wallpaper": "earth"
        }"#;
        let migrated = serde_json::from_str::<StoredPreferences>(legacy)
            .unwrap()
            .into_preferences();
        assert!(migrated.completed_onboarding);

        let round_trip: StoredPreferences = serde_json::from_str(
            &serde_json::to_string(&StoredPreferences::from_preferences(&fresh)).unwrap(),
        )
        .unwrap();
        assert!(!round_trip.completed_onboarding);
    }

    #[test]
    fn legacy_stored_preferences_default_new_fields() {
        // A snapshot saved before Reduce Motion / Graphics Backend existed must
        // deserialize without the new fields and keep loading.
        let legacy = r#"{
            "compactUi": false,
            "clock24": true,
            "glow": true,
            "mediaCacheBytes": 0,
            "wallpaper": "earth",
            "preferredInitialRow": "favorites",
            "hiddenListings": {}
        }"#;
        let stored: StoredPreferences = serde_json::from_str(legacy).unwrap();
        assert!(!stored.reduce_motion);
        assert_eq!(stored.graphics_backend, "auto");
        assert_eq!(stored.wallpaper, DEFAULT_WALLPAPER_ID);

        let prefs = stored.into_preferences();
        assert!(!prefs.reduce_motion);
        assert_eq!(prefs.graphics_backend, GraphicsBackend::Auto);
        // The cache-limit field postdates this snapshot shape and must fall
        // back to the documented default instead of to 0.
        assert_eq!(
            prefs.media_cache_max_bytes,
            screenroom_core::cache_policy::DEFAULT_MEDIA_CACHE_MAX_BYTES
        );
        assert_eq!(prefs.rows.len(), default_rows().len());
    }

    #[test]
    fn hidden_listings_stay_hidden_until_played_advances_or_restored() {
        let mut prefs = Preferences::default();
        prefs.hide_listing("watch-next:1".into(), Some(1_000));
        assert!(prefs.is_listing_hidden("watch-next:1", Some(1_000)));
        assert!(prefs.is_listing_hidden("watch-next:1", Some(900)));
        assert!(prefs.is_listing_hidden("watch-next:1", None));
        assert!(!prefs.is_listing_hidden("watch-next:1", Some(2_000)));

        prefs.hide_listing("stremio:2".into(), None);
        assert!(prefs.is_listing_hidden("stremio:2", None));

        prefs.restore_hidden_listings();
        assert!(!prefs.is_listing_hidden("watch-next:1", Some(1_000)));
        assert!(!prefs.is_listing_hidden("stremio:2", None));
    }

    #[test]
    fn preferences_watchlist_and_hidden_media_helpers_delegate() {
        use screenroom_core::library::{MediaKey, WatchlistItem};
        use screenroom_core::tv_listings::CatalogKind;

        let mut prefs = Preferences::default();
        let key = MediaKey::tmdb(CatalogKind::Movie, 693134);
        assert!(prefs.add_to_watchlist(WatchlistItem::Tmdb {
            kind: CatalogKind::Movie,
            tmdb_id: 693134,
            title: "Dune: Part Two".into(),
            year: Some(2024),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            overview: None,
            saved_at: 1,
        }));
        assert!(prefs.is_in_watchlist(&key));
        assert_eq!(prefs.visible_watchlist(|_| true).count(), 1);

        assert!(prefs.hide_media(key.clone()));
        assert!(!prefs.is_in_watchlist(&key));
        assert!(prefs.is_media_hidden(&key));
        assert_eq!(prefs.hidden_media_count(), 1);

        assert!(prefs.unhide_media(&key));
        assert!(!prefs.is_media_hidden(&key));

        prefs.hide_media(key.clone());
        assert_eq!(prefs.restore_hidden_media(), 1);
        assert_eq!(prefs.hidden_media_count(), 0);
    }

    fn populated_preferences() -> Preferences {
        use screenroom_core::library::{MediaKey, WatchlistItem};
        use screenroom_core::tv_listings::CatalogKind;

        let mut prefs = Preferences {
            completed_onboarding: true,
            compact_ui: true,
            clock24: false,
            glow: false,
            reduce_motion: true,
            graphics_backend: GraphicsBackend::Vulkan,
            media_cache_bytes: 4_096,
            wallpaper: "aurora".to_owned(),
            preferred_initial_row: Some("favorites".to_owned()),
            ..Preferences::default()
        };
        prefs.hide_listing("watch-next:1".into(), Some(1_000));
        prefs.add_to_watchlist(WatchlistItem::Tmdb {
            kind: CatalogKind::Movie,
            tmdb_id: 693134,
            title: "Dune: Part Two".into(),
            year: Some(2024),
            backdrop_path: None,
            card_backdrop_path: None,
            poster_path: None,
            overview: None,
            saved_at: 1,
        });
        prefs.hide_media(MediaKey::youtube("Way9Dexny3w").unwrap());
        prefs
    }

    #[test]
    fn backup_snapshot_conversion_round_trips_stored_preferences() {
        let stored = StoredPreferences::from_preferences(&populated_preferences());

        // Straight JSON round-trip through the core backup snapshot type.
        let json = serde_json::to_string(&stored).unwrap();
        let snapshot: screenroom_core::backup::StoredPreferencesSnapshot =
            serde_json::from_str(&json).unwrap();
        let restored: StoredPreferences = snapshot.into();
        assert_eq!(restored.into_preferences().rows.len(), stored.rows.len());

        // The exhaustive From impls must agree with the serde view field for
        // field, so a new field cannot silently drop out of backups.
        let via_from: screenroom_core::backup::StoredPreferencesSnapshot = (&stored).into();
        assert_eq!(
            serde_json::to_value(&via_from).unwrap(),
            serde_json::to_value(&stored).unwrap()
        );
    }

    #[test]
    fn backup_payload_round_trips_everything_and_rejects_tampering() {
        use screenroom_core::backup::{BACKUP_SCHEMA_VERSION, parse_backup};

        let mut prefs = populated_preferences();
        let favorites = vec![
            "com.stremio.one".to_owned(),
            "org.smarttube.stable".to_owned(),
        ];
        let json = prefs.backup_payload(&favorites).unwrap();

        let backup = parse_backup(&json).unwrap();
        assert_eq!(backup.schema_version, BACKUP_SCHEMA_VERSION);
        assert_eq!(backup.favorites, favorites);
        assert_eq!(
            backup.preferences.hidden_listings.get("watch-next:1"),
            Some(&1_000)
        );
        assert_eq!(backup.preferences.graphics_backend, "vulkan");
        assert_eq!(backup.library.watchlist.len(), 1);
        assert_eq!(backup.library.hidden_media.len(), 1);

        // Restoring into a fresh state reproduces the original preferences
        // through the startup migration path.
        let mut restored = Preferences::default();
        let restored_favorites = restored.restored_from_backup(&json).unwrap();
        assert_eq!(restored_favorites, favorites);
        assert!(restored.completed_onboarding);
        assert_eq!(restored.graphics_backend, GraphicsBackend::Vulkan);
        assert_eq!(restored.wallpaper, "aurora");
        assert_eq!(restored.rows, prefs.rows);
        assert_eq!(restored.hidden_listings, prefs.hidden_listings);
        assert_eq!(restored.library, prefs.library);

        // A future schema version is reported as an actionable error instead
        // of silently applying nothing or corrupting state.
        let mut tampered: serde_json::Value = serde_json::from_str(&json).unwrap();
        tampered["schemaVersion"] = serde_json::json!(BACKUP_SCHEMA_VERSION + 1);
        let error = prefs
            .restored_from_backup(&tampered.to_string())
            .unwrap_err();
        assert!(
            error.contains("newer than this build"),
            "unexpected error: {error}"
        );
        // Failed imports leave the live preferences untouched.
        assert_eq!(prefs.graphics_backend, GraphicsBackend::Vulkan);
    }
}
