use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{Image, ImageFormat};
use gpui_mobile::android::jni::{activity, with_env};
use jni::{jni_sig, jni_str, objects::JValue};
use screenroom_core::launcher::TvApp;
use screenroom_core::tv_listings::{Listing, ListingsSnapshot};
use screenroom_media::jellyfin::Credentials;
use serde::Deserialize;

pub enum HostEvent {
    Home,
    PackagesChanged,
    ListingsChanged,
}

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
    settings: crate::settings::Preferences,
}

pub struct Snapshot {
    pub apps: Vec<TvApp>,
    pub artwork: BTreeMap<String, crate::AppArtwork>,
    pub favorites: Option<Vec<String>>,
    pub settings: crate::settings::Preferences,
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
            artwork.insert(
                app.id.clone(),
                crate::AppArtwork {
                    image: Arc::new(Image::from_bytes(format, bytes)),
                    banner: app.banner,
                },
            );
        }
        apps.push(TvApp {
            id: app.id,
            label: app.label,
        });
    }
    apps.sort_by_cached_key(|app| (app.label.to_lowercase(), app.id.clone()));
    Ok(Snapshot {
        apps,
        artwork,
        favorites: snapshot.favorites,
        settings: snapshot.settings,
    })
}

pub enum ListingsResult {
    Available(Vec<Listing>),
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
        Payload::Available(snapshot) => Ok(ListingsResult::Available(snapshot.into_shelves())),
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

#[derive(Deserialize)]
pub struct JellyfinSettings {
    pub device_id: String,
    pub address: String,
    user: Option<String>,
    token: Option<String>,
    pub resume: Option<String>,
}

impl JellyfinSettings {
    pub fn credentials(&mut self) -> Option<Credentials> {
        Some(Credentials {
            user_id: self.user.take()?,
            token: self.token.take()?,
        })
    }
}

pub fn jellyfin_settings() -> Result<JellyfinSettings, String> {
    serde_json::from_str(&read_string(jni_str!("jellyfinSettings"))?)
        .map_err(|error| error.to_string())
}

pub fn save_jellyfin(address: &str, credentials: Credentials) -> Result<(), String> {
    let payload = serde_json::json!({"address": address, "user": credentials.user_id, "token": credentials.token});
    with_env(|env| {
        let activity = activity(env)?;
        let payload = env
            .new_string(payload.to_string())
            .map_err(|error| error.to_string())?;
        let saved = env
            .call_method(
                &activity,
                jni_str!("saveJellyfin"),
                jni_sig!("(Ljava/lang/String;)Z"),
                &[JValue::Object(&payload)],
            )
            .and_then(|result| result.z())
            .map_err(|error| error.to_string())?;
        saved
            .then_some(())
            .ok_or_else(|| "Could not save Jellyfin credentials".into())
    })
}

pub fn save_jellyfin_resume(address: &str, user: &str, resume: &str) {
    let payload = serde_json::json!({"address": address, "user": user, "resume": resume});
    send_string(jni_str!("saveJellyfinResume"), &payload.to_string());
}

pub fn disconnect_jellyfin() -> Result<(), String> {
    with_env(|env| {
        let activity = activity(env)?;
        let saved = env
            .call_method(
                &activity,
                jni_str!("disconnectJellyfin"),
                jni_sig!("()Z"),
                &[],
            )
            .and_then(|result| result.z())
            .map_err(|error| error.to_string())?;
        saved
            .then_some(())
            .ok_or_else(|| "Could not disconnect Jellyfin".into())
    })
}

pub fn launch_jellyfin(id: &str) {
    send_string(jni_str!("launchJellyfin"), id);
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

pub fn save_trending(payload: &str) {
    send_string(jni_str!("saveTrending"), payload);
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

pub fn save_settings(settings: &crate::settings::Preferences) {
    match serde_json::to_string(settings) {
        Ok(payload) => send_string(jni_str!("saveLauncherSettings"), &payload),
        Err(error) => log::error!("Could not encode launcher settings: {error}"),
    }
}

pub fn open_home_setting(control: crate::settings::Control) {
    use crate::settings::Control;
    match control {
        Control::ChooseHome => send_action(jni_str!("chooseHome")),
        Control::Overlay => send_action(jni_str!("openOverlaySettings")),
        Control::Accessibility => send_action(jni_str!("openAccessibilitySettings")),
        _ => {}
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct HomeStatus {
    pub home: Option<String>,
    pub overlay: bool,
    pub accessibility: bool,
    pub projectivy: bool,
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

pub fn read_catalog_matches() -> Option<String> {
    read_string(jni_str!("readCatalogMatches")).ok()
}

pub fn save_catalog_matches(payload: &str) {
    send_string(jni_str!("saveCatalogMatches"), payload);
}

pub fn artwork_cache_dir() -> Option<std::path::PathBuf> {
    read_string(jni_str!("artworkCacheDir"))
        .ok()
        .map(Into::into)
}

pub fn save_tmdb_token(value: &str) -> Result<(), String> {
    with_env(|env| {
        let activity = activity(env)?;
        let value = env.new_string(value).map_err(|error| error.to_string())?;
        let saved = env
            .call_method(
                &activity,
                jni_str!("saveTmdbToken"),
                jni_sig!("(Ljava/lang/String;)Z"),
                &[JValue::Object(&value)],
            )
            .and_then(|result| result.z())
            .map_err(|error| error.to_string())?;
        saved
            .then_some(())
            .ok_or_else(|| "Could not save TMDB token".into())
    })
}
