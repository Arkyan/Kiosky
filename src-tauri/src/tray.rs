//! Icône de la zone de notification et son menu.

use crate::bar::toggle_widget;
use crate::dock;
use crate::settings::{AppState, Settings};
use crate::shortcuts::start_color_pick;
use crate::app_windows::{show_main, toggle_palette};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

/// Menu de l'icône : la pipette n'y figure que si son module est actif.
pub fn tray_menu(app: &AppHandle, s: &Settings) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "open", "Ouvrir Kiosky", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "palette", "Palette de recherche", true, None::<&str>)?)?;
    if s.module_on("color") {
        menu.append(&MenuItem::with_id(app, "picker", "Pipette de couleur", true, None::<&str>)?)?;
    }
    let label = if s.widget_enabled { "Masquer la barre flottante" } else { "Afficher la barre flottante" };
    menu.append(&MenuItem::with_id(app, "widget", label, true, None::<&str>)?)?;
    if s.module_on("dock") {
        let label = if s.dock_enabled { "Masquer la barre des tâches de Kiosky" } else { "Afficher la barre des tâches de Kiosky" };
        menu.append(&MenuItem::with_id(app, "dock", label, true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?)?;
    Ok(menu)
}

pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let settings = app.state::<AppState>().settings.lock().unwrap().clone();
    let menu = tray_menu(app, &settings)?;

    let mut tray = TrayIconBuilder::with_id("toolbox")
        .tooltip("Kiosky")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "palette" => toggle_palette(app),
            "picker" => start_color_pick(app, false),
            "widget" => toggle_widget(app),
            "dock" => dock::toggle(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }
    tray.build(app)?;
    Ok(())
}
