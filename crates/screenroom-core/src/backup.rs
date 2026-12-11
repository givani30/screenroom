//! Platform-independent backup/restore schema for Screenroom user state.
//!
//! A backup is a JSON document that captures everything a reinstall or TV
//! replacement would otherwise lose: the persisted preferences snapshot (the
//! same schema the Android host stores in SharedPreferences, mirrored by
//! `StoredPreferences` in `screenroom-ui`), the Watchlist/hidden-media
//! [`LibraryState`], and the pinned-app order. Parsing and schema-version
//! validation live here so every platform shares one code path; converting
//! between the snapshot and the live `Preferences` type stays in
//! `screenroom-ui` next to `StoredPreferences`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::library::LibraryState;
use crate::rows::RowDefinition;

/// Version of the backup envelope itself (`schemaVersion`). Bump whenever a
/// field's meaning changes in a way older builds cannot load; readers accept
/// any version at or below this one and reject newer files with a clear error.
pub const BACKUP_SCHEMA_VERSION: u32 = 1;

const APP_ID: &str = "screenroom";

fn default_true() -> bool {
    true
}

fn default_app_id() -> String {
    APP_ID.to_owned()
}

fn default_media_cache_max_bytes() -> u64 {
    crate::cache_policy::DEFAULT_MEDIA_CACHE_MAX_BYTES
}

/// The persisted preferences as they appear inside a backup file. This mirrors
/// `StoredPreferences` in `screenroom-ui` field for field (including the
/// legacy row keys that only deserialize); `screenroom-ui` converts between
/// the two with exhaustive `From` impls, so adding a field to either type
/// fails compilation until both sides are updated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredPreferencesSnapshot {
    #[serde(default = "default_true")]
    pub completed_onboarding: bool,
    pub compact_ui: bool,
    pub clock24: bool,
    pub glow: bool,
    pub reduce_motion: bool,
    pub graphics_backend: String,
    pub media_cache_bytes: u64,
    /// User-selected bound for the artwork disk cache; missing on backups
    /// saved by older builds, which default to the historical 48 MiB limit.
    #[serde(default = "default_media_cache_max_bytes")]
    pub media_cache_max_bytes: u64,
    pub wallpaper: String,
    #[serde(default)]
    pub rows: Vec<RowDefinition>,
    pub preferred_initial_row: Option<String>,
    #[serde(default, skip_serializing)]
    pub hidden_rows: BTreeSet<String>,
    #[serde(default, skip_serializing)]
    pub discovery_row_order: Vec<String>,
    #[serde(default)]
    pub rows_schema_version: u32,
    #[serde(default)]
    pub hidden_listings: BTreeMap<String, i64>,
}

impl Default for StoredPreferencesSnapshot {
    fn default() -> Self {
        Self {
            completed_onboarding: false,
            compact_ui: false,
            clock24: true,
            glow: true,
            reduce_motion: false,
            graphics_backend: "auto".to_owned(),
            media_cache_bytes: 0,
            media_cache_max_bytes: crate::cache_policy::DEFAULT_MEDIA_CACHE_MAX_BYTES,
            wallpaper: "earth".to_owned(),
            rows: Vec::new(),
            // Reuse the shared default so the snapshot default cannot drift
            // from what a fresh install uses (`StoredPreferences::default`).
            preferred_initial_row: Some(crate::rows::DEFAULT_INITIAL_ROW.to_owned()),
            hidden_rows: BTreeSet::new(),
            discovery_row_order: Vec::new(),
            rows_schema_version: 0,
            hidden_listings: BTreeMap::new(),
        }
    }
}

/// The full backup document. `schema_version` and `preferences` are required;
/// everything else defaults so backups from older builds keep loading.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub schema_version: u32,
    #[serde(default = "default_app_id")]
    pub app: String,
    #[serde(default)]
    pub created_at: i64,
    pub preferences: StoredPreferencesSnapshot,
    #[serde(default)]
    pub library: LibraryState,
    /// Pinned-app order (the `pins` SharedPreferences key), newest first.
    #[serde(default)]
    pub favorites: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupError {
    /// The file is not valid JSON, not a Screenroom backup, or missing
    /// required fields.
    Invalid(String),
    /// The file parsed but its `schemaVersion` is newer than this build
    /// understands. `supported` is what this build can read.
    UnsupportedVersion { found: u32, supported: u32 },
    /// The JSON parsed as a document but not as the backup schema.
    Schema(String),
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => write!(f, "not a valid Screenroom backup: {message}"),
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "backup schema version {found} is newer than this build supports (up to {supported}); update Screenroom first"
            ),
            Self::Schema(message) => write!(f, "backup has unexpected contents: {message}"),
        }
    }
}

impl std::error::Error for BackupError {}

/// Builds a backup document at the current schema version.
pub fn create_backup(
    created_at: i64,
    preferences: StoredPreferencesSnapshot,
    library: LibraryState,
    favorites: Vec<String>,
) -> BackupFile {
    BackupFile {
        schema_version: BACKUP_SCHEMA_VERSION,
        app: APP_ID.to_owned(),
        created_at,
        preferences,
        library,
        favorites,
    }
}

/// Validates and parses a backup document. Newer schema versions are rejected
/// before field parsing so the user gets a clear "update first" message
/// instead of a pile of unknown-field errors; older versions load with
/// defaults for fields their build did not write.
pub fn parse_backup(json: &str) -> Result<BackupFile, BackupError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|error| BackupError::Invalid(error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| BackupError::Invalid("document is not a JSON object".to_owned()))?;
    let version = object
        .get("schemaVersion")
        .ok_or_else(|| BackupError::Invalid("missing schemaVersion".to_owned()))?;
    let version = version
        .as_u64()
        .ok_or_else(|| BackupError::Invalid("schemaVersion is not a number".to_owned()))?;
    if version > u64::from(BACKUP_SCHEMA_VERSION) {
        return Err(BackupError::UnsupportedVersion {
            found: u32::try_from(version).unwrap_or(u32::MAX),
            supported: BACKUP_SCHEMA_VERSION,
        });
    }
    if !object.contains_key("preferences") {
        return Err(BackupError::Invalid("missing preferences".to_owned()));
    }
    let backup: BackupFile =
        serde_json::from_value(value).map_err(|error| BackupError::Schema(error.to_string()))?;
    if backup.app != APP_ID {
        return Err(BackupError::Invalid(format!(
            "expected app \"{}\", found {:?}",
            APP_ID, backup.app
        )));
    }
    Ok(backup)
}

/// Serializes a backup document to pretty-printed JSON for export.
pub fn backup_to_json(backup: &BackupFile) -> Result<String, BackupError> {
    serde_json::to_string_pretty(backup).map_err(|error| BackupError::Schema(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{MediaKey, WatchlistItem};
    use crate::rows::default_rows;
    use crate::tv_listings::CatalogKind;

    fn sample_snapshot() -> StoredPreferencesSnapshot {
        let mut snapshot = StoredPreferencesSnapshot {
            rows: default_rows(),
            rows_schema_version: crate::rows::ROWS_SCHEMA_VERSION,
            ..StoredPreferencesSnapshot::default()
        };
        snapshot.completed_onboarding = true;
        snapshot.compact_ui = true;
        snapshot.clock24 = false;
        snapshot.reduce_motion = true;
        snapshot.graphics_backend = "vulkan".to_owned();
        snapshot.media_cache_bytes = 4_096;
        snapshot.media_cache_max_bytes = 96 * 1024 * 1024;
        snapshot.wallpaper = "aurora".to_owned();
        snapshot.preferred_initial_row = Some("favorites".to_owned());
        snapshot
            .hidden_listings
            .insert("watch-next:1".to_owned(), 1_000);
        snapshot
    }

    fn sample_library() -> LibraryState {
        let mut library = LibraryState::default();
        library.add_to_watchlist(WatchlistItem::Tmdb {
            kind: CatalogKind::Movie,
            tmdb_id: 693134,
            title: "Dune: Part Two".to_owned(),
            year: Some(2024),
            backdrop_path: Some("/backdrop.jpg".to_owned()),
            card_backdrop_path: None,
            poster_path: None,
            overview: None,
            saved_at: 42,
        });
        library.hide_media(MediaKey::youtube("Way9Dexny3w").unwrap());
        library
    }

    #[test]
    fn backup_round_trip_preserves_the_full_snapshot() {
        let backup = create_backup(
            1_700_000_000_000,
            sample_snapshot(),
            sample_library(),
            vec![
                "com.stremio.one".to_owned(),
                "org.smarttube.stable".to_owned(),
            ],
        );
        assert_eq!(backup.schema_version, BACKUP_SCHEMA_VERSION);
        assert_eq!(backup.app, "screenroom");

        let json = backup_to_json(&backup).unwrap();
        let parsed = parse_backup(&json).unwrap();
        assert_eq!(parsed, backup);

        // The JSON uses the same camelCase spelling as the device persistence
        // layer, so the file is human-auditable and diff-stable.
        assert!(json.contains("\"schemaVersion\": 1"));
        assert!(json.contains("\"hiddenListings\""));
        assert!(json.contains("\"watchlist\""));
        assert!(json.contains("\"favorites\""));
    }

    #[test]
    fn backup_rejects_newer_schema_version_before_field_parsing() {
        let json = r#"{
            "schemaVersion": 999,
            "app": "screenroom",
            "preferences": { "compactUi": false }
        }"#;
        let error = parse_backup(json).unwrap_err();
        assert_eq!(
            error,
            BackupError::UnsupportedVersion {
                found: 999,
                supported: BACKUP_SCHEMA_VERSION
            }
        );
        let message = error.to_string();
        assert!(
            message.contains("999"),
            "message should name the found version: {message}"
        );
        assert!(
            message.contains("update"),
            "message should tell the user what to do: {message}"
        );
    }

    #[test]
    fn backup_rejects_garbage_missing_fields_and_foreign_apps() {
        assert!(matches!(
            parse_backup("not json at all"),
            Err(BackupError::Invalid(_))
        ));
        assert!(matches!(
            parse_backup("[1, 2, 3]"),
            Err(BackupError::Invalid(_))
        ));
        // A valid JSON object without the envelope fields must not be treated
        // as an empty-but-valid backup.
        assert!(matches!(
            parse_backup(r#"{"compactUi": false}"#),
            Err(BackupError::Invalid(_))
        ));
        assert!(matches!(
            parse_backup(r#"{"schemaVersion": 1}"#),
            Err(BackupError::Invalid(_))
        ));
        assert!(matches!(
            parse_backup(r#"{"schemaVersion": 1, "app": "other-launcher", "preferences": {}}"#),
            Err(BackupError::Invalid(_))
        ));
    }

    #[test]
    fn older_schema_version_loads_with_defaults_for_missing_fields() {
        // A hypothetical version-0 backup without favorites/library keys must
        // still restore its preferences instead of failing outright.
        let json = r#"{
            "schemaVersion": 0,
            "app": "screenroom",
            "createdAt": 1234567890,
            "preferences": {
                "completedOnboarding": true,
                "compactUi": true,
                "clock24": true,
                "glow": false,
                "reduceMotion": false,
                "graphicsBackend": "gles",
                "mediaCacheBytes": 0,
                "wallpaper": "earth",
                "preferredInitialRow": "favorites",
                "hiddenListings": {"stremio:2": 7}
            }
        }"#;
        let parsed = parse_backup(json).unwrap();
        assert_eq!(parsed.schema_version, 0);
        assert!(parsed.preferences.completed_onboarding);
        assert_eq!(parsed.preferences.graphics_backend, "gles");
        assert_eq!(
            parsed.preferences.hidden_listings.get("stremio:2"),
            Some(&7)
        );
        assert!(parsed.library.watchlist.is_empty());
        assert!(parsed.favorites.is_empty());
    }

    #[test]
    fn empty_backup_round_trips_through_fresh_install_shape() {
        let backup = create_backup(
            0,
            StoredPreferencesSnapshot::default(),
            LibraryState::default(),
            Vec::new(),
        );
        let json = backup_to_json(&backup).unwrap();
        let parsed = parse_backup(&json).unwrap();
        assert_eq!(parsed, backup);
    }

    /// Pins the snapshot default initial row to the shared
    /// `DEFAULT_INITIAL_ROW`, so the backup-schema default cannot drift from
    /// what a fresh install uses (`StoredPreferences::default` in
    /// `screenroom-ui`).
    #[test]
    fn snapshot_default_initial_row_matches_core_default() {
        assert_eq!(
            StoredPreferencesSnapshot::default()
                .preferred_initial_row
                .as_deref(),
            Some(crate::rows::DEFAULT_INITIAL_ROW)
        );
    }
}
