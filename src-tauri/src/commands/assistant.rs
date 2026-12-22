//! Assistant de la palette.

use crate::ai;
use crate::commands::config_dir;
use crate::settings::AppState;
use tauri::{AppHandle, Emitter, State};

/// Envoie la conversation au fournisseur choisi. La réponse arrive par les événements
/// « ai-delta » ; la commande se termine avec elle.
#[tauri::command]
pub async fn ai_chat(app: AppHandle, state: State<'_, AppState>, id: u64, messages: Vec<ai::ChatMessage>) -> Result<(), String> {
    let (provider, model) = {
        let s = state.settings.lock().unwrap();
        let model = if s.ai_provider == "gemini" { s.ai_gemini_model.clone() } else { s.ai_claude_model.clone() };
        (s.ai_provider.clone(), model)
    };
    let dir = config_dir(&state);
    ai::chat(&dir, &provider, model.trim(), &messages, id, |text| {
        let _ = app.emit_to("palette", "ai-delta", serde_json::json!({ "id": id, "text": text }));
    })
    .await
}

#[tauri::command]
pub fn ai_stop() {
    ai::stop();
}

#[tauri::command]
pub fn ai_key_status(state: State<'_, AppState>) -> ai::KeyStatus {
    ai::key_status(&config_dir(&state))
}

#[tauri::command]
pub fn ai_set_key(state: State<'_, AppState>, provider: String, key: String) -> Result<(), String> {
    ai::set_key(&config_dir(&state), &provider, &key)
}

#[tauri::command]
pub async fn ai_gemini_models(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let dir = config_dir(&state);
    ai::gemini_models(&dir).await
}
