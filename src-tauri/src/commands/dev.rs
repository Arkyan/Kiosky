//! Outils dev, projets, ouverture de dossiers, variables d'environnement et conteneurs.

use crate::commands::{blocking, config_dir, projects_cache};
use crate::settings::AppState;
use crate::{containers, devtools, envvars, launcher, projects, settings};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn get_devtools() -> Result<Vec<devtools::Tool>, String> {
    blocking(|| Ok(devtools::list())).await
}

#[tauri::command]
pub async fn get_devtool_updates() -> Result<Vec<devtools::ToolUpdate>, String> {
    blocking(|| Ok(devtools::updates())).await
}

/// Projets connus (cache), avec leurs infos rafraîchies : instantané, sans parcourir les disques.
#[tauri::command]
pub async fn get_projects(state: State<'_, AppState>) -> Result<Vec<projects::Project>, String> {
    let cache = projects_cache(&state);
    blocking(move || {
        let list = projects::refresh(&projects::load_cache(&cache));
        projects::save_cache(&cache, &list);
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn scan_projects(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<projects::Project>, String> {
    let roots = state.settings.lock().unwrap().project_roots.clone();
    let cache = projects_cache(&state);
    blocking(move || {
        let list = projects::scan(&roots, |p| {
            let _ = app.emit_to("main", "projects-progress", p);
        });
        projects::save_cache(&cache, &list);
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn git_status(paths: Vec<String>) -> Result<Vec<projects::GitStatus>, String> {
    blocking(move || Ok(projects::git_status(&paths))).await
}

/// Ouvre un projet et retient la date, pour trier par « récemment ouverts ».
#[tauri::command]
pub async fn open_project(state: State<'_, AppState>, path: String, opener: String) -> Result<(), String> {
    let p = path.clone();
    blocking(move || launcher::open_with(&opener, &p)).await?;
    let mut s = state.settings.lock().unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    s.project_opened.insert(path, now);
    settings::save(&state.path, &s)
}

#[tauri::command]
pub fn get_known_folders() -> Vec<launcher::KnownFolder> {
    launcher::known_folders()
}

#[tauri::command]
pub fn get_openers() -> Vec<launcher::Opener> {
    launcher::openers().to_vec()
}

#[tauri::command]
pub async fn open_with(id: String, path: String) -> Result<(), String> {
    blocking(move || launcher::open_with(&id, &path)).await
}

#[tauri::command]
pub async fn get_env(state: State<'_, AppState>) -> Result<envvars::EnvState, String> {
    let dir = config_dir(&state);
    blocking(move || Ok(envvars::state(&dir))).await
}

#[tauri::command]
pub async fn set_env(state: State<'_, AppState>, machine: bool, name: String, value: String) -> Result<(), String> {
    let dir = config_dir(&state);
    blocking(move || envvars::set(&dir, machine, &name, &value)).await
}

#[tauri::command]
pub async fn delete_env(state: State<'_, AppState>, machine: bool, name: String) -> Result<(), String> {
    let dir = config_dir(&state);
    blocking(move || envvars::delete(&dir, machine, &name)).await
}

#[tauri::command]
pub async fn undo_env(state: State<'_, AppState>) -> Result<String, String> {
    let dir = config_dir(&state);
    blocking(move || envvars::undo(&dir)).await
}

#[tauri::command]
pub async fn check_paths(entries: Vec<String>) -> Result<Vec<envvars::PathCheck>, String> {
    blocking(move || Ok(envvars::check_paths(&entries))).await
}

#[tauri::command]
pub async fn get_wsl() -> Result<containers::WslState, String> {
    blocking(|| Ok(containers::wsl())).await
}

#[tauri::command]
pub async fn wsl_action(name: String, action: String) -> Result<(), String> {
    blocking(move || containers::wsl_action(&name, &action)).await
}

#[tauri::command]
pub async fn get_docker() -> Result<containers::DockerState, String> {
    blocking(|| Ok(containers::docker())).await
}

#[tauri::command]
pub async fn docker_action(ids: Vec<String>, action: String) -> Result<(), String> {
    blocking(move || containers::docker_action(&ids, &action)).await
}

#[tauri::command]
pub async fn docker_logs(id: String) -> Result<String, String> {
    blocking(move || containers::docker_logs(&id)).await
}

#[tauri::command]
pub fn start_docker_desktop() -> Result<(), String> {
    containers::start_desktop()
}
