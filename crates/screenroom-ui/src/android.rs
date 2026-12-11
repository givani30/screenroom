use std::{
    collections::BTreeMap,
    io::Cursor,
    sync::{Arc, LazyLock},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{Image, ImageFormat, RenderImage};
use gpui_mobile::android::jni::{activity, with_env};
use jni::{jni_sig, jni_str, objects::JValue};
use screenroom_core::launcher::TvApp;
use screenroom_core::tv_listings::{Listing, ListingsSnapshot, ParsedListings};
use serde::Deserialize;

pub enum HostEvent {
    Home,
    AllApps,
    Search,
    PackagesChanged,
    ListingsChanged,
    /// The host finished the backup export. Cancellation stays silent; a
    /// missing picker and a write failure each get their own message.
    BackupExported(crate::preferences::BackupExportOutcome),
    /// The host finished the backup import. Cancellation stays silent; a
    /// missing picker and a read failure each get their own message.
    BackupImported(crate::preferences::BackupImportOutcome),
}

/// Status codes the Kotlin host reports with `nativeBackupExportFinished` and
/// `nativeBackupImportFinished`. Mirrored in `HomeActivity.kt`'s companion
/// object; a nonzero status is a failure.
pub(crate) const BACKUP_STATUS_CANCELLED: i32 = 0;
pub(crate) const BACKUP_STATUS_NO_PICKER: i32 = 1;
/// Read (import) or write (export) failed.
pub(crate) const BACKUP_STATUS_IO_FAILED: i32 = 2;
pub(crate) const BACKUP_STATUS_OK: i32 = 3;

static HOST_EVENTS: LazyLock<(
    async_channel::Sender<HostEvent>,
    async_channel::Receiver<HostEvent>,
)> = LazyLock::new(async_channel::unbounded);

pub fn host_events() -> async_channel::Receiver<HostEvent> {
    HOST_EVENTS.1.clone()
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativeHomeRequested(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
) {
    let _ = HOST_EVENTS.0.try_send(HostEvent::Home);
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativeAllAppsRequested(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
) {
    let _ = HOST_EVENTS.0.try_send(HostEvent::AllApps);
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativeSearchRequested(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
) {
    let _ = HOST_EVENTS.0.try_send(HostEvent::Search);
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativePackagesChanged(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
) {
    let _ = HOST_EVENTS.0.try_send(HostEvent::PackagesChanged);
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativeListingsChanged(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
) {
    let _ = HOST_EVENTS.0.try_send(HostEvent::ListingsChanged);
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativeBackupExportFinished(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
    status: jni::sys::jint,
) {
    let outcome = match status {
        BACKUP_STATUS_CANCELLED => crate::preferences::BackupExportOutcome::Cancelled,
        BACKUP_STATUS_NO_PICKER => crate::preferences::BackupExportOutcome::NoPicker,
        BACKUP_STATUS_IO_FAILED => crate::preferences::BackupExportOutcome::WriteFailed,
        BACKUP_STATUS_OK => crate::preferences::BackupExportOutcome::Saved,
        // Unknown status codes are failures we cannot classify; reporting
        // them as Saved would silently mask lost backups.
        _ => crate::preferences::BackupExportOutcome::WriteFailed,
    };
    let _ = HOST_EVENTS.0.try_send(HostEvent::BackupExported(outcome));
}

#[unsafe(no_mangle)]
extern "system" fn Java_local_screenroom_HomeActivity_nativeBackupImportFinished(
    _env: *mut std::ffi::c_void,
    _activity: *mut std::ffi::c_void,
    status: jni::sys::jint,
    payload: jni::sys::jstring,
) {
    let payload = with_env(|env| {
        if payload.is_null() {
            return Ok(None);
        }
        // The jstring is a caller-owned JNI argument; ManuallyDrop stops
        // `JString`'s Drop (DeleteLocalRef) from deleting a reference the
        // host's calling frame still owns.
        let string =
            std::mem::ManuallyDrop::new(unsafe { jni::objects::JString::from_raw(env, payload) });
        Ok(Some(
            string
                .try_to_string(env)
                .map_err(|error| error.to_string())?,
        ))
    });
    let outcome = match payload {
        Ok(Some(payload)) => crate::preferences::BackupImportOutcome::Payload(payload),
        // The jstring was present but could not be read even though the
        // host reported OK; that is a read failure, not a cancellation.
        Err(_) => crate::preferences::BackupImportOutcome::ReadFailed,
        Ok(None) => match status {
            BACKUP_STATUS_NO_PICKER => crate::preferences::BackupImportOutcome::NoPicker,
            BACKUP_STATUS_IO_FAILED => crate::preferences::BackupImportOutcome::ReadFailed,
            _ => crate::preferences::BackupImportOutcome::Cancelled,
        },
    };
    let _ = HOST_EVENTS.0.try_send(HostEvent::BackupImported(outcome));
}

#[derive(Deserialize)]
struct ReportedApp {
    id: String,
    label: String,
    artwork: Option<String>,
    banner: bool,
}

#[derive(Deserialize)]
struct LauncherSnapshot {
    apps: Vec<ReportedApp>,
    favorites: Option<Vec<String>>,
    settings: crate::preferences::StoredPreferences,
}

pub struct Snapshot {
    pub apps: Vec<TvApp>,
    pub artwork: BTreeMap<String, crate::AppArtwork>,
    pub favorites: Option<Vec<String>>,
    pub settings: crate::preferences::Preferences,
}

pub fn launcher_snapshot() -> Result<Snapshot, String> {
    let payload = read_string(jni_str!("launcherSnapshot"))?;
    let snapshot: LauncherSnapshot =
        serde_json::from_str(&payload).map_err(|error| error.to_string())?;
    let mut apps = Vec::with_capacity(snapshot.apps.len());
    let mut artwork = BTreeMap::new();
    for app in snapshot.apps {
        if let Some(encoded) = app.artwork
            && let Ok(bytes) = STANDARD.decode(encoded)
        {
            let format = if app.banner {
                ImageFormat::Jpeg
            } else {
                ImageFormat::Png
            };
            let (banner_focused, banner_unfocused) = if app.banner {
                bake_app_banner(&bytes)
            } else {
                (None, None)
            };
            artwork.insert(
                app.id.clone(),
                crate::AppArtwork {
                    image: Arc::new(Image::from_bytes(format, bytes)),
                    banner: app.banner,
                    banner_focused,
                    banner_unfocused,
                },
            );
        }
        apps.push(TvApp {
            id: app.id,
            label: app.label,
        });
    }
    apps.sort_by_cached_key(|app| (app.label.to_lowercase(), app.id.clone()));
    let mut settings = snapshot.settings.into_preferences();
    settings.library =
        serde_json::from_str(&read_string(jni_str!("librarySnapshot"))?).unwrap_or_default();
    Ok(Snapshot {
        apps,
        artwork,
        favorites: snapshot.favorites,
        settings,
    })
}

fn bake_app_banner(bytes: &[u8]) -> (Option<Arc<RenderImage>>, Option<Arc<RenderImage>>) {
    let Ok(reader) = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format() else {
        return (None, None);
    };
    let Ok(decoded) = reader.decode() else {
        return (None, None);
    };
    let mut focused = decoded.into_rgba8();
    crate::artwork::swap_bgra(&mut focused);
    let (width, height) = focused.dimensions();
    let mut unfocused = focused.clone();
    crate::tile_bake::bake_app_banner_bgra(focused.as_mut(), width, height, 0.0);
    crate::tile_bake::bake_app_banner_bgra(
        unfocused.as_mut(),
        width,
        height,
        crate::layout::APP_BANNER_UNFOCUSED_VEIL_ALPHA,
    );
    (
        Some(crate::artwork::render_image(focused)),
        Some(crate::artwork::render_image(unfocused)),
    )
}

pub enum ListingsResult {
    Available(ParsedListings),
    PermissionDenied,
}

pub fn tv_listings() -> Result<ListingsResult, String> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Payload {
        Available(ListingsSnapshot),
        Permission { denied: bool },
    }

    match serde_json::from_str::<Payload>(&read_string(jni_str!("tvListingsSnapshot"))?)
        .map_err(|error| error.to_string())?
    {
        Payload::Available(snapshot) => Ok(ListingsResult::Available(snapshot.into_parsed())),
        Payload::Permission { denied: true } => Ok(ListingsResult::PermissionDenied),
        Payload::Permission { denied: false } => Err("Invalid TV listings response".into()),
    }
}

pub fn configure_graphics_backend() {
    use gpui_wgpu::AndroidGraphicsBackend;
    let backend = match read_string(jni_str!("requestedGraphicsBackend")).as_deref() {
        Ok("vulkan") => AndroidGraphicsBackend::Vulkan,
        Ok("gles") => AndroidGraphicsBackend::Gles,
        _ => AndroidGraphicsBackend::Auto,
    };
    gpui_wgpu::set_android_graphics_backend(backend);
}

fn read_string(method: &jni::strings::JNIStr) -> Result<String, String> {
    with_env(|env| {
        let activity = activity(env)?;
        let value = env
            .call_method(&activity, method, jni_sig!("()Ljava/lang/String;"), &[])
            .and_then(|result| result.l())
            .map_err(|error| error.to_string())?;
        let string = env
            .cast_local::<jni::objects::JString>(value)
            .map_err(|error| error.to_string())?;
        string.try_to_string(env).map_err(|error| error.to_string())
    })
}

pub fn open_settings() {
    send_action(jni_str!("openSystemSettings"));
}

pub fn consume_pending_all_apps() -> bool {
    with_env(|env| {
        let activity = activity(env)?;
        env.call_method(
            &activity,
            jni_str!("consumePendingAllApps"),
            jni_sig!("()Z"),
            &[],
        )
        .and_then(|result| result.z())
        .map_err(|error| error.to_string())
    })
    .unwrap_or(false)
}

pub fn request_listings_permission() {
    send_action(jni_str!("requestListingsPermission"));
}

fn send_action(method: &jni::strings::JNIStr) {
    let result = with_env(|env| {
        let activity = activity(env)?;
        env.call_method(&activity, method, jni_sig!("()V"), &[])
            .map_err(|error| error.to_string())?;
        Ok(())
    });
    if let Err(error) = result {
        log::error!("Android launcher action failed: {error}");
    }
}

pub fn launch_listing(listing: &Listing) {
    let Some(link) = &listing.intent else {
        launch_app(&listing.package);
        return;
    };
    if let Err(error) = with_env(|env| {
        let activity = activity(env)?;
        let package = env
            .new_string(&listing.package)
            .map_err(|error| error.to_string())?;
        let link = env.new_string(link).map_err(|error| error.to_string())?;
        env.call_method(
            &activity,
            jni_str!("launchListing"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(&package), JValue::Object(&link)],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    }) {
        log::error!("Could not open TV listing: {error}");
    }
}

pub fn launch_app(id: &str) {
    send_string(jni_str!("launchApp"), id);
}

pub fn save_favorites(ids: &[String]) {
    send_string(jni_str!("saveFavorites"), &ids.join(","));
}

fn send_string(method: &jni::strings::JNIStr, value: &str) {
    let result = with_env(|env| {
        let activity = activity(env)?;
        let string = env.new_string(value).map_err(|error| error.to_string())?;
        env.call_method(
            &activity,
            method,
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&string)],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    });
    if let Err(error) = result {
        log::error!("Android launcher bridge failed: {error}");
    }
}

pub fn catalog_options() -> Result<String, String> {
    read_string(jni_str!("catalogOptions"))
}

pub fn open_stremio(kind: &str, imdb: &str) {
    if let Err(error) = with_env(|env| {
        let activity = activity(env)?;
        let kind = env.new_string(kind).map_err(|error| error.to_string())?;
        let imdb = env.new_string(imdb).map_err(|error| error.to_string())?;
        env.call_method(
            &activity,
            jni_str!("openStremio"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(&kind), JValue::Object(&imdb)],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    }) {
        log::error!("Could not open Stremio: {error}");
    }
}

pub fn launch_trailer(youtube_key: &str) {
    if !screenroom_core::details::is_valid_youtube_key(youtube_key) {
        return;
    }
    if let Err(error) = with_env(|env| {
        let activity = activity(env)?;
        let key = env
            .new_string(youtube_key)
            .map_err(|error| error.to_string())?;
        env.call_method(
            &activity,
            jni_str!("launchTrailer"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&key)],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    }) {
        log::error!("Could not launch trailer: {error}");
    }
}

static LIBRARY_SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn save_preferences(settings: &crate::preferences::Preferences) {
    match serde_json::to_string(&crate::preferences::StoredPreferences::from_preferences(
        settings,
    )) {
        Ok(payload) => send_string(jni_str!("saveLauncherSettings"), &payload),
        Err(error) => log::error!("Could not encode launcher settings: {error}"),
    }
}

pub fn save_library_payload(payload: &str) {
    let _guard = LIBRARY_SAVE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    send_string(jni_str!("saveLibrarySnapshot"), payload);
}

/// Hands a serialized backup document to the host, which asks the user where
/// to save it via the SAF create-document picker and reports the outcome
/// through `HostEvent::BackupExported`.
pub fn begin_backup_export(payload: &str) {
    send_string(jni_str!("beginBackupExport"), payload);
}

/// Asks the host to open the SAF open-document picker for a backup JSON file;
/// the contents arrive through `HostEvent::BackupImported`.
pub fn begin_backup_import() {
    send_action(jni_str!("beginBackupImport"));
}

pub fn clear_media_cache() -> bool {
    match with_env(|env| {
        let activity = activity(env)?;
        env.call_method(&activity, jni_str!("clearMediaCache"), jni_sig!("()Z"), &[])
            .and_then(|result| result.z())
            .map_err(|error| error.to_string())
    }) {
        Ok(cleared) => cleared,
        Err(error) => {
            log::error!("Could not clear media cache: {error}");
            false
        }
    }
}

pub fn media_cache_size() -> u64 {
    with_env(|env| {
        let activity = activity(env)?;
        env.call_method(&activity, jni_str!("mediaCacheSize"), jni_sig!("()J"), &[])
            .and_then(|result| result.j())
            .map(|bytes| bytes.max(0) as u64)
            .map_err(|error| error.to_string())
    })
    .unwrap_or(0)
}

pub fn open_home_setting(action: crate::preferences::HomeSettingAction) {
    use crate::preferences::HomeSettingAction;
    match action {
        HomeSettingAction::ChooseHome => send_action(jni_str!("chooseHome")),
        HomeSettingAction::Overlay => send_action(jni_str!("openOverlaySettings")),
        HomeSettingAction::Accessibility => send_action(jni_str!("openAccessibilitySettings")),
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct HomeStatus {
    pub home: Option<String>,
    pub overlay: bool,
    pub accessibility: bool,
}

pub fn home_status() -> Option<HomeStatus> {
    read_string(jni_str!("homeStatus"))
        .ok()
        .and_then(|value| serde_json::from_str(&value).ok())
}

pub fn load_content_artwork(uri: &str) -> Option<Vec<u8>> {
    with_env(|env| {
        let activity = activity(env)?;
        let uri = env.new_string(uri).map_err(|error| error.to_string())?;
        let value = env
            .call_method(
                &activity,
                jni_str!("loadContentArtwork"),
                jni_sig!("(Ljava/lang/String;)[B"),
                &[JValue::Object(&uri)],
            )
            .and_then(|result| result.l())
            .map_err(|error| error.to_string())?;
        let bytes = env
            .cast_local::<jni::objects::JByteArray>(value)
            .map_err(|error| error.to_string())?;
        env.convert_byte_array(&bytes)
            .map_err(|error| error.to_string())
    })
    .ok()
}

pub fn load_asset_bytes(path: &str) -> Option<Vec<u8>> {
    with_env(|env| {
        let activity = activity(env)?;
        let path = env.new_string(path).map_err(|error| error.to_string())?;
        let value = env
            .call_method(
                &activity,
                jni_str!("loadAssetBytes"),
                jni_sig!("(Ljava/lang/String;)[B"),
                &[JValue::Object(&path)],
            )
            .and_then(|result| result.l())
            .map_err(|error| error.to_string())?;
        if value.is_null() {
            return Ok(None);
        }
        let bytes = env
            .cast_local::<jni::objects::JByteArray>(value)
            .map_err(|error| error.to_string())?;
        env.convert_byte_array(&bytes)
            .map(Some)
            .map_err(|error| error.to_string())
    })
    .ok()
    .flatten()
}

pub fn read_catalog_matches() -> Option<String> {
    read_string(jni_str!("readCatalogMatches")).ok()
}

pub fn save_catalog_matches(payload: &str) {
    send_string(jni_str!("saveCatalogMatches"), payload);
}

/// Cache directories are stable for the lifetime of the process, so the JNI
/// round-trip only runs once instead of on every image/row fetch.
static ARTWORK_CACHE_DIR: LazyLock<Option<std::path::PathBuf>> = LazyLock::new(|| {
    read_string(jni_str!("artworkCacheDir"))
        .ok()
        .map(Into::into)
});

static TMDB_CACHE_DIR: LazyLock<Option<std::path::PathBuf>> =
    LazyLock::new(|| read_string(jni_str!("tmdbCacheDir")).ok().map(Into::into));

pub fn artwork_cache_dir() -> Option<std::path::PathBuf> {
    ARTWORK_CACHE_DIR.clone()
}

pub fn tmdb_cache_dir() -> Option<std::path::PathBuf> {
    TMDB_CACHE_DIR.clone()
}
