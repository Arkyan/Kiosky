//! Raccourcis globaux et ce qu'ils déclenchent (palette, pipette, micro, dossiers).

use crate::settings::{AppState, Settings};
use crate::app_windows::{show_main, toggle_palette, window};
use crate::{audio, colorpicker, launcher, settings, util};
use std::cell::Cell;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

/// Tous les raccourcis globaux des réglages, avec ce qu'ils déclenchent (pour les messages d'erreur).
pub fn shortcut_list(s: &Settings) -> Vec<(String, String)> {
    let mut list = vec![(s.palette_shortcut.clone(), "la palette".to_string())];
    if s.module_on("color") {
        list.push((s.picker_shortcut.clone(), "la pipette".to_string()));
    }
    if s.module_on("mixer") && !s.mic_shortcut.trim().is_empty() {
        list.push((s.mic_shortcut.clone(), "le micro".to_string()));
    }
    for f in s.folder_shortcuts.iter().filter(|_| s.module_on("folders")) {
        if !f.shortcut.trim().is_empty() {
            list.push((f.shortcut.clone(), format!("le dossier « {} »", f.name)));
        }
    }
    list
}

/// Enregistre les raccourcis globaux : convertisseur, pipette et dossiers.
pub fn register_shortcuts(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let list = shortcut_list(s);
    for (i, (key, what)) in list.iter().enumerate() {
        let parsed: Shortcut = key.parse().map_err(|_| format!("Raccourci « {key} » invalide pour {what}"))?;
        if let Some((_, other)) = list[..i].iter().find(|(k, _)| k.parse::<Shortcut>().is_ok_and(|o| o == parsed)) {
            return Err(format!("« {key} » est utilisé à la fois par {other} et par {what}"));
        }
    }
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    for (key, what) in &list {
        gs.register(key.as_str()).map_err(|e| {
            format!("Raccourci « {key} » ({what}) déjà pris par une autre application ou par Windows ({e})")
        })?;
    }
    Ok(())
}

pub fn on_shortcut(app: &AppHandle, shortcut: &Shortcut) {
    let s = app.state::<AppState>().settings.lock().unwrap().clone();
    let is = |key: &str| key.parse::<Shortcut>().is_ok_and(|k| &k == shortcut);
    if s.module_on("color") && is(&s.picker_shortcut) {
        start_color_pick(app, false);
    } else if s.module_on("mixer") && !s.mic_shortcut.is_empty() && is(&s.mic_shortcut) {
        toggle_mic(app);
    } else if let Some(f) = s.folder_shortcuts.iter().find(|f| !f.shortcut.is_empty() && is(&f.shortcut)) {
        if let Err(e) = launcher::open_with(&f.open_with, &f.path) {
            eprintln!("Raccourci de dossier : {e}");
        }
    } else if is(&s.palette_shortcut) {
        toggle_palette(app);
    }
}

/// Coupe ou rétablit le micro, et prévient les fenêtres (voyant de la barre flottante, page Volume).
pub fn toggle_mic(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || match audio::toggle_mic() {
        Ok(muted) => {
            let _ = app.emit("mic-changed", muted);
        }
        Err(e) => eprintln!("Micro : {e}"),
    });
}

/// Lance la pipette. Si `from_main`, la fenêtre principale est cachée pendant la sélection
/// pour laisser voir ce qu'il y a derrière, puis réaffichée.
pub fn start_color_pick(app: &AppHandle, from_main: bool) {
    let enabled = app.state::<AppState>().settings.lock().unwrap().module_on("color");
    if !enabled || colorpicker::is_picking() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(loupe) = window(&app, "picker") else { return };
        let main = app.get_webview_window("main");
        if from_main {
            if let Some(m) = &main {
                let _ = m.hide();
            }
            std::thread::sleep(Duration::from_millis(180)); // fin de l'animation de fermeture
        }
        let size = loupe.outer_size().map(|s| (s.width as i32, s.height as i32)).unwrap_or((180, 230));
        let shown = Cell::new(false);
        let result = colorpicker::pick(size, |frame, (x, y)| {
            let _ = loupe.set_position(PhysicalPosition::new(x, y));
            let _ = app.emit_to("picker", "picker-frame", frame);
            if !shown.get() {
                let _ = loupe.show();
                shown.set(true);
            }
        });

        match result {
            Ok(Some(rgb)) => {
                let hex = colorpicker::hex(rgb);
                let state = app.state::<AppState>();
                let text = {
                    let mut s = state.settings.lock().unwrap();
                    s.colors.retain(|c| !c.eq_ignore_ascii_case(&hex));
                    s.colors.insert(0, hex.clone());
                    s.colors.truncate(30);
                    let _ = settings::save(&state.path, &s);
                    colorpicker::format_color(rgb, &s.color_format)
                };
                if let Err(e) = util::set_clipboard(&text) {
                    eprintln!("Pipette : {e}");
                }
                let _ = app.emit("color-picked", serde_json::json!({ "hex": hex, "text": text }));
                std::thread::sleep(Duration::from_millis(700)); // laisse voir « Copié »
            }
            Ok(None) => {}
            Err(e) => eprintln!("Pipette : {e}"),
        }
        let _ = loupe.hide();
        let _ = app.emit_to("picker", "picker-hidden", ());
        if from_main {
            show_main(&app);
        }
    });
}
