//! Barre des tâches de Kiosky : applications épinglées, fenêtres ouvertes et raccourcis vers les
//! modules. La liste des fenêtres vient de taskwindows.rs.
//!
//! Une barre par écran : « dock » sur le principal, puis « dock2 », « dock3 »… Un seul fil les fait
//! vivre : il les place, les cache ou les montre, et relit les fenêtres quand Windows signale un changement.

use crate::app_windows::{show_main, toggle_palette, window};
use crate::bar::release_tip;
use crate::commands::palette::run_action;
use crate::settings::{AppState, DockPin, Settings};
use crate::taskwindows::{self, App, Index, Tracker};
use crate::tray::tray_menu;
use crate::{notify, popup, preview, search, settings, startmenu, taskbar, util, widget};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetClassNameW, GetCursorPos, GetMessageW, GetWindowRect, IsIconic, IsWindowVisible, SetWindowPos,
    ShowWindowAsync, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    HWND_TOPMOST, MONITORINFOF_PRIMARY, MSG, OBJID_WINDOW, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WINEVENT_OUTOFCONTEXT,
};

/// Écart avec le bord de l'écran, en pixels CSS (barre détachée)
const GAP: f64 = 8.0;

/// La barre est affichée (réglage et module actifs)
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Quelque chose a changé dans les fenêtres : liste à relire
static DIRTY: AtomicBool = AtomicBool::new(true);
/// Un titre a changé. Moins pressé : certains terminaux animent le leur dix fois par seconde.
static RENAMED: AtomicBool = AtomicBool::new(false);
/// Dernière fenêtre utilisée, hors barre et menu : un clic sur la barre ne doit pas la faire oublier.
static LAST_ACTIVE: AtomicI64 = AtomicI64::new(0);
/// Une barre et l'écran où elle se trouve
#[derive(Clone)]
struct Bar {
    label: String,
    raw: isize,
    screen: RECT,
    /// Place voulue, qu'elle y soit déjà ou en chemin
    place: Option<RECT>,
}

/// Le fil qui fait vivre les barres
static LOOP: OnceLock<Thread> = OnceLock::new();

/// Réveille ce fil sans attendre son prochain passage.
fn wake() {
    if let Some(t) = LOOP.get() {
        t.unpark();
    }
}

/// Celle de l'écran principal en premier
static BARS: Mutex<Vec<Bar>> = Mutex::new(Vec::new());
static MENU: AtomicIsize = AtomicIsize::new(0);
/// Taille voulue par l'interface de chaque barre, en pixels CSS
static SIZES: Mutex<BTreeMap<String, (f64, f64)>> = Mutex::new(BTreeMap::new());
/// Barre au-dessus de laquelle s'ouvrent les menus
static ANCHOR: Mutex<String> = Mutex::new(String::new());
/// Une seule création ou fermeture de barres à la fois
static BUSY: Mutex<()> = Mutex::new(());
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
        // Toujours d'après les derniers réglages.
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
    let bars = {
        let mut bars = BARS.lock().unwrap();
        if bars.is_empty() && dock != 0 {
            bars.push(Bar { label: "dock".into(), raw: dock, screen: RECT::default(), place: None });
        }
        bars.clone()
    };
    bars.iter().for_each(|b| widget::square_corners(b.raw, s.dock_full));
    MENU.store(raw(app, "dockmenu"), Ordering::SeqCst);
    ACTIVE.store(dock != 0, Ordering::SeqCst);
    DIRTY.store(true, Ordering::SeqCst);
    static START: Once = Once::new();
    START.call_once(|| start(app.clone()));
    emit(app, "dock-config", ());
    popup::ALL.iter().for_each(|p| p.prepare(app));
    preview::prepare(app);
}

/// Envoie un événement à toutes les barres.
pub fn emit<T: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    let labels: Vec<String> = BARS.lock().unwrap().iter().map(|b| b.label.clone()).collect();
    for label in labels {
        let _ = app.emit_to(label.as_str(), event, payload.clone());
    }
}

/// La même chose, mais seulement aux barres affichées : inutile de redessiner celles qui sont effacées.
pub fn emit_visible<T: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    let bars = BARS.lock().unwrap().clone();
    for bar in bars.iter().filter(|b| unsafe { IsWindowVisible(HWND(b.raw as _)) }.as_bool()) {
        let _ = app.emit_to(bar.label.as_str(), event, payload.clone());
    }
}

/// Crée ou retire des barres pour en avoir `count`. Pas depuis le fil principal.
fn sync(app: &AppHandle, count: usize, full: bool) {
    let _busy = BUSY.lock().unwrap();
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    while BARS.lock().unwrap().len() > count {
        let Some(bar) = BARS.lock().unwrap().pop() else { break };
        remove(app, &bar);
    }
    let have = BARS.lock().unwrap().len(); // à part : dans le « for », le verrou resterait pris
    for i in have..count {
        let label = format!("dock{}", i + 1);
        let Some(h) = window(app, &label).and_then(|w| w.hwnd().ok()) else { return };
        let raw = h.0 as isize;
        widget::square_corners(raw, full);
        BARS.lock().unwrap().push(Bar { label, raw, screen: RECT::default(), place: None });
        // Ce qui a été envoyé pendant sa création ne lui est pas parvenu.
        emit(app, "dock-config", ());
    }
}

fn remove(app: &AppHandle, bar: &Bar) {
    if *ANCHOR.lock().unwrap() == bar.label {
        hide_menu(app);
        popup::ALL.iter().for_each(|p| p.hide(app));
        ANCHOR.lock().unwrap().clear();
    }
    preview::hide();
    taskbar::forget(bar.raw);
    release_tip(app, &bar.label);
    SIZES.lock().unwrap().remove(&bar.label);
    if let Some(w) = app.get_webview_window(&bar.label) {
        let _ = w.destroy();
    }
}

/// Place de la barre `label` à l'écran, pour poser une fenêtre au-dessus.
pub fn rect(label: &str) -> Option<RECT> {
    BARS.lock().unwrap().iter().find(|b| b.label == label)?.place
}

/// Place de la barre au-dessus de laquelle s'ouvrent les menus.
pub fn anchor() -> Option<RECT> {
    let label = ANCHOR.lock().unwrap().clone();
    rect(&label).or_else(|| rect("dock"))
}

/// Les menus s'ouvriront sur l'écran où se trouve la souris.
pub fn anchor_at_cursor() {
    let mut c = POINT::default();
    let _ = unsafe { GetCursorPos(&mut c) };
    let label = BARS.lock().unwrap().iter().find(|b| contains(&b.screen, &c)).map_or("dock".into(), |b| b.label.clone());
    *ANCHOR.lock().unwrap() = label;
}

fn contains(r: &RECT, p: &POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}

fn close(app: &AppHandle) {
    ACTIVE.store(false, Ordering::SeqCst);
    MENU.store(0, Ordering::SeqCst);
    let bars = std::mem::take(&mut *BARS.lock().unwrap());
    MENU_OPEN.lock().unwrap().0.clear();
    if app.get_webview_window("dock").is_none() {
        return;
    }
    taskbar::show(); // avant de détruire les fenêtres qui réservent l'espace
    // Celle de l'écran principal en dernier : l'infobulle part avec elle.
    bars.iter().rev().for_each(|b| remove(app, b));
    popup::ALL.iter().for_each(|p| p.destroy(app));
    preview::destroy(app);
    if let Some(w) = app.get_webview_window("dockmenu") {
        let _ = w.destroy();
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

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, _: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    if event == EVENT_OBJECT_NAMECHANGE {
        RENAMED.store(true, Ordering::Relaxed);
    } else {
        DIRTY.store(true, Ordering::Relaxed);
        wake();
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
        let _ = LOOP.set(std::thread::current());
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let started = Instant::now();
        let mut tracker = Tracker::default();
        let mut index = Index::default();
        let mut start_apps = Vec::new();
        let mut read_at: Option<Instant> = None;
        let mut motions: Vec<Motion> = Vec::new();
        let mut moving = false;
        let mut screens: Vec<Screen> = Vec::new();
        let mut screens_at: Option<Instant> = None;
        let mut synced: Option<Instant> = None;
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
                notify::tick(&app, false);
                taskbar::set_replaced_by(None, false);
                taskbar::show();
                std::thread::sleep(Duration::from_millis(400));
                read_at = None;
                motions.clear();
                continue;
            }
            if moving {
                widget::next_frame();
            } else {
                // Les changements arrivent par rafales : un court repos entre deux passages.
                std::thread::sleep(Duration::from_millis(15));
                std::thread::park_timeout(Duration::from_millis(45));
            }
            let (full, hide, replace, all, tray) = {
                let state = app.state::<AppState>();
                let s = state.settings.lock().unwrap();
                (s.dock_full, s.dock_hide, s.dock_replace, s.dock_all_screens, s.dock_tray)
            };
            if screens_at.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
                screens = list_screens();
                screens_at = Some(Instant::now());
            }
            let count = if all { screens.len() } else { screens.len().min(1) };
            // Écran branché ou débranché. En cas d'échec, on ne réessaie pas à chaque passage.
            if count > 0 && BARS.lock().unwrap().len() != count && synced.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                sync(&app, count, full);
                synced = Some(Instant::now());
            }
            moving = place(&screens, full, hide, replace, &mut motions);
            preview::tick();
            notify::tick(&app, replace && tray);

            // Un relevé de secours toutes les 2 s, au cas où un changement n'aurait pas été signalé.
            let age = read_at.map(|t| t.elapsed()).unwrap_or(Duration::MAX);
            let due = if DIRTY.load(Ordering::Relaxed) {
                Duration::from_millis(50)
            } else if RENAMED.load(Ordering::Relaxed) {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(2)
            };
            if age < due {
                continue;
            }
            let current = search::start_apps();
            // Au lancement, la liste des applications met une ou deux secondes à arriver.
            if current.is_empty() && started.elapsed() < Duration::from_secs(15) {
                continue;
            }
            DIRTY.store(false, Ordering::Relaxed);
            RENAMED.store(false, Ordering::Relaxed);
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
                emit(&app, "dock-apps", &apps);
            }
        }
    });
}

fn is_ours(h: isize) -> bool {
    BARS.lock().unwrap().iter().any(|b| b.raw == h) || h == MENU.load(Ordering::SeqCst) || h == preview::raw() || popup::ALL.iter().any(|p| h == p.raw())
}

/// Bureau et barre des tâches de Windows.
fn is_shell(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Alt+Tab ou la vue des tâches (Windows 11, puis Windows 10) : on est en train de changer de fenêtre.
fn is_switcher(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "TaskSwitcherWnd")
}

fn class_name(h: HWND) -> String {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut class) } as usize;
    String::from_utf16_lossy(&class[..n])
}

struct Screen {
    area: RECT,
    work: RECT,
    scale: f64,
    primary: bool,
}

/// Écrans branchés, le principal en premier, puis de gauche à droite.
fn list_screens() -> Vec<Screen> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut info).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (*(list.0 as *mut Vec<Screen>)).push(Screen {
                area: info.rcMonitor,
                work: info.rcWork,
                scale: x.max(96) as f64 / 96.0,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        true.into()
    }
    let mut list: Vec<Screen> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(HDC::default(), None, Some(each), LPARAM(&mut list as *mut _ as isize)) };
    list.sort_by_key(|s| (!s.primary, s.area.left, s.area.top));
    // Pour essayer à deux écrans avec un seul : ses deux moitiés comptent chacune pour un.
    if cfg!(debug_assertions) && list.len() == 1 && std::env::var_os("KIOSKY_SPLIT_SCREEN").is_some() {
        let s = &mut list[0];
        let middle = (s.area.left + s.area.right) / 2;
        let half = |r: RECT| RECT { left: middle, ..r };
        let second = Screen { area: half(s.area), work: half(s.work), scale: s.scale, primary: false };
        s.area.right = middle;
        s.work.right = middle;
        list.push(second);
    }
    list
}

/// Bas de `work` : la zone de travail d'un écran, juste au-dessus de la barre de Windows,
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

/// Tient les barres à leur place, et les montre ou les cache.
/// Renvoie true si l'une d'elles est en mouvement.
fn place(screens: &[Screen], full: bool, hide: bool, replace: bool, motions: &mut Vec<Motion>) -> bool {
    let bars: Vec<Bar> = {
        let mut bars = BARS.lock().unwrap();
        bars.iter_mut().zip(screens).for_each(|(b, s)| b.screen = s.area);
        bars.clone()
    };
    let sizes = SIZES.lock().unwrap().clone();
    if !bars.first().is_some_and(|b| sizes.contains_key(&b.label)) {
        return false; // l'interface n'a pas encore donné sa taille
    }
    let places: Vec<(usize, &Bar, RECT)> = bars
        .iter()
        .zip(screens)
        .enumerate()
        .filter_map(|(i, (b, s))| Some((i, b, target(if replace { &s.area } else { &s.work }, s.scale, *sizes.get(&b.label)?, full))))
        .collect();
    let allowed = if replace {
        // Une barre qui s'efface ne réserve rien. Sinon, autant d'écart au-dessus qu'en dessous.
        let strip = |b: &Bar, r: &RECT| RECT { top: r.top - (b.screen.bottom - r.bottom), ..b.screen };
        let strips: Vec<_> = places.iter().filter(|_| !hide).map(|(_, b, r)| (b.raw, strip(b, r))).collect();
        taskbar::hold(&strips, bars.len() > 1)
    } else {
        taskbar::show();
        true
    };
    motions.resize_with(bars.len(), Motion::default);
    let animate = widget::animations();
    let below = |s: &RECT| screens.iter().any(|o| o.area.top >= s.bottom && o.area.left < s.right && o.area.right > s.left);
    let mut moving = false;
    for (i, bar, want) in places {
        BARS.lock().unwrap().iter_mut().filter(|b| b.raw == bar.raw).for_each(|b| b.place = Some(want));
        // Remontrée un instant, la barre de Windows prend la place de la nôtre sur l'écran principal seulement.
        // Un écran en dessous : la barre y passerait en sortant du sien.
        moving |= place_one(bar, want, i > 0 || allowed, hide, i == 0 && replace, animate && !below(&bar.screen), &mut motions[i]);
    }
    moving
}

/// Mouvement d'une barre
#[derive(Default)]
struct Motion {
    /// Gauche, haut, largeur, hauteur du moment ; None : pas encore placée
    now: Option<[f64; 4]>,
    stepped: Option<Instant>,
    covered_since: Option<Instant>,
    /// Plus aucune fenêtre à la place de la barre
    free_since: Option<Instant>,
    /// Montrée au passage précédent
    shown: bool,
}

/// Rapproche `now` de `goal`, vite puis lentement. Renvoie true une fois arrivé.
fn approach(now: &mut [f64; 4], goal: [f64; 4], elapsed: f64) -> bool {
    let part = 1.0 - (-elapsed / 0.045).exp();
    let mut there = true;
    for (n, g) in now.iter_mut().zip(goal) {
        *n += (g - *n) * part;
        if (g - *n).abs() < 0.6 { *n = g } else { there = false }
    }
    there
}

fn place_one(bar: &Bar, want: RECT, allowed: bool, hide: bool, replaces: bool, animate: bool, motion: &mut Motion) -> bool {
    let (raw, screen) = (bar.raw, bar.screen);
    let own = HWND(raw as _);
    unsafe {
        let visible = IsWindowVisible(own).as_bool();
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let at_edge = contains(&RECT { top: screen.bottom - 2, ..screen }, &cursor);
        // Barre affichée : elle reste tant que la souris est dessus, ou entre elle et le bord.
        let over = visible && cursor.y >= want.top && cursor.y < screen.bottom && (want.left..want.right).contains(&cursor.x);
        let menu = (*ANCHOR.lock().unwrap() == bar.label
            && (!MENU_OPEN.lock().unwrap().0.is_empty() || popup::ALL.iter().any(|p| p.is_open())))
            || preview::is_open(&bar.label);
        let gone = !allowed || widget::fullscreen_app(raw);
        // Un court délai dans les deux sens : passer d'une fenêtre à l'autre ne fait pas clignoter la barre.
        let show = if allowed && hide && !at_edge && !menu && is_switcher(HWND(widget::foreground() as _)) {
            motion.free_since = None;
            motion.shown
        } else if gone {
            motion.free_since = None;
            false
        } else if !hide || at_edge || over || menu {
            motion.covered_since = None;
            true
        } else if covered(&want) {
            motion.free_since = None;
            motion.shown && motion.covered_since.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(350)
        } else {
            // Entre deux fenêtres, Windows n'en met aucune au premier plan pendant un instant.
            let free = motion.free_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(200);
            if free {
                motion.covered_since = None;
            }
            motion.shown || free
        };
        motion.shown = show;
        if bar.label == "dock" {
            taskbar::set_replaced_by(replaces.then_some((want, screen.left, screen.right)), !show);
        }

        // Effacée, elle descend sous le bord de l'écran. Devant un plein écran, elle disparaît d'un coup.
        let away = if show { 0 } else { screen.bottom - want.top };
        let goal = [want.left, want.top + away, want.right - want.left, want.bottom - want.top].map(f64::from);
        let from = motion.now.filter(|_| visible).unwrap_or([goal[0], screen.bottom as f64, goal[2], goal[3]]);
        let elapsed = motion.stepped.map_or(0.016, |t| t.elapsed().as_secs_f64()).min(0.034);
        motion.stepped = Some(Instant::now());
        let mut now = from;
        let there = if animate && !gone { approach(&mut now, goal, elapsed) } else { now = goal; true };
        motion.now = Some(now);
        if show || (visible && !there) {
            let [x, y, w, h] = now.map(|v| v.round() as i32);
            let mut real = RECT::default();
            let _ = GetWindowRect(own, &mut real);
            if real != (RECT { left: x, top: y, right: x + w, bottom: y + h }) {
                let _ = SetWindowPos(own, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
        if show && !visible {
            let _ = ShowWindowAsync(own, SW_SHOWNOACTIVATE);
            widget::keep_on_top(raw);
        } else if !show && visible && there {
            let _ = ShowWindowAsync(own, SW_HIDE);
        }
        !there && (show || visible)
    }
}

// ───────────────────────────── Commandes ─────────────────────────────

#[tauri::command]
pub fn get_dock_apps() -> Vec<App> {
    APPS.lock().unwrap().clone()
}

/// Taille du contenu d'une barre ; le fil de suivi la place au prochain passage.
#[tauri::command]
pub fn fit_dock(window: WebviewWindow, width: f64, height: f64) {
    SIZES.lock().unwrap().insert(window.label().to_string(), (width, height));
    wake();
}

/// Ouvre un menu au-dessus d'un élément de la barre, ou le ferme s'il est déjà ouvert pour lui.
#[tauri::command]
pub fn open_dock_menu(app: AppHandle, window: WebviewWindow, key: String, center: f64, items: serde_json::Value) {
    preview::hide();
    let key = format!("{} {key}", window.label());
    let open = MENU_OPEN.lock().unwrap().0 == key;
    let just_closed =
        MENU_CLOSED.lock().unwrap().take().is_some_and(|(k, at)| k == key && at.elapsed() < Duration::from_millis(400));
    if open || just_closed {
        hide_menu(&app);
        return;
    }
    *ANCHOR.lock().unwrap() = window.label().to_string();
    *MENU_OPEN.lock().unwrap() = (key, center);
    let _ = app.emit_to("dockmenu", "dock-menu", items);
}

/// Le menu connaît sa taille : il se pose au-dessus de la barre, sans sortir de l'écran.
#[tauri::command]
pub fn place_dock_menu(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    let (key, center) = MENU_OPEN.lock().unwrap().clone();
    let bar = ANCHOR.lock().unwrap().clone();
    let (Some(menu), Some(dock)) = (app.get_webview_window("dockmenu"), app.get_webview_window(&bar)) else {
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
    fn motion() {
        let goal = [100.0, 50.0, 600.0, 70.0];
        let mut now = [100.0, 130.0, 500.0, 70.0];
        let steps = (0..60).position(|_| approach(&mut now, goal, 0.016)).unwrap();
        assert_eq!(now, goal);
        assert!((8..20).contains(&steps), "{steps} images");
    }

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
