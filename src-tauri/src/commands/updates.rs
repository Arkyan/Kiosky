//! Mises à jour des applications (winget) et de Kiosky lui-même.

use crate::apps;
use crate::commands::blocking;
use crate::settings::AppState;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// La dernière recherche si elle existe, sinon (ou si `refresh`) une nouvelle.
#[tauri::command]
pub async fn get_app_updates(app: AppHandle, refresh: bool) -> Result<apps::UpdatesState, String> {
    if !refresh {
        if let Some(state) = apps::cached() {
            return Ok(state);
        }
    }
    let state = blocking(|| Ok(apps::check())).await?;
    let _ = app.emit("app-updates", &state);
    Ok(state)
}

#[tauri::command]
pub async fn upgrade_app(app: AppHandle, id: String, reinstall: bool) -> Result<(), String> {
    blocking(move || apps::upgrade(&id, reinstall)).await?;
    if let Some(state) = apps::cached() {
        let _ = app.emit("app-updates", &state);
    }
    Ok(())
}

/// Recherche en arrière-plan, pour le compteur de la barre flottante : une minute après
/// le lancement, puis toutes les six heures.
pub fn watch_app_updates(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            let enabled = app.state::<AppState>().settings.lock().unwrap().module_on("updates");
            if enabled {
                let _ = app.emit("app-updates", apps::check());
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

#[derive(serde::Serialize, Clone)]
pub struct UpdateInfo {
    version: String,
    notes: String,
}

/// Dernière version trouvée et pas encore installée : la fenêtre principale la lit à son ouverture.
static PENDING_UPDATE: Mutex<Option<UpdateInfo>> = Mutex::new(None);

async fn find_update(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    use tauri_plugin_updater::UpdaterExt;
    let updater = app.updater().map_err(|e| e.to_string())?;
    updater.check().await.map_err(|e| format!("Impossible de chercher une mise à jour : {e}"))
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let info = find_update(&app)
        .await?
        .map(|u| UpdateInfo { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
    *PENDING_UPDATE.lock().unwrap() = info.clone();
    let _ = app.emit_to("main", "update-available", &info);
    Ok(info)
}

#[tauri::command]
pub fn pending_update() -> Option<UpdateInfo> {
    PENDING_UPDATE.lock().unwrap().clone()
}

/// Télécharge la nouvelle version, vérifie sa signature et lance son installateur,
/// qui ferme Kiosky puis le relance.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let update = find_update(&app).await?.ok_or("Kiosky est déjà à jour.")?;
    let mut done = 0u64;
    let handle = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let _ = handle.emit_to("main", "update-progress", serde_json::json!({ "done": done, "total": total }));
            },
            || {},
        )
        .await
        .map_err(|e| format!("La mise à jour a échoué : {e}"))?;
    app.restart()
}

/// Recherche en arrière-plan : peu après le lancement, puis toutes les six heures
/// (Kiosky reste ouvert des jours dans la zone de notification).
pub fn watch_updates(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        loop {
            let enabled = app.state::<AppState>().settings.lock().unwrap().update_check;
            if enabled {
                let _ = tauri::async_runtime::block_on(check_update(app.clone()));
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}
