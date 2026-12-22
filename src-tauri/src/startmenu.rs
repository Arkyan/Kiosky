//! Menu des applis : la recherche de la palette et la grille des applications, au-dessus de la barre
//! des tâches de Kiosky. S'ouvre depuis la barre, ou avec la touche Windows à la place du menu Démarrer.

use crate::app_windows::window;
use crate::{dock, search, widget};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{mpsc, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, SetWindowPos, HWND_TOPMOST, KBDLLHOOKSTRUCT, SWP_NOACTIVATE, WM_KEYDOWN, WM_SYSKEYDOWN,
};

/// Taille du menu, en pixels CSS
const SIZE: (f64, f64) = (640.0, 620.0);

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);
/// Un clic sur le bouton du menu lui fait d'abord perdre le focus, donc se fermer : ce clic ne doit
/// pas le rouvrir.
static CLOSED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

pub fn raw() -> isize {
    WINDOW.load(Ordering::SeqCst)
}

// ───────────────────────────── Fenêtre ─────────────────────────────

/// Position et taille (pixels physiques) dans `area`, au-dessus de `bar` si la barre est là.
fn bounds(area: (i32, i32, i32, i32), bar: Option<(i32, i32)>, scale: f64) -> (i32, i32, i32, i32) {
    let (left, top, right, bottom) = area;
    let gap = (8.0 * scale).round() as i32;
    let (center, floor) = bar.unwrap_or(((left + right) / 2, bottom));
    let w = ((SIZE.0 * scale) as i32).min(right - left - 2 * gap);
    let h = ((SIZE.1 * scale) as i32).min(floor - top - 2 * gap);
    let x = (center - w / 2).clamp(left + gap, right - w - gap);
    (x, floor - gap - h, w, h)
}

/// Crée la fenêtre à l'avance, pour que la première ouverture soit immédiate. Pas depuis le fil principal.
pub fn prepare(app: &AppHandle) {
    if let Some(h) = window(app, "start").and_then(|w| w.hwnd().ok()) {
        WINDOW.store(h.0 as isize, Ordering::SeqCst);
    }
}

fn show(app: &AppHandle) {
    prepare(app);
    let Some(w) = app.get_webview_window("start") else { return };
    let Ok(Some(m)) = w.primary_monitor() else { return };
    let area = m.work_area();
    let (x, y) = (area.position.x, area.position.y);
    let area = (x, y, x + area.size.width as i32, y + area.size.height as i32);
    let (x, y, width, height) = bounds(area, dock::anchor(), m.scale_factor());
    // Directement par Windows : tant que la fenêtre n'a jamais été montrée, Tauri compte une barre de
    // titre qu'elle n'a pas, et le menu débordait sur la barre.
    unsafe {
        let _ = SetWindowPos(HWND(raw() as _), HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE);
    }
    OPEN.store(true, Ordering::SeqCst);
    let _ = app.emit_to("start", "palette-open", ());
    let _ = w.show();
    // Windows peut refuser le premier plan un instant (menu Démarrer qui se ferme). Sans le focus, le
    // menu ne saurait pas quand se fermer : on insiste un peu, sinon on renonce.
    for _ in 0..12 {
        let _ = w.set_focus();
        std::thread::sleep(Duration::from_millis(40));
        if !is_open() || widget::foreground() == raw() {
            return;
        }
    }
    hide(app);
}

pub fn hide(app: &AppHandle) {
    if OPEN.swap(false, Ordering::SeqCst) {
        *CLOSED.lock().unwrap() = Some(Instant::now());
    }
    if let Some(w) = app.get_webview_window("start") {
        let _ = w.hide();
    }
}

/// Ouvre ou ferme le menu. Pas depuis le fil principal : la fenêtre est peut-être à créer.
pub fn toggle(app: &AppHandle) {
    let just_closed = CLOSED.lock().unwrap().take().is_some_and(|t| t.elapsed() < Duration::from_millis(400));
    if is_open() || just_closed { hide(app) } else { show(app) }
}

pub fn destroy(app: &AppHandle) {
    OPEN.store(false, Ordering::SeqCst);
    WINDOW.store(0, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("start") {
        let _ = w.destroy();
    }
}

// ───────────────────────────── Touche Windows ─────────────────────────────

/// La touche Windows ouvre ce menu plutôt que le menu Démarrer
static KEY_ON: AtomicBool = AtomicBool::new(false);
/// Touche Windows enfoncée, sans aucune autre touche jusqu'ici
static ALONE: AtomicBool = AtomicBool::new(false);
/// Dernière frappe reçue de la touche Windows encore enfoncée (elle se répète), en ms ; 0 : relâchée
static HELD: AtomicU32 = AtomicU32::new(0);
static PRESSED: OnceLock<Mutex<mpsc::Sender<()>>> = OnceLock::new();
/// Marque nos propres frappes, pour ne pas les traiter à nouveau
const TAG: usize = 0x4b69_6f73;

pub fn configure_key(app: &AppHandle, on: bool) {
    static START: Once = Once::new();
    if on {
        START.call_once(|| {
            let (tx, rx) = mpsc::channel();
            let _ = PRESSED.set(Mutex::new(tx));
            let app = app.clone();
            std::thread::spawn(move || {
                for () in rx {
                    toggle(&app);
                }
            });
        });
    }
    KEY_ON.store(on, Ordering::SeqCst);
}

fn is_win(vk: VIRTUAL_KEY) -> bool {
    vk == VK_LWIN || vk == VK_RWIN
}

fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

/// Menu Démarrer, recherche ou panneau de Windows au premier plan ?
fn windows_menu_open() -> bool {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(HWND(widget::foreground() as _), &mut class) } as usize;
    String::from_utf16_lossy(&class[..n]) == "Windows.UI.Core.CoreWindow"
}

/// Appelée par l'écoute du clavier (expander.rs) pour chaque touche. true : la frappe est retenue.
///
/// Windows ouvre le menu Démarrer quand sa touche est relâchée sans qu'aucune autre n'ait servi. On
/// laisse donc tout passer (Win+E, Win+L, Win+flèches…), et on ne retient que ce relâchement-là, rejoué
/// derrière une touche sans effet.
pub fn on_key(msg: u32, info: &KBDLLHOOKSTRUCT) -> bool {
    if !KEY_ON.load(Ordering::Relaxed) || info.dwExtraInfo == TAG {
        return false;
    }
    let vk = VIRTUAL_KEY(info.vkCode as u16);
    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
        if !is_win(vk) {
            ALONE.store(false, Ordering::Relaxed);
        } else {
            let last = HELD.swap(info.time.max(1), Ordering::Relaxed);
            // Une répétition suit de près. Au-delà, c'est une nouvelle frappe : après Win+L, le
            // relâchement ne nous parvient jamais.
            if last == 0 || info.time.wrapping_sub(last) > 1200 {
                ALONE.store(![VK_CONTROL, VK_SHIFT, VK_MENU].into_iter().any(is_down), Ordering::Relaxed);
            }
        }
        return false;
    }
    if !is_win(vk) {
        return false;
    }
    HELD.store(0, Ordering::Relaxed);
    // Menu Démarrer ouvert autrement : c'est à lui de se fermer.
    if !ALONE.swap(false, Ordering::Relaxed) || windows_menu_open() {
        return false;
    }
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: TAG } },
    };
    let none = VIRTUAL_KEY(0xE8); // code non attribué
    let inputs = [
        key(none, KEYBD_EVENT_FLAGS(0)),
        key(none, KEYEVENTF_KEYUP),
        key(vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
    ];
    if unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } != inputs.len() as u32 {
        return false; // refusé : la touche reste à Windows, plutôt que de paraître enfoncée
    }
    if let Some(tx) = PRESSED.get() {
        let _ = tx.lock().unwrap().send(());
    }
    true
}

// ───────────────────────────── Commandes ─────────────────────────────

#[derive(Serialize)]
pub struct StartApp {
    name: String,
    /// Action de la palette qui la lance, et identifiant de l'épingle dans la barre
    action: String,
}

/// Applications installées, sans doublon.
#[tauri::command]
pub fn get_start_apps() -> Vec<StartApp> {
    search::refresh_apps();
    let mut seen = std::collections::HashSet::new();
    search::start_apps()
        .into_iter()
        .filter(|(name, _)| seen.insert(name.to_lowercase()))
        .map(|(name, id)| StartApp { name, action: format!("app:{id}") })
        .collect()
}

#[tauri::command]
pub fn hide_start_menu(app: AppHandle) {
    hide(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement() {
        let screen = (0, 0, 1920, 1200);
        // Au-dessus de la barre, centré sur elle.
        assert_eq!(bounds(screen, Some((960, 1120)), 1.0), (640, 492, 640, 620));
        // Sans barre : en bas de la zone de travail.
        assert_eq!(bounds(screen, None, 1.0), (640, 572, 640, 620));
        // Petit écran : jamais plus haut que la place disponible.
        assert_eq!(bounds((0, 0, 1280, 600), Some((100, 540)), 1.0), (8, 8, 640, 524));
    }
}
