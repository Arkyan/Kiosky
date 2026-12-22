//! Démarrage, nettoyage, fichiers bloqués, ports, moniteur et pipette.

use crate::commands::blocking;
use crate::settings::AppState;
use crate::shortcuts::start_color_pick;
use crate::{cleaner, locks, monitor, ports, settings, startup, util};
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub async fn get_startup() -> Result<startup::StartupReport, String> {
    blocking(startup::report).await
}

#[tauri::command]
pub async fn set_startup_enabled(id: String, enabled: bool) -> Result<(), String> {
    blocking(move || startup::set_enabled(&id, enabled)).await
}

#[tauri::command]
pub fn restart_as_admin(app: AppHandle) -> Result<(), String> {
    startup::relaunch_elevated()?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn pick_color(app: AppHandle) {
    start_color_pick(&app, true);
}

#[tauri::command]
pub async fn scan_cleanup() -> Result<cleaner::ScanReport, String> {
    blocking(|| Ok(cleaner::scan())).await
}

#[tauri::command]
pub async fn run_cleanup(state: State<'_, AppState>, ids: Vec<String>) -> Result<cleaner::CleanReport, String> {
    let report = blocking(move || Ok(cleaner::clean(&ids))).await?;
    let mut s = state.settings.lock().unwrap();
    s.cleaned_total += report.freed;
    settings::save(&state.path, &s)?;
    Ok(report)
}

#[tauri::command]
pub async fn find_folders(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<cleaner::FoundFolder>, String> {
    let (roots, names) = {
        let s = state.settings.lock().unwrap();
        (s.clean_roots.clone(), s.clean_folder_names.clone())
    };
    blocking(move || {
        Ok(cleaner::find_folders(&roots, &names, |p| {
            let _ = app.emit_to("main", "folders-progress", p);
        }))
    })
    .await
}

#[tauri::command]
pub async fn delete_folders(state: State<'_, AppState>, paths: Vec<String>) -> Result<cleaner::CleanReport, String> {
    let (roots, names) = {
        let s = state.settings.lock().unwrap();
        (s.clean_roots.clone(), s.clean_folder_names.clone())
    };
    let report = blocking(move || Ok(cleaner::delete_folders(&paths, &roots, &names))).await?;
    let mut s = state.settings.lock().unwrap();
    s.cleaned_total += report.freed;
    settings::save(&state.path, &s)?;
    Ok(report)
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let owner = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize)
        .unwrap_or(0);
    blocking(move || util::pick_folder(owner, "Dossier où chercher")).await
}

/// Fichier ou dossier à examiner dans la page « Fichiers bloqués ».
#[tauri::command]
pub async fn pick_lock_target(app: AppHandle, folder: bool) -> Result<Option<String>, String> {
    let owner = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize)
        .unwrap_or(0);
    blocking(move || {
        if folder {
            util::pick_folder(owner, "Dossier à examiner")
        } else {
            util::pick_file(owner, "Fichier à examiner")
        }
    })
    .await
}

#[tauri::command]
pub async fn check_locks(path: String) -> Result<locks::LockReport, String> {
    blocking(move || locks::check(&path)).await
}

#[tauri::command]
pub async fn get_ports() -> Result<Vec<ports::PortEntry>, String> {
    blocking(ports::list).await
}

#[tauri::command]
pub async fn kill_process(pid: u32) -> Result<(), String> {
    blocking(move || ports::kill(pid)).await
}

#[tauri::command]
pub async fn kill_processes(pids: Vec<u32>) -> Result<(), String> {
    blocking(move || {
        // On arrête tout ce qui peut l'être, et on signale la première erreur.
        let errors: Vec<String> = pids.iter().filter_map(|&pid| ports::kill(pid).err()).collect();
        match errors.first() {
            Some(e) if errors.len() == pids.len() => Err(e.clone()),
            Some(_) => Err(format!("{} processus sur {} n'ont pas pu être arrêtés", errors.len(), pids.len())),
            None => Ok(()),
        }
    })
    .await
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    util::open_local_url(&url)
}

#[tauri::command]
pub async fn get_monitor() -> Result<monitor::MonitorState, String> {
    blocking(|| Ok(monitor::state())).await
}
