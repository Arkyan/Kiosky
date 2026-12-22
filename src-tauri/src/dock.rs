//! Barre des tâches de Kiosky : applications épinglées, fenêtres ouvertes et raccourcis vers les
//! modules. La liste des fenêtres vient de taskwindows.rs.
//!
//! Un seul fil fait vivre la barre : il la place, la cache ou la montre, et relit les fenêtres quand
//! Windows signale un changement.

use crate::app_windows::{show_main, toggle_palette, window};
use crate::bar::release_tip;
use crate::commands::palette::run_action;
use crate::settings::{AppState, DockPin, Settings};
use crate::taskwindows::{self, App, Index, Tracker};
use crate::tray::tray_menu;
use crate::{popup, preview, search, settings, startmenu, taskbar, util, widget};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetClassNameW, GetCursorPos, GetMessageW, GetWindowRect, IsIconic, IsWindowVisible, SetWindowPos,
    ShowWindowAsync, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    HWND_TOPMOST, MSG, OBJID_WINDOW, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WINEVENT_OUTOFCONTEXT,
};

/// Écart avec le bord de l'écran, en pixels CSS (barre détachée)
const GAP: f64 = 8.0;

/// La barre est affichée (réglage et module actifs)
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Quelque chose a changé dans les fenêtres : liste à relire
static DIRTY: AtomicBool = AtomicBool::new(true);
/// Dernière fenêtre utilisée, hors barre et menu : un clic sur la barre ne doit pas la faire oublier.
static LAST_ACTIVE: AtomicI64 = AtomicI64::new(0);
static DOCK: AtomicIsize = AtomicIsize::new(0);
static MENU: AtomicIsize = AtomicIsize::new(0);
/// Taille voulue par l'interface, en pixels CSS
static SIZE: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));
static APPS: Mutex<Vec<App>> = Mutex::new(Vec::new());
/// Menu ouvert : ce qui l'a ouvert (vide : fermé), et le milieu de cet élément dans la barre
static MENU_OPEN: Mutex<(String, f64)> = Mutex::new((String::new(), 0.0));
/// Dernier menu fermé : cliquer sur l'élément qui l'a ouvert lui fait d'abord perdre le focus, donc
/// se fermer ; ce clic ne doit pas le rouvrir.
static MENU_CLOSED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn raw(app: &AppHandle, label: &str) -> isize {
    app.get_webview_window(label).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0)
}

/// Crée, met à jour ou détruit la barre selon les réglages.
pub fn apply(app: &AppHandle, s: &Settings) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("toolbox"), tray_menu(app, s)) {
        let _ = tray.set_menu(Some(menu));
    }
    // Créer une fenêtre depuis le fil principal le bloquerait (voir bar::apply_widget).
    let app = app.clone();
    std::thread::spawn(move || {
        // Un seul changement à la fois, toujours d'après les derniers réglages.
        static BUSY: Mutex<()> = Mutex::new(());
        let _busy = BUSY.lock().unwrap();
        let s = app.state::<AppState>().settings.lock().unwrap().clone();
        if s.dock_active() { open(&app, &s) } else { close(&app) }
        startmenu::configure_key(&app, s.dock_active() && s.dock_winkey);
    });
}

fn open(app: &AppHandle, s: &Settings) {
    if app.get_webview_window("dock").is_none() {
        for label in ["dock", "dockmenu", "tip"] {
            window(app, label);
        }
    }
    let dock = raw(app, "dock");
    widget::square_corners(dock, s.dock_full);
    DOCK.store(dock, Ordering::SeqCst);
    MENU.store(raw(app, "dockmenu"), Ordering::SeqCst);
    ACTIVE.store(dock != 0, Ordering::SeqCst);
    DIRTY.store(true, Ordering::SeqCst);
    static START: Once = Once::new();
    START.call_once(|| start(app.clone()));
    let _ = app.emit_to("dock", "dock-config", ());
    popup::ALL.iter().for_each(|p| p.prepare(app));
    preview::prepare(app);
}

/// Place de la barre à l'écran, pour poser une fenêtre au-dessus.
pub fn rect() -> Option<RECT> {
    let raw = DOCK.load(Ordering::SeqCst);
    let mut r = RECT::default();
    // Sans taille donnée par l'interface, la barre n'est pas encore à sa place.
    if raw == 0 || SIZE.lock().unwrap().1 == 0.0 || unsafe { GetWindowRect(HWND(raw as _), &mut r) }.is_err() {
        return None;
    }
    Some(r)
}

fn close(app: &AppHandle) {
    ACTIVE.store(false, Ordering::SeqCst);
    DOCK.store(0, Ordering::SeqCst);
    MENU.store(0, Ordering::SeqCst);
    *SIZE.lock().unwrap() = (0.0, 0.0);
    MENU_OPEN.lock().unwrap().0.clear();
    if app.get_webview_window("dock").is_none() {
        return;
    }
    taskbar::show(); // avant de détruire la fenêtre qui réserve l'espace
    release_tip(app, "dock");
    popup::ALL.iter().for_each(|p| p.destroy(app));
    preview::destroy(app);
    for label in ["dockmenu", "dock"] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.destroy();
        }
    }
}

/// Modifie les réglages depuis Rust, puis prévient toutes les fenêtres.
fn update_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let state = app.state::<AppState>();
    let s = {
        let mut s = state.settings.lock().unwrap();
        change(&mut s);
        settings::save(&state.path, &s)?;
        s.clone()
    };
    apply(app, &s);
    let _ = app.emit("settings-changed", ());
    Ok(())
}

/// Afficher / masquer depuis le menu de l'icône.
pub fn toggle(app: &AppHandle) {
    if let Err(e) = update_settings(app, |s| s.dock_enabled = !s.dock_enabled) {
        eprintln!("Barre des tâches : {e}");
    }
}

// ───────────────────────────── Suivi ─────────────────────────────

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == 0 {
        DIRTY.store(true, Ordering::Relaxed);
    }
}

fn watch_events() {
    std::thread::spawn(|| unsafe {
        for (from, to) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE), // création, destruction, affichage, masquage
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let _ = SetWinEventHook(from, to, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
}

fn start(app: AppHandle) {
    watch_events();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let started = Instant::now();
        let mut tracker = Tracker::default();
        let mut index = Index::default();
        let mut start_apps = Vec::new();
        let mut read_at: Option<Instant> = None;
        let mut covered_since: Option<Instant> = None;
        let mut replaced = None;
        let mut move_widget: Option<Instant> = None;
        loop {
            // La barre flottante se pose sur la barre du bas, celle de Windows ou la nôtre : elle suit.
            let place_now = taskbar::replaced_by();
            if place_now != replaced {
                replaced = place_now;
                // Celle de Windows met un instant à reprendre sa place.
                move_widget = Some(Instant::now() + Duration::from_millis(if replaced.is_some() { 150 } else { 1000 }));
            }
            if move_widget.is_some_and(|t| Instant::now() >= t) {
                move_widget = None;
                let _ = app.emit_to("widget", "widget-config", ());
            }
            if !ACTIVE.load(Ordering::SeqCst) {
                // Aussi ici : ce fil a pu la masquer pendant que la barre se fermait.
                taskbar::set_replaced_by(None, false);
                taskbar::show();
                std::thread::sleep(Duration::from_millis(400));
                read_at = None;
                continue;
            }
            std::thread::sleep(Duration::from_millis(60));
            let (full, hide, replace) = {
                let state = app.state::<AppState>();
                let s = state.settings.lock().unwrap();
                (s.dock_full, s.dock_hide, s.dock_replace)
            };
            place(full, hide, replace, &mut covered_since);
            preview::tick();

            // Un relevé de secours toutes les 2 s, au cas où un changement n'aurait pas été signalé.
            let age = read_at.map(|t| t.elapsed()).unwrap_or(Duration::MAX);
            if age < Duration::from_millis(120) || (!DIRTY.load(Ordering::Relaxed) && age < Duration::from_secs(2)) {
                continue;
            }
            let current = search::start_apps();
            // Au lancement, la liste des applications met une ou deux secondes à arriver.
            if current.is_empty() && started.elapsed() < Duration::from_secs(15) {
                continue;
            }
            DIRTY.store(false, Ordering::Relaxed);
            read_at = Some(Instant::now());
            if current != start_apps {
                index = Index::load(&current);
                start_apps = current;
                tracker.forget_names();
            }
            let fg = widget::foreground();
            if fg != 0 && !is_ours(fg) && !is_shell(HWND(fg as _)) {
                LAST_ACTIVE.store(fg as i64, Ordering::SeqCst);
            }
            // Le bureau au premier plan : plus aucune fenêtre n'est active.
            let active = if fg != 0 && !is_ours(fg) && is_shell(HWND(fg as _)) { 0 } else { LAST_ACTIVE.load(Ordering::SeqCst) };
            let pins = app.state::<AppState>().settings.lock().unwrap().dock_pins.clone();
            let main = raw(&app, "main") as i64;
            let apps = tracker.apps(&index, &pins, active, (main != 0).then_some(main));
            let changed = {
                let mut shown = APPS.lock().unwrap();
                let changed = *shown != apps;
                shown.clone_from(&apps);
                changed
            };
            if changed {
                let _ = app.emit_to("dock", "dock-apps", &apps);
            }
        }
    });
}

fn is_ours(h: isize) -> bool {
    h == DOCK.load(Ordering::SeqCst) || h == MENU.load(Ordering::SeqCst) || h == preview::raw() || popup::ALL.iter().any(|p| h == p.raw())
}

/// Bureau et barre des tâches de Windows.
fn is_shell(h: HWND) -> bool {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut class) } as usize;
    matches!(
        String::from_utf16_lossy(&class[..n]).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

/// Bas de `work` : la zone de travail de l'écran principal, juste au-dessus de la barre de Windows,
/// ou l'écran entier quand elle est masquée.
fn target(work: &RECT, scale: f64, size: (f64, f64), full: bool) -> RECT {
    let gap = if full { 0 } else { (GAP * scale).round() as i32 };
    let max = work.right - work.left - 2 * gap;
    let width = if full { max } else { ((size.0 * scale).ceil() as i32).min(max) };
    let height = (size.1 * scale).ceil() as i32;
    let left = work.left + (work.right - work.left - width) / 2;
    let top = work.bottom - gap - height;
    RECT { left, top, right: left + width, bottom: top + height }
}

fn overlaps(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// La fenêtre utilisée passe-t-elle sur la place de la barre ?
fn covered(place: &RECT) -> bool {
    let fg = widget::foreground();
    let h = HWND(fg as _);
    if fg == 0 || is_ours(fg) || is_shell(h) || unsafe { IsIconic(h) }.as_bool() {
        return false;
    }
    let mut r = RECT::default();
    // Le cadre visible : les fenêtres ont des bords invisibles de quelques pixels.
    let ok = unsafe {
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32)
    };
    ok.is_ok() && overlaps(&r, place)
}

/// Tient la barre à sa place, et la montre ou la cache.
fn place(full: bool, hide: bool, replace: bool, covered_since: &mut Option<Instant>) {
    let raw = DOCK.load(Ordering::SeqCst);
    let size = *SIZE.lock().unwrap();
    if raw == 0 || size.1 == 0.0 {
        return; // l'interface n'a pas encore donné sa taille
    }
    let own = HWND(raw as _);
    unsafe {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool() {
            return;
        }
        let screen = info.rcMonitor;
        let base = if replace { screen } else { info.rcWork };
        let want = target(&base, GetDpiForWindow(own).max(96) as f64 / 96.0, size, full);
        let allowed = if replace {
            // Une barre qui s'efface ne réserve rien. Sinon, autant d'écart au-dessus qu'en dessous.
            let height = (want.bottom - want.top) + 2 * (screen.bottom - want.bottom);
            taskbar::hold(raw, &screen, (!hide).then_some(height))
        } else {
            taskbar::show();
            true
        };
        let mut now = RECT::default();
        let _ = GetWindowRect(own, &mut now);
        if now != want {
            let (w, h) = (want.right - want.left, want.bottom - want.top);
            let _ = SetWindowPos(own, HWND_TOPMOST, want.left, want.top, w, h, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }

        let visible = IsWindowVisible(own).as_bool();
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let at_edge = cursor.y >= screen.bottom - 2 && (screen.left..screen.right).contains(&cursor.x);
        // Barre affichée : elle reste tant que la souris est dessus, ou entre elle et le bord.
        let over = visible && cursor.y >= want.top && cursor.y < screen.bottom && (want.left..want.right).contains(&cursor.x);
        let menu = !MENU_OPEN.lock().unwrap().0.is_empty() || popup::ALL.iter().any(|p| p.is_open());
        let show = if !allowed || widget::fullscreen_app(raw) {
            false
        } else if !hide || at_edge || over || menu || !covered(&want) {
            *covered_since = None;
            true
        } else {
            // Un court délai : passer d'une fenêtre à l'autre ne fait pas clignoter la barre.
            covered_since.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(350)
        };
        taskbar::set_replaced_by(replace.then_some((want, screen.left, screen.right)), !show);
        if show != visible {
            let _ = ShowWindowAsync(own, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if show {
                widget::keep_on_top(raw);
            }
        }
    }
}

// ───────────────────────────── Commandes ─────────────────────────────

#[tauri::command]
pub fn get_dock_apps() -> Vec<App> {
    APPS.lock().unwrap().clone()
}

/// Taille du contenu de la barre ; le fil de suivi la place au prochain passage.
#[tauri::command]
pub fn fit_dock(width: f64, height: f64) {
    *SIZE.lock().unwrap() = (width, height);
}

/// Ouvre un menu au-dessus d'un élément de la barre, ou le ferme s'il est déjà ouvert pour lui.
#[tauri::command]
pub fn open_dock_menu(app: AppHandle, key: String, center: f64, items: serde_json::Value) {
    preview::hide();
    let open = MENU_OPEN.lock().unwrap().0 == key;
    let just_closed =
        MENU_CLOSED.lock().unwrap().take().is_some_and(|(k, at)| k == key && at.elapsed() < Duration::from_millis(400));
    if open || just_closed {
        hide_menu(&app);
        return;
    }
    *MENU_OPEN.lock().unwrap() = (key, center);
    let _ = app.emit_to("dockmenu", "dock-menu", items);
}

/// Le menu connaît sa taille : il se pose au-dessus de la barre, sans sortir de l'écran.
#[tauri::command]
pub fn place_dock_menu(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    let (key, center) = MENU_OPEN.lock().unwrap().clone();
    let (Some(menu), Some(dock)) = (app.get_webview_window("dockmenu"), app.get_webview_window("dock")) else {
        return Ok(());
    };
    if key.is_empty() {
        return Ok(()); // refermé entre-temps
    }
    menu.set_size(LogicalSize::new(width.ceil(), height.ceil())).map_err(|e| e.to_string())?;
    let scale = dock.scale_factor().map_err(|e| e.to_string())?;
    let bar = dock.outer_position().map_err(|e| e.to_string())?;
    let (w, h) = ((width.ceil() * scale) as i32, (height.ceil() * scale) as i32);
    let gap = (GAP * scale) as i32;
    let mut x = bar.x + (center * scale) as i32 - w / 2;
    if let Ok(Some(m)) = dock.current_monitor() {
        let left = m.position().x + gap;
        x = x.clamp(left, (m.position().x + m.size().width as i32 - w - gap).max(left));
    }
    menu.set_position(PhysicalPosition::new(x, bar.y - h - gap)).map_err(|e| e.to_string())?;
    menu.show().map_err(|e| e.to_string())?;
    menu.set_focus().map_err(|e| e.to_string())
}

pub fn hide_menu(app: &AppHandle) {
    let key = std::mem::take(&mut MENU_OPEN.lock().unwrap().0);
    if !key.is_empty() {
        *MENU_CLOSED.lock().unwrap() = Some((key, Instant::now()));
    }
    if let Some(w) = app.get_webview_window("dockmenu") {
        let _ = w.hide();
    }
}

#[tauri::command]
pub fn close_dock_menu(app: AppHandle) {
    hide_menu(&app);
}

/// Application affichée dans la barre.
pub fn app(id: &str) -> Option<App> {
    APPS.lock().unwrap().iter().find(|a| a.id == id).cloned()
}

fn find_app(id: &str) -> Result<App, String> {
    app(id).ok_or_else(|| "Application introuvable".into())
}

/// Clic sur la barre ou dans son menu. Ce qui n'est pas propre à la barre est une action de la palette.
#[tauri::command]
pub async fn dock_action(app: AppHandle, state: State<'_, AppState>, action: String) -> Result<(), String> {
    hide_menu(&app);
    let (verb, arg) = action.split_once(':').unwrap_or((action.as_str(), ""));
    let window = || arg.parse::<i64>().map_err(|_| "Fenêtre invalide".to_string());
    match verb {
        // Comme sur la barre de Windows : la fenêtre active se réduit, une autre passe devant.
        "toggle" => {
            let hwnd = window()?;
            let active = APPS.lock().unwrap().iter().flat_map(|a| &a.windows).any(|w| w.hwnd == hwnd && w.active);
            if active { taskwindows::minimize(hwnd) } else { taskwindows::focus(hwnd) }
        }
        "focus" => taskwindows::focus(window()?),
        "close" => taskwindows::close(window()?),
        "closeall" => find_app(arg)?.windows.iter().try_for_each(|w| taskwindows::close(w.hwnd)),
        "launch" => match arg.split_once(':') {
            // Seulement un programme que la barre affiche, jamais un chemin arbitraire.
            Some(("exe", path)) => util::shell_open(find_app(&format!("exe:{path}")).map(|_| path)?),
            _ => run_action(app.clone(), state, arg.to_string()).await,
        },
        "pin" => {
            // Une application de la barre, ou du menu des applis.
            let listed = || search::start_apps().into_iter().find(|(_, id)| arg.strip_prefix("app:") == Some(id));
            let pin = match find_app(arg) {
                Ok(a) => DockPin { id: a.id, name: a.name },
                Err(e) => listed().map(|(name, _)| DockPin { id: arg.to_string(), name }).ok_or(e)?,
            };
            update_settings(&app, |s| {
                if !s.dock_pins.iter().any(|p| p.id == pin.id) {
                    s.dock_pins.push(pin);
                }
            })
        }
        "unpin" => update_settings(&app, |s| s.dock_pins.retain(|p| p.id != arg)),
        "hide" => update_settings(&app, |s| s.dock_enabled = false),
        "start" => {
            std::thread::spawn(move || popup::START.toggle(&app));
            Ok(())
        }
        "control" => {
            std::thread::spawn(move || popup::CONTROL.toggle(&app));
            Ok(())
        }
        "palette" => {
            // Depuis un autre fil : la palette est peut-être à créer.
            std::thread::spawn(move || toggle_palette(&app));
            Ok(())
        }
        // Remontre un instant la barre de Windows : icônes de notification, Wi-Fi, volume.
        "wintaskbar" => {
            taskbar::peek();
            Ok(())
        }
        "quit" => {
            app.exit(0);
            Ok(())
        }
        "main" => {
            std::thread::spawn(move || show_main(&app));
            Ok(())
        }
        _ => run_action(app.clone(), state, action).await,
    }
}

/// Ajoute à la barre les applications épinglées à celle de Windows. Renvoie le nombre d'ajouts.
#[tauri::command]
pub async fn import_dock_pins(app: AppHandle) -> Result<usize, String> {
    let pins = crate::commands::blocking(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        Ok(taskwindows::windows_pins(&Index::load(&search::start_apps())))
    })
    .await?;
    let mut added = 0;
    update_settings(&app, |s| {
        for p in pins {
            if !s.dock_pins.iter().any(|q| q.id == p.id) {
                s.dock_pins.push(p);
                added += 1;
            }
        }
    })?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let rect = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        assert_eq!(target(&work, 1.0, (600.0, 56.0), false), rect(660, 968, 1260, 1024));
        assert_eq!(target(&work, 1.5, (600.0, 56.0), false), rect(510, 936, 1410, 1020));
        // Trop d'applications : jamais plus large que l'écran.
        assert_eq!(target(&work, 1.0, (5000.0, 56.0), false), rect(8, 968, 1912, 1024));
        assert_eq!(target(&work, 1.0, (600.0, 48.0), true), rect(0, 984, 1920, 1032));
        assert!(overlaps(&work, &rect(660, 968, 1260, 1024)));
        assert!(!overlaps(&rect(0, 0, 1920, 968), &rect(660, 968, 1260, 1024)));
    }
}
