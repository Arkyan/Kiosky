//! Réglages et lancement avec Windows.

use crate::bar::apply_widget;
use crate::settings::{AppState, Settings};
use crate::shortcuts::{register_shortcuts, shortcut_list};
use crate::tray::tray_menu;
use crate::{dock, expander, settings};
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

/// Message à montrer si les réglages étaient illisibles au lancement.
#[tauri::command]
pub fn get_settings_warning(state: State<'_, AppState>) -> Option<String> {
    state.warning.lock().unwrap().clone()
}

#[tauri::command]
pub fn dismiss_settings_warning(state: State<'_, AppState>) {
    *state.warning.lock().unwrap() = None;
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<'_, AppState>, mut settings: Settings) -> Result<(), String> {
    let old = state.settings.lock().unwrap().clone();
    if shortcut_list(&old) != shortcut_list(&settings) {
        if let Err(e) = register_shortcuts(&app, &settings) {
            let _ = register_shortcuts(&app, &old);
            return Err(e);
        }
    }
    // Valeurs tenues par Rust : l'interface peut en avoir une copie périmée.
    settings.cleaned_total = old.cleaned_total;
    settings.project_opened = old.project_opened.clone();
    settings.launch_counts = old.launch_counts.clone();
    settings.shell_history = old.shell_history.clone();
    if let Some(tray) = app.tray_by_id("toolbox") {
        if old.tooltip_active() && !settings.tooltip_active() {
            let _ = tray.set_tooltip(Some("Kiosky"));
        }
        if old.gauge_active() && !settings.gauge_active() {
            let _ = tray.set_icon(app.default_window_icon().cloned());
        }
        if old.module_on("color") != settings.module_on("color") {
            if let Ok(menu) = tray_menu(&app, &settings) {
                let _ = tray.set_menu(Some(menu));
            }
        }
    }
    // Position tenue par Rust (enregistrée au déplacement de la fenêtre).
    settings.widget_pos = old.widget_pos;
    expander::configure(settings.expander_active(), &settings.snippets);
    settings::save(&state.path, &settings)?;
    let widget_changed = (old.widget_enabled, &old.widget_items, &old.widget_order, &old.widget_mode, old.widget_vertical, old.widget_opacity)
        != (settings.widget_enabled, &settings.widget_items, &settings.widget_order, &settings.widget_mode, settings.widget_vertical, settings.widget_opacity);
    // Les modules désactivés disparaissent aussi de la barre des tâches.
    let dock_changed = (old.dock_active(), old.dock_full, old.dock_hide, old.dock_replace, old.dock_winkey, old.dock_all_screens, old.dock_tray, &old.dock_pins, &old.dock_items, &old.disabled_modules)
        != (settings.dock_active(), settings.dock_full, settings.dock_hide, settings.dock_replace, settings.dock_winkey, settings.dock_all_screens, settings.dock_tray, &settings.dock_pins, &settings.dock_items, &settings.disabled_modules);
    *state.settings.lock().unwrap() = settings.clone();
    if widget_changed {
        apply_widget(&app, &settings);
    }
    if dock_changed {
        dock::apply(&app, &settings);
    }
    Ok(())
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    let launcher = app.autolaunch();
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    result.map_err(|e| e.to_string())
}
