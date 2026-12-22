//! Volume, micro et musique en cours.

use crate::commands::blocking;
use crate::settings::AppState;
use crate::{audio, media};
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub async fn get_mixer() -> Result<audio::MixerState, String> {
    blocking(audio::state).await
}

#[tauri::command]
pub async fn set_master_volume(volume: f32) -> Result<(), String> {
    blocking(move || audio::set_master_volume(volume)).await
}

#[tauri::command]
pub async fn set_master_mute(muted: bool) -> Result<(), String> {
    blocking(move || audio::set_master_mute(muted)).await
}

#[tauri::command]
pub async fn set_app_volume(key: String, volume: f32) -> Result<(), String> {
    blocking(move || audio::set_app_volume(&key, volume)).await
}

#[tauri::command]
pub async fn set_app_mute(key: String, muted: bool) -> Result<(), String> {
    blocking(move || audio::set_app_mute(&key, muted)).await
}

#[derive(serde::Serialize)]
pub struct AudioDevices {
    outputs: Vec<audio::Device>,
    inputs: Vec<audio::Device>,
}

#[tauri::command]
pub async fn get_audio_devices() -> Result<AudioDevices, String> {
    blocking(|| Ok(AudioDevices { outputs: audio::devices(false)?, inputs: audio::devices(true)? })).await
}

#[tauri::command]
pub async fn set_app_output(key: String, device: String) -> Result<(), String> {
    blocking(move || audio::set_app_output(&key, &device)).await
}

#[tauri::command]
pub async fn get_mic() -> Result<audio::Mic, String> {
    blocking(audio::mic).await
}

#[tauri::command]
pub async fn set_mic_mute(app: AppHandle, muted: bool) -> Result<(), String> {
    blocking(move || audio::set_mic_mute(muted)).await?;
    let _ = app.emit("mic-changed", muted);
    Ok(())
}

#[tauri::command]
pub async fn set_mic_volume(volume: f32) -> Result<(), String> {
    blocking(move || audio::set_mic_volume(volume)).await
}

/// Vu-mètres de la page Volume : démarrés à l'ouverture de la page, arrêtés à sa fermeture
/// (ou dès que la fenêtre principale n'existe plus).
#[tauri::command]
pub fn start_meters(app: AppHandle) {
    audio::start_meters(move |levels| {
        if app.get_webview_window("main").is_none() {
            audio::stop_meters();
            return;
        }
        let _ = app.emit_to("main", "audio-levels", levels);
    });
}

#[tauri::command]
pub fn stop_meters() {
    audio::stop_meters();
}

#[tauri::command]
pub async fn apply_preset(state: State<'_, AppState>, name: String) -> Result<(), String> {
    let preset = state
        .settings
        .lock()
        .unwrap()
        .presets
        .iter()
        .find(|p| p.name == name)
        .cloned()
        .ok_or_else(|| format!("Préréglage « {name} » introuvable"))?;
    blocking(move || audio::apply_rules(&preset.rules)).await
}

#[tauri::command]
pub async fn media_focus() -> Result<(), String> {
    blocking(media::focus_source).await
}

#[tauri::command]
pub async fn get_media() -> Result<Option<media::Media>, String> {
    blocking(|| Ok(media::current())).await
}

#[tauri::command]
pub async fn media_control(action: String) -> Result<(), String> {
    blocking(move || media::control(&action)).await
}

#[derive(serde::Serialize)]
pub struct VolumeState {
    volume: f32,
    muted: bool,
}

#[tauri::command]
pub async fn get_volume() -> Result<VolumeState, String> {
    blocking(|| audio::master().map(|(volume, muted)| VolumeState { volume, muted })).await
}
