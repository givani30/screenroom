use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{Image, ImageFormat};
use gpui_mobile::android::jni::{activity, with_env};
use jni::{jni_sig, jni_str, objects::JValue};
use screenroom_core::launcher::TvApp;
use serde::Deserialize;

pub enum HostEvent {
    Home,
    PackagesChanged,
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

#[derive(Deserialize)]
struct ReportedApp {
    id: String,
    label: String,
    icon: Option<String>,
}

#[derive(Deserialize)]
struct LauncherSnapshot {
    apps: Vec<ReportedApp>,
    favorites: Option<Vec<String>>,
}

pub struct Snapshot {
    pub apps: Vec<TvApp>,
    pub icons: BTreeMap<String, Arc<Image>>,
    pub favorites: Option<Vec<String>>,
}

pub fn launcher_snapshot() -> Result<Snapshot, String> {
    let payload = with_env(|env| {
        let activity = activity(env)?;
        let value = env
            .call_method(
                &activity,
                jni_str!("launcherSnapshot"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )
            .and_then(|result| result.l())
            .map_err(|error| error.to_string())?;
        let string = env
            .cast_local::<jni::objects::JString>(value)
            .map_err(|error| error.to_string())?;
        string.try_to_string(env).map_err(|error| error.to_string())
    })?;
    let snapshot: LauncherSnapshot =
        serde_json::from_str(&payload).map_err(|error| error.to_string())?;
    let mut apps = Vec::with_capacity(snapshot.apps.len());
    let mut icons = BTreeMap::new();
    for app in snapshot.apps {
        if let Some(encoded) = app.icon
            && let Ok(bytes) = STANDARD.decode(encoded)
        {
            icons.insert(
                app.id.clone(),
                Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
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
        icons,
        favorites: snapshot.favorites,
    })
}

pub fn open_settings() {
    let result = with_env(|env| {
        let activity = activity(env)?;
        env.call_method(
            &activity,
            jni_str!("openSystemSettings"),
            jni_sig!("()V"),
            &[],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    });
    if let Err(error) = result {
        log::error!("Could not open Android settings: {error}");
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
