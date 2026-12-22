//! Icônes de notification dans la barre de Kiosky.
//!
//! Une application pose son icône en écrivant à la fenêtre de la barre de Windows, qu'elle cherche par
//! sa classe. On en ouvre une de la même classe, invisible et devant : on reçoit ces messages, on les
//! note, et on les transmet tels quels à la vraie. L'Explorateur reste donc à jour : si Kiosky s'arrête,
//! notre fenêtre disparaît et tout continue avec lui.

use crate::{dock, icons, taskbar};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{NIN_SELECT, NOTIFYICON_VERSION_4};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Volume, réseau et batterie : déjà dans le centre de contrôle.
const SYSTEM: [u128; 3] = [
    0x7820AE73_23E3_4229_82C1_E41CB67D5B9C,
    0x7820AE74_23E3_4229_82C1_E41CB67D5B9C,
    0x7820AE75_23E3_4229_82C1_E41CB67D5B9C,
];

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static DIRTY: AtomicBool = AtomicBool::new(false);
static ICONS: Mutex<Vec<Icon>> = Mutex::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);
/// Dernier clic sur une icône : les applications demandent où elle est pour y ouvrir leur fenêtre.
static CLICKED: Mutex<Option<(u32, POINT)>> = Mutex::new(None);

#[derive(Clone, Default)]
struct Icon {
    id: u32,
    window: u32,
    uid: u32,
    guid: u128,
    /// Message à envoyer à la fenêtre pour un clic
    callback: u32,
    version: u32,
    hidden: bool,
    tip: String,
    image: String,
}

/// Une icône, pour l'interface
#[derive(Clone, Serialize)]
pub struct TrayIcon {
    id: u32,
    tip: String,
    image: String,
}

// ───────────────────────────── Messages ─────────────────────────────

/// Ce qu'une application demande (Shell_NotifyIcon) : en-tête de 8 octets, puis NOTIFYICONDATAW avec
/// des handles sur 32 bits, quelle que soit l'application.
struct Request<'a>(&'a [u8]);

impl Request<'_> {
    fn u32(&self, at: usize) -> u32 {
        self.0.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
    }

    fn verb(&self) -> u32 {
        self.u32(4)
    }

    fn window(&self) -> u32 {
        self.u32(12)
    }

    fn uid(&self) -> u32 {
        self.u32(16)
    }

    /// NIF_MESSAGE 1, NIF_ICON 2, NIF_TIP 4, NIF_STATE 8, NIF_GUID 0x20
    fn has(&self, flag: u32) -> bool {
        self.u32(20) & flag != 0
    }

    fn tip(&self) -> String {
        let units: Vec<u16> = self.0.get(32..288).unwrap_or_default().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(units.split(|c| *c == 0).next().unwrap_or_default()).trim().to_string()
    }

    fn guid(&self) -> u128 {
        if self.has(0x20) { guid_at(self.0, 944) } else { 0 }
    }
}

fn guid_at(bytes: &[u8], at: usize) -> u128 {
    let Some(b) = bytes.get(at..at + 16) else { return 0 };
    let head = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u128;
    let (mid, high) = (u16::from_le_bytes([b[4], b[5]]) as u128, u16::from_le_bytes([b[6], b[7]]) as u128);
    let tail = u64::from_be_bytes(b[8..16].try_into().unwrap()) as u128;
    head << 96 | mid << 80 | high << 64 | tail
}

fn find(list: &[Icon], window: u32, uid: u32, guid: u128) -> Option<usize> {
    list.iter().position(|i| if guid != 0 { i.guid == guid } else { i.window == window && i.uid == uid })
}

/// Met la liste à jour. Renvoie true si l'icône est connue. `image` lit une icône de Windows.
fn update(list: &mut Vec<Icon>, r: &Request, image: impl Fn(u32) -> Option<String>) -> bool {
    if r.0.len() < 960 {
        return false; // incomplet
    }
    let known = find(list, r.window(), r.uid(), r.guid());
    match r.verb() {
        // NIM_ADD, NIM_MODIFY : une icône modifiée avant qu'on l'ait vue arriver est ajoutée aussi.
        0 | 1 => {
            let at = known.unwrap_or_else(|| {
                list.push(Icon { id: NEXT.fetch_add(1, Ordering::Relaxed), ..Default::default() });
                list.len() - 1
            });
            let i = &mut list[at];
            (i.window, i.uid, i.guid) = (r.window(), r.uid(), r.guid());
            if r.has(1) {
                i.callback = r.u32(24);
            }
            if r.has(2) {
                i.image = image(r.u32(28)).unwrap_or_default();
            }
            if r.has(4) {
                i.tip = r.tip();
            }
            if r.has(8) && r.u32(292) & 1 != 0 {
                i.hidden = r.u32(288) & 1 != 0;
            }
            true
        }
        // NIM_DELETE
        2 => known.map(|i| list.remove(i)).is_some(),
        // NIM_SETVERSION
        4 => known.map(|i| list[i].version = r.u32(808)).is_some(),
        _ => known.is_some(),
    }
}

/// Une application demande où est son icône (Shell_NotifyIconGetRect).
fn locate(bytes: &[u8]) -> Option<LRESULT> {
    let r = Request(bytes);
    let at = {
        let list = ICONS.lock().unwrap();
        list[find(&list, r.u32(16), r.u32(20), guid_at(bytes, 24))?].id
    };
    let rect = match *CLICKED.lock().unwrap() {
        Some((id, p)) if id == at => RECT { left: p.x - 12, top: p.y - 12, right: p.x + 12, bottom: p.y + 12 },
        _ => {
            let bar = dock::rect("dock")?;
            RECT { left: bar.right - 24, right: bar.right, ..bar }
        }
    };
    let pair = |a: i32, b: i32| LRESULT(((a as u16 as u32) | (b as u16 as u32) << 16) as i32 as isize);
    // Deux demandes : le coin, puis la taille.
    Some(if r.verb() == 1 { pair(rect.left, rect.top) } else { pair(rect.right - rect.left, rect.bottom - rect.top) })
}

unsafe fn forward(msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(real) = taskbar::tray() else { return LRESULT(0) };
    let mut result = 0usize;
    SendMessageTimeoutW(real, msg, w, l, SMTO_ABORTIFHUNG, 2000, Some(&mut result));
    LRESULT(result as isize)
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let data = &*(l.0 as *const COPYDATASTRUCT);
            let bytes = if data.lpData.is_null() { &[][..] } else { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
            match data.dwData {
                1 => {
                    let r = Request(bytes);
                    let own = pid(r.window()) == std::process::id(); // notre propre icône : la barre suffit
                    let known = !own && update(&mut ICONS.lock().unwrap(), &r, |icon| icons::from_handle(icon as isize));
                    DIRTY.store(true, Ordering::Relaxed);
                    let answer = forward(msg, w, l);
                    // L'Explorateur refuse d'ajouter une icône qu'il a déjà : l'application n'a pas à le savoir.
                    if known { LRESULT(1) } else { answer }
                }
                3 => locate(bytes).unwrap_or_else(|| forward(msg, w, l)),
                _ => forward(msg, w, l),
            }
        }
        // Commandes que certains programmes envoient à la barre de Windows.
        WM_COMMAND | WM_USER..=0xBFFF => forward(msg, w, l),
        WM_TIMER => {
            // L'Explorateur relancé, sa barre repasse devant.
            if FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|first| first != h) {
                let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            // Application arrêtée sans retirer son icône.
            let mut list = ICONS.lock().unwrap();
            let before = list.len();
            list.retain(|i| IsWindow(HWND(i.window as usize as _)).as_bool());
            if list.len() != before {
                DIRTY.store(true, Ordering::Relaxed);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

fn pid(window: u32) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(HWND(window as usize as _), Some(&mut pid)) };
    pid
}

// ───────────────────────────── Fenêtre ─────────────────────────────

unsafe fn listen() -> windows::core::Result<()> {
    let class = w!("Shell_TrayWnd");
    let instance = GetModuleHandleW(None)?;
    // Déjà enregistrée la deuxième fois : sans importance.
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
    let h = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class,
        None,
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        instance,
        None,
    )?;
    let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    WINDOW.store(h.0 as isize, Ordering::SeqCst);
    SetTimer(h, 1, 1000, None);
    // Comme au redémarrage de l'Explorateur : chaque application repose son icône.
    let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
        DispatchMessageW(&msg);
    }
    Ok(())
}

/// Appelée par le fil de la barre : écoute ou non, et envoie les changements à l'interface.
pub fn tick(app: &AppHandle, wanted: bool) {
    let window = WINDOW.load(Ordering::SeqCst);
    if wanted && !RUNNING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            if let Err(e) = unsafe { listen() } {
                eprintln!("Icônes de notification : {e}");
            }
            WINDOW.store(0, Ordering::SeqCst);
            ICONS.lock().unwrap().clear();
            DIRTY.store(true, Ordering::Relaxed);
            RUNNING.store(false, Ordering::SeqCst);
        });
    } else if !wanted && window != 0 {
        let _ = unsafe { PostMessageW(HWND(window as _), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    if DIRTY.swap(false, Ordering::Relaxed) {
        let _ = app.emit_to("dock", "dock-tray", get_dock_tray());
    }
}

// ───────────────────────────── Commandes ─────────────────────────────

#[tauri::command]
pub fn get_dock_tray() -> Vec<TrayIcon> {
    let list = ICONS.lock().unwrap();
    list.iter()
        .filter(|i| !i.hidden && !i.image.is_empty() && !SYSTEM.contains(&i.guid))
        .map(|i| TrayIcon { id: i.id, tip: i.tip.clone(), image: i.image.clone() })
        .collect()
}

/// Clic sur une icône : prévient l'application comme le ferait la barre de Windows.
#[tauri::command]
pub fn dock_tray_click(id: u32, button: String) {
    let Some(i) = ICONS.lock().unwrap().iter().find(|i| i.id == id).cloned() else { return };
    let messages: &[u32] = match button.as_str() {
        "left" => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        "double" => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        "right" => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        "middle" => &[WM_MBUTTONDOWN, WM_MBUTTONUP],
        _ => return,
    };
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        *CLICKED.lock().unwrap() = Some((id, p));
        // Pour que son menu ou sa fenêtre puisse passer devant, et se fermer au clic suivant.
        let _ = AllowSetForegroundWindow(pid(i.window));
        for &m in messages {
            // Ces deux-là n'existent que depuis la version 3.
            if i.version < 3 && matches!(m, NIN_SELECT | WM_CONTEXTMENU) {
                continue;
            }
            let (w, l) = if i.version >= NOTIFYICON_VERSION_4 {
                ((p.x as u16 as u32 | (p.y as u16 as u32) << 16) as usize, (m & 0xFFFF | i.uid << 16) as i32 as isize)
            } else {
                (i.uid as usize, m as isize)
            };
            let _ = SendNotifyMessageW(HWND(i.window as usize as _), i.callback, WPARAM(w), LPARAM(l));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(verb: u32, flags: u32, set: &[(usize, u32)]) -> Vec<u8> {
        let mut b = vec![0u8; 1484];
        for &(at, v) in [(4, verb), (12, 77), (16, 5), (20, flags)].iter().chain(set) {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    #[test]
    fn follows_requests() {
        let mut list = Vec::new();
        let mut send = |b: Vec<u8>| update(&mut list, &Request(&b), |h| Some(format!("image {h}")));
        assert!(!send(request(2, 0, &[]))); // retirée sans avoir été posée
        assert!(send(request(0, 7, &[(24, 0x8001), (28, 9), (32, 0x0062_0061)])));
        assert!(send(request(4, 0, &[(808, 4)])));
        assert!(send(request(1, 8, &[(288, 1), (292, 1)])));
        // Trop court : pas de plantage.
        assert!(!update(&mut Vec::new(), &Request(&[0, 0, 0, 0, 2]), |_| None));
        let i = &list[0];
        assert_eq!((list.len(), i.callback, i.version, i.hidden), (1, 0x8001, 4, true));
        assert_eq!((i.tip.as_str(), i.image.as_str()), ("ab", "image 9"));
        assert!(update(&mut list, &Request(&request(2, 0, &[])), |_| None));
        assert!(list.is_empty());
    }

    #[test]
    fn reads_guid() {
        let bytes = [0x73, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
        assert_eq!(guid_at(&bytes, 0), SYSTEM[0]);
    }
}
