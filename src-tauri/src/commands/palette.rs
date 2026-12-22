//! Palette : recherche, commandes « > » et actions des résultats.

use crate::commands::{blocking, projects_cache};
use crate::settings::AppState;
use crate::shortcuts::start_color_pick;
use crate::app_windows::show_main;
use crate::{converter, icons, launcher, ports, search, projects, settings, shell, ssh, util};
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub async fn convert(state: State<'_, AppState>, input: String) -> Result<Vec<converter::ConvResult>, String> {
    let settings = state.settings.lock().unwrap().clone();
    // « >ipconfig » : une commande, rien d'autre.
    if settings.source_on("shell") && input.trim_start().starts_with('>') {
        return Ok(search::shell(&input, &settings.shell_history));
    }
    // « gh tauri » : recherche web directe.
    if settings.source_on("web") {
        if let Some(web) = search::web(&input) {
            return Ok(web);
        }
    }
    // « kill 3000 » / « port 3000 » : la commande suffit, pas de recherche d'applis.
    if settings.module_on("ports") {
        if let Some(list) = converter::port_commands(input.trim()) {
            return Ok(list);
        }
    }
    // « ip » : adresses locale et publique.
    if settings.module_on("network") {
        if let Some(list) = converter::ip_commands(input.trim()).await {
            return Ok(list);
        }
    }
    let mut out = if settings.source_on("calc") { converter::convert(&input).await } else { Vec::new() };
    let projects = projects::load_cache(&projects_cache(&state));
    out.extend(search::search(&input, &settings, &projects));
    // En dernier recours, comme le menu Démarrer : chercher sur le web.
    if settings.source_on("web") {
        if let Some(web) = search::web_fallback(&input) {
            out.push(web);
        }
    }
    Ok(out)
}

/// Exécute une commande « > » et renvoie sa sortie (retenue dans l'historique).
#[tauri::command]
pub async fn run_shell(state: State<'_, AppState>, cmd: String) -> Result<shell::ShellOutput, String> {
    let cmd = cmd.trim().to_string();
    if cmd.is_empty() {
        return Err("Commande vide".into());
    }
    {
        let mut s = state.settings.lock().unwrap();
        s.shell_history.retain(|c| c != &cmd);
        s.shell_history.insert(0, cmd.clone());
        s.shell_history.truncate(20);
        let _ = settings::save(&state.path, &s);
    }
    blocking(move || shell::run(&cmd)).await
}

/// Icônes des résultats de la palette (action → image PNG en data URL).
#[tauri::command]
pub async fn get_icons(actions: Vec<String>) -> Result<std::collections::HashMap<String, String>, String> {
    blocking(move || Ok(icons::icons(actions))).await
}

/// Palette vide : les éléments les plus souvent ouverts.
#[tauri::command]
pub fn palette_home(state: State<'_, AppState>) -> Vec<converter::ConvResult> {
    let settings = state.settings.lock().unwrap().clone();
    search::home(&settings, &projects::load_cache(&projects_cache(&state)))
}

#[tauri::command]
pub fn hide_palette(app: AppHandle) {
    if let Some(w) = app.get_webview_window("palette") {
        let _ = w.hide();
    }
}

/// Action d'un résultat de la palette (voir `ConvResult::action`).
#[tauri::command]
pub async fn run_action(app: AppHandle, state: State<'_, AppState>, action: String) -> Result<(), String> {
    let (verb, arg) = action.split_once(':').unwrap_or((action.as_str(), ""));
    let arg = arg.to_string();
    match verb {
        "kill" => {
            let pid: u32 = arg.parse().map_err(|_| "PID invalide".to_string())?;
            return blocking(move || ports::kill(pid)).await;
        }
        "open" => return util::open_local_url(&arg),
        "app" => {
            // shell:AppsFolder lance aussi bien les applis du Store que les programmes classiques.
            std::process::Command::new("explorer.exe")
                .arg(format!("shell:AppsFolder\\{arg}"))
                .spawn()
                .map_err(|e| format!("Impossible de lancer l'application : {e}"))?;
        }
        "project" => {
            let (editor, path) = arg.split_once('|').ok_or("Action invalide")?;
            let (editor, path) = (editor.to_string(), path.to_string());
            let p = path.clone();
            blocking(move || launcher::open_with(&editor, &p)).await?;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            state.settings.lock().unwrap().project_opened.insert(path, now);
        }
        "openwith" => {
            let (opener, path) = arg.split_once('|').ok_or("Action invalide")?;
            let (opener, path) = (opener.to_string(), path.to_string());
            blocking(move || launcher::open_with(&opener, &path)).await?;
        }
        "uri" => {
            if !(arg.starts_with("ms-settings:") || arg == "windowsdefender:") {
                return Err("Adresse non autorisée".into());
            }
            util::shell_open(&arg)?;
        }
        "run" => {
            // Seulement les outils connus de la liste, jamais une commande arbitraire.
            if !search::TOOLS.iter().any(|(_, cmd, _)| *cmd == arg) {
                return Err("Outil inconnu".into());
            }
            util::shell_open(&arg)?;
        }
        "system" => system_action(&arg)?,
        "web" => {
            if !arg.starts_with("https://") {
                return Err("Adresse non autorisée".into());
            }
            util::shell_open(&arg)?;
        }
        "shellterm" => {
            {
                let mut s = state.settings.lock().unwrap();
                s.shell_history.retain(|c| c != &arg);
                s.shell_history.insert(0, arg.clone());
                s.shell_history.truncate(20);
            }
            shell::open_in_terminal(&arg)?;
            return Ok(()); // une commande ponctuelle : pas de compteur d'usage
        }
        "ssh" => blocking(move || ssh::connect(&arg, false)).await?,
        "sshcode" => blocking(move || ssh::connect(&arg, true)).await?,
        "sshproj" | "sshprojcode" => {
            let (host, path) = arg.split_once('|').ok_or("Action invalide")?;
            let (host, path, vscode) = (host.to_string(), path.to_string(), verb == "sshprojcode");
            blocking(move || ssh::open_project(&host, &path, vscode)).await?
        }
        "page" => {
            show_main(&app);
            let _ = app.emit_to("main", "navigate", arg.clone());
        }
        "pick" => {
            // Laisse la palette se fermer avant que la loupe n'apparaisse.
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                start_color_pick(&app, false);
            });
        }
        _ => return Err(format!("Action inconnue : {action}")),
    }
    let mut s = state.settings.lock().unwrap();
    *s.launch_counts.entry(action.clone()).or_insert(0) += 1;
    settings::save(&state.path, &s)
}

fn system_action(what: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let shutdown = |args: &[&str]| {
        Command::new("shutdown.exe")
            .args(args)
            .creation_flags(util::CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    match what {
        "lock" => unsafe { windows::Win32::System::Shutdown::LockWorkStation() }.map_err(|e| e.to_string()),
        "sleep" => {
            // Après un court délai : le temps que la palette se ferme.
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(400));
                unsafe {
                    windows::Win32::System::Power::SetSuspendState(false, false, false);
                }
            });
            Ok(())
        }
        "restart" => shutdown(&["/r", "/t", "0"]),
        "shutdown" => shutdown(&["/s", "/t", "0"]),
        "logoff" => shutdown(&["/l"]),
        "recycle" => util::shell_open("shell:RecycleBinFolder"),
        _ => Err(format!("Action système inconnue : {what}")),
    }
}

#[tauri::command]
pub fn get_clipboard_text() -> Option<String> {
    util::get_clipboard()
}
