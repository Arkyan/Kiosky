// En release, pas de console noire derrière l'application.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod app_windows;
mod apps;
mod audio;
mod bar;
mod calc;
mod cleaner;
mod colorpicker;
mod commands;
mod containers;
mod control;
mod converter;
mod devtools;
mod dock;
mod envvars;
mod expander;
mod icons;
mod launcher;
mod locks;
mod media;
mod migration;
mod monitor;
mod network;
mod notify;
mod popup;
mod ports;
mod preview;
mod projects;
mod search;
mod settings;
mod shell;
mod shortcuts;
mod ssh;
mod startmenu;
mod startup;
mod taskbar;
mod taskwindows;
mod tray;
mod units;
mod util;
mod widget;

use app_windows::show_main;
use settings::AppState;
use std::sync::Mutex;
use std::time::Duration;
use tauri::image::Image;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::ShortcutState;

fn main() {
    // Processus de secours de la barre de Windows : ni fenêtre, ni instance unique.
    if taskbar::run_guard() {
        return;
    }
    tauri::Builder::default()
        // Sinon, l'écoute du clavier (expander.rs) ne reçoit plus rien quand une fenêtre de Kiosky a le focus :
        // la touche Windows ne refermerait pas le menu des applis.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        // Doit être le premier plugin : une seule instance de l'app à la fois.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        shortcuts::on_shortcut(app, shortcut);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            migration::migrate_old_config(&dir);
            let path = dir.join("settings.json");
            let (settings, warning) = settings::load(&path);

            taskbar::init(&dir, settings.dock_active() && settings.dock_replace);
            migration::remove_old_autostart();
            expander::start();
            expander::configure(settings.expander_active(), &settings.snippets);
            let initial = settings.clone();

            app.manage(AppState { settings: Mutex::new(settings), path, warning: Mutex::new(warning) });
            // Après manage() : le gestionnaire de raccourcis lit les réglages.
            if let Err(e) = shortcuts::register_shortcuts(app.handle(), &initial) {
                eprintln!("{e}");
            }
            tray::build_tray(app.handle())?;
            search::refresh_apps(); // liste des applis prête avant la première recherche
            widget::start_guard();
            commands::updates::watch_app_updates(app.handle().clone());
            // En développement, la version locale n'a pas à être remplacée par la dernière publiée.
            if !cfg!(debug_assertions) {
                commands::updates::watch_updates(app.handle().clone());
            }

            let handle = app.handle().clone();
            let watcher = handle.clone();
            let detailed = move || {
                let widget = watcher.state::<AppState>().settings.lock().unwrap().widget_enabled;
                widget || watcher.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false))
            };
            monitor::start(detailed, move |sample, top| {
                let (tooltip, gauge) = {
                    let s = handle.state::<AppState>();
                    let s = s.settings.lock().unwrap();
                    (s.tooltip_active(), s.gauge_active())
                };
                if let Some(tray) = handle.tray_by_id("toolbox") {
                    if tooltip {
                        let _ = tray.set_tooltip(Some(monitor::tooltip(sample)));
                    }
                    if gauge {
                        let _ = tray.set_icon(Some(Image::new_owned(monitor::gauge_icon(sample.cpu), 32, 32)));
                    }
                }
                let _ = handle.emit_to("main", "monitor-sample", sample);
                let _ = handle.emit_to("main", "monitor-top", top);
                let _ = handle.emit_to("widget", "monitor-sample", sample);
                let _ = handle.emit_to("widget", "monitor-top", top);
                dock::emit_visible(&handle, "monitor-sample", sample);
                dock::emit_visible(&handle, "monitor-top", top);
                bar::widget_tick(&handle);
            });

            // Lancé au démarrage de Windows → reste discret dans la zone de notification.
            // La fenêtre principale d'abord : créée après la barre, elle s'ouvrait réduite.
            if !std::env::args().any(|a| a == "--minimized") {
                show_main(app.handle());
            }
            if initial.widget_enabled {
                bar::create_widget(app.handle());
            }
            if initial.dock_active() {
                dock::apply(app.handle(), &initial);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Fermer la fenêtre principale la détruit (elle sera recréée à la prochaine ouverture) ;
            // les autres sont seulement cachées. L'app continue dans la zone de notification.
            WindowEvent::CloseRequested { api, .. } if window.label() != "main" => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Focused(false) if window.label() == "palette" => {
                // Juste après sa création, le moteur web prend le focus à l'intérieur de la
                // fenêtre et Windows le signale comme une perte de focus : la palette se refermait
                // à sa première ouverture. On ne la cache donc que si une autre fenêtre est
                // vraiment passée au premier plan (clic ailleurs, Alt+Tab…).
                let w = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(60)); // le temps que Windows bascule
                    let own = w.hwnd().map(|h| h.0 as isize).unwrap_or(0);
                    if widget::foreground() != own {
                        let _ = w.hide();
                    }
                });
            }
            // Clic ailleurs : le menu de la barre des tâches se ferme (même délai que la palette).
            WindowEvent::Focused(false) if window.label() == "dockmenu" => {
                let w = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(60));
                    let own = w.hwnd().map(|h| h.0 as isize).unwrap_or(0);
                    if widget::foreground() != own {
                        dock::hide_menu(w.app_handle());
                    }
                });
            }
            // Menu des applis et centre de contrôle : comme la palette.
            WindowEvent::Focused(false) if matches!(window.label(), "start" | "control") => {
                popup::on_blur(window.app_handle(), window.label());
            }
            WindowEvent::Moved(pos) if window.label() == "widget" => bar::on_moved(window.app_handle(), pos.x, pos.y),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::get_settings_warning,
            commands::settings::dismiss_settings_warning,
            commands::palette::convert,
            commands::palette::hide_palette,
            commands::audio::get_mixer,
            commands::audio::set_master_volume,
            commands::audio::set_master_mute,
            commands::audio::set_app_volume,
            commands::audio::set_app_mute,
            commands::audio::apply_preset,
            commands::audio::get_audio_devices,
            commands::audio::set_app_output,
            commands::audio::get_mic,
            commands::audio::set_mic_mute,
            commands::audio::set_mic_volume,
            commands::audio::start_meters,
            commands::audio::stop_meters,
            commands::system::get_startup,
            commands::system::set_startup_enabled,
            commands::system::restart_as_admin,
            commands::system::pick_color,
            commands::system::scan_cleanup,
            commands::system::run_cleanup,
            commands::system::find_folders,
            commands::system::delete_folders,
            commands::system::pick_folder,
            commands::system::pick_lock_target,
            commands::system::check_locks,
            commands::dev::get_devtools,
            commands::dev::get_devtool_updates,
            commands::system::get_ports,
            commands::system::kill_process,
            commands::network::get_network,
            commands::network::get_public_ip,
            commands::network::dns_lookup,
            commands::network::flush_dns,
            commands::network::run_speedtest,
            commands::network::stop_speedtest,
            commands::network::get_hosts,
            commands::network::save_hosts,
            commands::network::undo_hosts,
            commands::network::get_ssh,
            commands::network::save_ssh,
            commands::network::undo_ssh,
            commands::network::ssh_connect,
            commands::network::ssh_open_project,
            commands::network::ssh_keygen,
            commands::network::ssh_send_key,
            commands::network::ssh_forget,
            commands::network::ssh_tunnel_start,
            commands::network::ssh_tunnel_stop,
            commands::network::ssh_tunnels_running,
            commands::system::get_monitor,
            commands::system::kill_processes,
            commands::system::open_url,
            commands::dev::get_openers,
            commands::dev::get_known_folders,
            commands::dev::get_wsl,
            commands::dev::wsl_action,
            commands::dev::get_docker,
            commands::dev::docker_action,
            commands::dev::docker_logs,
            commands::dev::start_docker_desktop,
            commands::dev::get_env,
            commands::dev::set_env,
            commands::dev::delete_env,
            commands::dev::undo_env,
            commands::dev::check_paths,
            commands::dev::get_projects,
            commands::dev::scan_projects,
            commands::dev::git_status,
            commands::dev::open_project,
            commands::dev::open_with,
            commands::palette::run_action,
            commands::palette::palette_home,
            commands::palette::get_icons,
            commands::palette::run_shell,
            bar::fit_widget,
            bar::taskbar_height,
            bar::get_battery,
            commands::audio::get_media,
            commands::audio::media_focus,
            bar::show_tip,
            bar::place_tip,
            bar::hide_tip,
            dock::get_dock_apps,
            dock::fit_dock,
            dock::open_dock_menu,
            dock::place_dock_menu,
            dock::close_dock_menu,
            dock::dock_action,
            dock::import_dock_pins,
            startmenu::get_start_apps,
            startmenu::hide_start_menu,
            notify::get_dock_tray,
            notify::dock_tray_click,
            preview::show_preview,
            preview::place_preview,
            preview::hide_preview,
            control::get_control,
            control::set_radio,
            control::set_brightness,
            control::get_timer,
            control::set_timer,
            control::fit_control,
            control::hide_control,
            commands::audio::media_control,
            commands::audio::get_volume,
            commands::settings::get_autostart,
            commands::settings::set_autostart,
            commands::assistant::ai_chat,
            commands::assistant::ai_stop,
            commands::assistant::ai_key_status,
            commands::assistant::ai_set_key,
            commands::assistant::ai_gemini_models,
            commands::palette::get_clipboard_text,
            commands::updates::get_app_updates,
            commands::updates::upgrade_app,
            commands::updates::check_update,
            commands::updates::pending_update,
            commands::updates::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("erreur au lancement de Kiosky")
        .run(|_app, event| {
            // Plus aucune fenêtre ouverte : on reste dans la zone de notification. « Quitter » passe
            // par app.exit(0), qui fournit un code de sortie et n'est donc pas bloqué ici.
            if let RunEvent::ExitRequested { api, code: None, .. } = &event {
                api.prevent_exit();
            }
            // Aucun tunnel SSH ne doit survivre à Kiosky.
            if let RunEvent::Exit = event {
                ssh::stop_all();
                taskbar::quit();
            }
        });
}
