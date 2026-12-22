//! Fenêtres de la barre flottante et de son infobulle : création, taille, placement, commandes.
//! Les appels à Windows (premier plan, plein écran) sont dans widget.rs.

use crate::settings::{AppState, Settings};
use crate::tray::tray_menu;
use crate::app_windows::window;
use crate::{settings, widget};
use std::sync::Mutex;
use std::time::Duration;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};

/// Compteur de déplacements : on n'enregistre la position qu'une fois la souris arrêtée.
static WIDGET_MOVES: AtomicU64 = AtomicU64::new(0);

pub fn widget_raw(app: &AppHandle) -> Option<isize> {
    app.get_webview_window("widget")?.hwnd().ok().map(|h| h.0 as isize)
}

/// Crée la barre flottante et son infobulle.
pub fn create_widget(app: &AppHandle) {
    if window(app, "widget").is_some() {
        window(app, "tip");
    }
}

/// Afficher / masquer depuis le menu de l'icône.
pub fn toggle_widget(app: &AppHandle) {
    let state = app.state::<AppState>();
    let s = {
        let mut s = state.settings.lock().unwrap();
        s.widget_enabled = !s.widget_enabled;
        let _ = settings::save(&state.path, &s);
        s.clone()
    };
    apply_widget(app, &s);
    let _ = app.emit("settings-changed", ());
}

/// Montre ou cache la fenêtre selon les réglages, et met le menu de l'icône à jour.
pub fn apply_widget(app: &AppHandle, s: &Settings) {
    if s.widget_enabled {
        // Déjà là : elle se redimensionne puis appelle fit_widget. Nouvelle : elle le fait au chargement.
        if app.get_webview_window("widget").is_some() {
            let _ = app.emit_to("widget", "widget-config", ());
        } else {
            // Depuis un fil à part : apply_widget est appelée par save_settings, une commande qui
            // tourne sur le fil principal, et sous Windows créer une fenêtre depuis ce fil la bloque.
            let app = app.clone();
            std::thread::spawn(move || create_widget(&app));
        }
    } else {
        // Désactivée : on libère ses deux moteurs web plutôt que de les garder cachés.
        widget::guard(None);
        release_tip(app, "widget");
        if let Some(w) = app.get_webview_window("widget") {
            let _ = w.destroy();
        }
    }
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("toolbox"), tray_menu(app, s)) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// À appeler avant de détruire la barre `label`. L'infobulle sert aux deux barres : elle reste si
/// l'autre est là. Détachée d'abord, sinon Windows la détruirait avec sa propriétaire.
pub fn release_tip(app: &AppHandle, label: &str) {
    let Some(tip) = app.get_webview_window("tip") else { return };
    let _ = tip.hide();
    if let Ok(h) = tip.hwnd() {
        widget::set_owner(h.0 as isize, 0);
    }
    let other = if label == "dock" { "widget" } else { "dock" };
    if app.get_webview_window(other).is_none() {
        let _ = tip.destroy();
    }
}

/// Appelé chaque seconde : tient le gardien à jour (premier plan et plein écran sont gérés
/// toutes les 40 ms par widget::start_guard).
pub fn widget_tick(app: &AppHandle) {
    let enabled = app.state::<AppState>().settings.lock().unwrap().widget_enabled;
    if let Some(raw) = widget_raw(app) {
        widget::guard(enabled.then_some(raw));
    }
}

/// Barre déplacée à la souris : en mode libre, sa position est retenue une fois la souris arrêtée.
pub fn on_moved(app: &AppHandle, x: i32, y: i32) {
    let app = app.clone();
    let id = WIDGET_MOVES.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        if WIDGET_MOVES.load(Ordering::Relaxed) != id {
            return; // encore en mouvement
        }
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        if s.widget_mode == "free" && s.widget_pos != Some((x, y)) {
            s.widget_pos = Some((x, y));
            let _ = settings::save(&state.path, &s);
        }
    });
}

/// Taille voulue par l'interface (pixels CSS), puis placement selon le mode, puis affichage.
#[tauri::command]
pub fn fit_widget(app: AppHandle, state: State<'_, AppState>, width: f64, height: f64) -> Result<(), String> {
    let s = state.settings.lock().unwrap().clone();
    let w = app.get_webview_window("widget").ok_or("Fenêtre introuvable")?;
    if !s.widget_enabled {
        let _ = w.hide();
        return Ok(());
    }
    w.set_size(LogicalSize::new(width.ceil(), height.ceil())).map_err(|e| e.to_string())?;
    let size = w.outer_size().map_err(|e| e.to_string())?;
    let pos = widget::position(&s.widget_mode, size.width as i32, size.height as i32)
        .or(s.widget_pos)
        .or_else(|| {
            // Première fois en mode libre : en haut à droite de l'écran principal.
            let m = w.primary_monitor().ok()??;
            Some((m.position().x + m.size().width as i32 - size.width as i32 - 24, m.position().y + 24))
        });
    if let Some((x, y)) = pos {
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    if !widget::hidden_fullscreen() && !w.is_visible().unwrap_or(false) {
        let _ = w.show();
    }
    if let Some(raw) = widget_raw(&app) {
        widget::detach(raw);
        widget::keep_on_top(raw);
        widget::guard(Some(raw));
    }
    Ok(())
}

/// Hauteur de la barre des tâches en pixels CSS (pour s'y loger proprement).
#[tauri::command]
pub fn taskbar_height(app: AppHandle) -> Option<f64> {
    let scale = app.get_webview_window("widget")?.scale_factor().ok()?;
    widget::taskbar_height().map(|h| h as f64 / scale)
}

#[tauri::command]
pub fn get_battery() -> widget::Battery {
    widget::battery()
}

/// Numéro de l'infobulle demandée : une réponse tardive d'une infobulle déjà masquée est ignorée.
static TIP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Barre qui demande l'infobulle, et élément survolé (gauche, largeur) en pixels CSS dans cette barre.
static TIP_ANCHOR: Mutex<(String, f64, f64)> = Mutex::new((String::new(), 0.0, 0.0));

#[tauri::command]
pub fn show_tip(app: AppHandle, window: WebviewWindow, text: String, anchor_x: f64, anchor_w: f64) -> u64 {
    let seq = TIP_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    *TIP_ANCHOR.lock().unwrap() = (window.label().to_string(), anchor_x, anchor_w);
    let _ = app.emit_to("tip", "tip-content", serde_json::json!({ "text": text, "seq": seq }));
    seq
}

/// L'infobulle connaît sa taille : on la place au-dessus de l'élément survolé, centrée,
/// en dessous seulement s'il n'y a pas la place au-dessus, sans jamais sortir de l'écran.
#[tauri::command]
pub fn place_tip(app: AppHandle, width: f64, height: f64, seq: u64) -> Result<(), String> {
    if seq != TIP_SEQ.load(Ordering::Relaxed) {
        return Ok(()); // déjà masquée ou remplacée
    }
    let (label, ax, aw) = TIP_ANCHOR.lock().unwrap().clone();
    let (Some(tip), Some(bar)) = (app.get_webview_window("tip"), app.get_webview_window(&label)) else {
        return Ok(());
    };
    if let (Ok(t), Ok(b)) = (tip.hwnd(), bar.hwnd()) {
        widget::set_owner(t.0 as isize, b.0 as isize);
    }
    tip.set_size(LogicalSize::new(width.ceil(), height.ceil())).map_err(|e| e.to_string())?;
    let scale = bar.scale_factor().map_err(|e| e.to_string())?;
    let bar_pos = bar.outer_position().map_err(|e| e.to_string())?;
    let bar_size = bar.outer_size().map_err(|e| e.to_string())?;
    let size = tip.outer_size().map_err(|e| e.to_string())?;
    let gap = (6.0 * scale) as i32;
    let center = bar_pos.x + ((ax + aw / 2.0) * scale) as i32;
    let mut x = center - size.width as i32 / 2;
    let mut y = bar_pos.y - size.height as i32 - gap;
    if let Ok(Some(m)) = bar.current_monitor() {
        let (left, top) = (m.position().x, m.position().y);
        let right = left + m.size().width as i32;
        if y < top {
            y = bar_pos.y + bar_size.height as i32 + gap; // pas de place au-dessus (barre en haut de l'écran)
        }
        x = x.clamp(left + gap, (right - size.width as i32 - gap).max(left));
    }
    tip.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    if seq == TIP_SEQ.load(Ordering::Relaxed) {
        let _ = tip.show();
    }
    Ok(())
}

#[tauri::command]
pub fn hide_tip(app: AppHandle) {
    TIP_SEQ.fetch_add(1, Ordering::Relaxed);
    if let Some(tip) = app.get_webview_window("tip") {
        let _ = tip.hide();
    }
}
