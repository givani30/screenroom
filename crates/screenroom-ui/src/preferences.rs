//! User preferences: in-memory state, the host-facing snapshot format, and the
//! `Home` persistence entry points that push changes to the Android host.

use std::collections::{BTreeMap, BTreeSet};

use screenroom_core::{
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

impl Preferences {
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
}
