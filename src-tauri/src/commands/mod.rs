//! Commandes appelées par l'interface (voir src/lib/api.ts), rangées par domaine.
//! Chacune doit aussi figurer dans `generate_handler!`, dans main.rs.

pub mod assistant;
pub mod audio;
pub mod dev;
pub mod network;
pub mod palette;
pub mod settings;
pub mod system;
pub mod updates;

use crate::settings::AppState;

/// Exécute une fonction bloquante (COM, registre, processus) hors du thread principal.
pub async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

pub fn config_dir(state: &AppState) -> std::path::PathBuf {
    state.path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

pub fn projects_cache(state: &AppState) -> std::path::PathBuf {
    state.path.with_file_name("projects.json")
}
