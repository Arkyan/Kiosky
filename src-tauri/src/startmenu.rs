//! Menu des applis : la recherche de la palette et la grille des applications, au-dessus de la barre
//! des tâches de Kiosky. S'ouvre depuis la barre, ou avec la touche Windows à la place du menu Démarrer.

use crate::{popup, search, widget};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Mutex, Once, OnceLock};
use tauri::AppHandle;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, KBDLLHOOKSTRUCT, WM_KEYDOWN, WM_SYSKEYDOWN,
};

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
                    popup::START.toggle(&app);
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
    popup::START.hide(&app);
}
