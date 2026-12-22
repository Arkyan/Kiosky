//! Création et affichage des fenêtres.
//!
//! Aucune fenêtre n'est créée au lancement (« create: false » dans tauri.conf.json) : chacune naît
//! quand on en a besoin, forcément après l'initialisation (les réglages sont prêts), et la fenêtre
//! principale est détruite à la fermeture. Moins de moteurs web en mémoire.

use crate::widget;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder};

/// La fenêtre `label`, créée depuis sa configuration si elle n'existe pas encore.
pub fn window(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window(label) {
        return Some(w);
    }
    // « dock2 », « dock3 »… : la même barre, sur un autre écran.
    let extra = label.strip_prefix("dock").is_some_and(|n| n.parse::<u32>().is_ok());
    let base = if extra { "dock" } else { label };
    let mut config = app.config().app.windows.iter().find(|w| w.label == base)?.clone();
    config.label = label.to_string();
    // Fond peint dès la création, dans la couleur de la page : pas de flash blanc à l'ouverture.
    let light = widget::light_theme();
    let (r, g, b) = match (label, light) {
        ("palette", false) => (43, 43, 43),
        ("palette", true) => (249, 249, 249),
        ("picker", false) => (44, 44, 44),
        ("tip", false) => (40, 40, 40),
        ("tip", true) => (252, 252, 252),
        ("main", true) => (243, 243, 243),
        (_, true) => (249, 249, 249),
        (_, false) => (32, 32, 32),
    };
    let built = WebviewWindowBuilder::from_config(app, &config)
        .map(|builder| builder.background_color(tauri::window::Color(r, g, b, 255)))
        .and_then(|b| b.build());
    let w = match built {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Fenêtre « {label} » : {e}");
            return None;
        }
    };
    let raw = w.hwnd().ok().map(|h| h.0 as isize);
    if let (Some(raw), true) = (raw, label != "main") {
        // Barre et infobulle : petits arrondis ; palette et loupe : arrondis normaux.
        widget::round_corners(raw, matches!(label, "widget" | "tip"));
    }
    match base {
        // La loupe de la pipette laisse passer la souris.
        "picker" => {
            let _ = w.set_ignore_cursor_events(true);
        }
        // Barres et menu : apparition et disparition sans animation.
        "widget" | "dock" | "dockmenu" | "start" | "control" | "preview" => {
            if let Some(raw) = raw {
                widget::disable_animations(raw);
            }
        }
        // Infobulle : traversée par la souris, instantanée, au-dessus de la barre qui la demande (bar::place_tip).
        "tip" => {
            let _ = w.set_ignore_cursor_events(true);
            if let Some(raw) = raw {
                widget::disable_animations(raw);
            }
        }
        _ => {}
    }
    Some(w)
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = window(app, "main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn toggle_palette(app: &AppHandle) {
    let Some(w) = window(app, "palette") else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
    } else {
        let _ = w.center();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("palette", "palette-open", ());
    }
}
