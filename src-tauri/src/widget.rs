//! Barre flottante : position (libre ou posée sur la barre des tâches), maintien au premier plan,
//! masquage automatique quand une application passe en plein écran.

use crate::taskbar;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow,
    GetWindowLongPtrW, GetWindowRect, IsWindowVisible, IsZoomed, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync,
    EVENT_OBJECT_REORDER, EVENT_SYSTEM_FOREGROUND, GWLP_HWNDPARENT, GWL_EXSTYLE, GW_HWNDPREV, GW_OWNER, HWND_TOPMOST,
    MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WS_EX_TOPMOST, GWL_STYLE, WS_CAPTION,
};

/// Écart avec les bords de la barre des tâches, en pixels physiques
const MARGIN: i32 = 10;

fn rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    Some(r)
}

/// Écran sur lequel se trouve `place`.
pub fn screen_of(place: RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info.rcMonitor
}

/// Barre des tâches principale et sa zone de notification (horloge, icônes).
fn taskbar() -> Option<(RECT, Option<RECT>)> {
    unsafe {
        let tb = taskbar::tray()?;
        let r = rect(tb)?;
        let tray = FindWindowExW(tb, HWND::default(), w!("TrayNotifyWnd"), None).ok().and_then(rect);
        Some((r, tray))
    }
}

/// Position (pixels physiques) de la barre flottante pour le mode demandé.
/// None : mode libre, ou barre des tâches verticale / introuvable.
pub fn position(mode: &str, width: i32, height: i32) -> Option<(i32, i32)> {
    let docked = matches!(mode, "taskbar-left" | "taskbar-right");
    ON_TASKBAR.store(docked, Ordering::Relaxed);
    if let (true, Some((dock, left, right))) = (docked, taskbar::replaced_by()) {
        return Some(beside(&dock, left, right, mode == "taskbar-left", width, height));
    }
    let (tb, tray) = taskbar()?;
    let (tb_w, tb_h) = (tb.right - tb.left, tb.bottom - tb.top);
    if tb_w < tb_h {
        return None; // barre des tâches sur le côté : on ne sait pas s'y poser proprement
    }
    let y = tb.top + (tb_h - height) / 2;
    match mode {
        "taskbar-left" => Some((tb.left + MARGIN, y)),
        "taskbar-right" => {
            // Juste à gauche de la zone de notification ; à défaut, une estimation.
            let anchor = tray.map(|t| t.left).unwrap_or(tb.right - tb_h * 6);
            Some((anchor - width - MARGIN, y))
        }
        _ => None,
    }
}

/// Barre de Windows masquée : à côté de celle de Kiosky, ou au-dessus s'il n'y a pas la place.
fn beside(dock: &RECT, left: i32, right: i32, at_left: bool, width: i32, height: i32) -> (i32, i32) {
    let x = if at_left { left + MARGIN } else { right - width - MARGIN };
    let free = if at_left { x + width + MARGIN <= dock.left } else { x - MARGIN >= dock.right };
    let y = if free { dock.top + (dock.bottom - dock.top - height) / 2 } else { dock.top - height - MARGIN };
    (x, y)
}

/// Hauteur disponible dans la barre des tâches (pour dimensionner la barre flottante).
pub fn taskbar_height() -> Option<i32> {
    let bar = taskbar::replaced_by().map(|(r, _, _)| r).or_else(|| Some(taskbar()?.0));
    bar.map(|r| r.bottom - r.top)
}

/// Apparition et disparition instantanées : sans le fondu que Windows applique aux fenêtres.
pub fn disable_animations(raw: isize) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    let off = BOOL::from(true);
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(raw as _),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &off as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

/// Rend `owned` toujours au-dessus de `owner` (l'infobulle au-dessus de la barre flottante).
/// Seulement entre nos propres fenêtres : voir `detach`.
pub fn set_owner(owned: isize, owner: isize) {
    unsafe {
        SetWindowLongPtrW(HWND(owned as _), GWLP_HWNDPARENT, owner);
    }
}

/// Coins arrondis dessinés par Windows 11 (les fenêtres sont opaques : plus de coins transparents).
pub fn round_corners(raw: isize, small: bool) {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
    };
    let pref = if small { DWMWCP_ROUNDSMALL } else { DWMWCP_ROUND };
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(raw as _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Coins droits (barre collée aux bords de l'écran), ou arrondis normaux.
pub fn square_corners(raw: isize, square: bool) {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    };
    let pref = if square { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(raw as _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Thème clair de Windows pour les applications ?
pub fn light_theme() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 1)
        .unwrap_or(false)
}

/// Les effets d'animation sont-ils activés dans Windows ?
pub fn animations() -> bool {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut on = BOOL::from(true);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut _), Default::default());
    }
    on.as_bool()
}

/// Attend la prochaine image de l'écran.
pub fn next_frame() {
    let start = Instant::now();
    let _ = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() };
    // Écran éteint : Windows répond aussitôt.
    if start.elapsed() < Duration::from_millis(2) {
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Dernier déplacement demandé : un nouveau arrête celui en cours.
static SLIDE: AtomicU64 = AtomicU64::new(0);

/// Fait monter une fenêtre jusqu'à (`x`, `y`), sans bloquer.
pub fn slide_up(raw: isize, x: i32, y: i32, distance: i32) {
    const LENGTH: f64 = 0.14;
    let id = SLIDE.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            let left = 1.0 - (start.elapsed().as_secs_f64() / LENGTH).min(1.0);
            if SLIDE.load(Ordering::SeqCst) != id {
                return;
            }
            unsafe {
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(HWND(raw as _), None, x, y + (distance as f64 * left.powi(3)).round() as i32, 0, 0, flags);
            }
            if left == 0.0 {
                return;
            }
            next_frame();
        }
    });
}

/// Place une fenêtre, en pixels physiques. En arrivant sur un écran d'une autre échelle, Windows en
/// change la taille : on la redonne.
pub fn move_to(raw: isize, x: i32, y: i32, width: i32, height: i32) {
    SLIDE.fetch_add(1, Ordering::SeqCst);
    let own = HWND(raw as _);
    for _ in 0..2 {
        unsafe {
            let _ = SetWindowPos(own, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE);
        }
        if rect(own).is_some_and(|r| r.right - r.left == width && r.bottom - r.top == height) {
            return;
        }
    }
}

/// Remet la fenêtre au-dessus de tout : un clic sur la barre des tâches la ferait passer dessous.
pub fn keep_on_top(raw: isize) {
    unsafe {
        let _ = SetWindowPos(HWND(raw as _), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Fenêtre de la barre flottante à garder au-dessus de la barre des tâches (0 : aucune).
static GUARDED: AtomicIsize = AtomicIsize::new(0);

/// Cachée parce qu'une application est en plein écran sur le même écran (réaffichée ensuite).
static HIDDEN_FULLSCREEN: AtomicBool = AtomicBool::new(false);

/// Barre flottante posée sur la barre des tâches, plutôt que libre
static ON_TASKBAR: AtomicBool = AtomicBool::new(false);

pub fn guard(raw: Option<isize>) {
    GUARDED.store(raw.unwrap_or(0), Ordering::Relaxed);
    if raw.is_none() {
        HIDDEN_FULLSCREEN.store(false, Ordering::Relaxed);
    }
}

pub fn hidden_fullscreen() -> bool {
    HIDDEN_FULLSCREEN.load(Ordering::Relaxed)
}

/// S'assure que la fenêtre n'appartient à aucune autre.
///
/// La barre flottante a un temps été « possédée » par la barre des tâches, pour que Windows les
/// remonte ensemble. Mais une fenêtre possédée par celle d'un autre programme partage avec lui
/// sa file d'entrées, curseur compris : le pointeur disparaissait parfois au-dessus de la barre
/// des tâches, et un blocage de Kiosky aurait figé l'Explorateur. On reste donc indépendants,
/// et c'est `start_guard` qui nous garde devant.
pub fn detach(raw: isize) {
    let own = HWND(raw as _);
    unsafe {
        if !GetWindow(own, GW_OWNER).unwrap_or_default().0.is_null() {
            SetWindowLongPtrW(own, GWLP_HWNDPARENT, 0);
        }
    }
}

/// La barre des tâches (principale ou d'un second écran) est-elle passée au-dessus de nous ?
fn taskbar_above(own: HWND) -> bool {
    unsafe {
        let mut h = GetWindow(own, GW_HWNDPREV).unwrap_or_default();
        // Les fenêtres au-dessus de nous, de proche en proche (bande « toujours au premier plan »).
        for _ in 0..256 {
            if h.0.is_null() {
                return false;
            }
            let mut class = [0u16; 32];
            let n = GetClassNameW(h, &mut class) as usize;
            let name = String::from_utf16_lossy(&class[..n]);
            // Visible : celle de notify.rs ne l'est jamais, et ne recouvre rien.
            if (name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd") && IsWindowVisible(h).as_bool() {
                return true;
            }
            h = GetWindow(h, GW_HWNDPREV).unwrap_or_default();
        }
        false
    }
}

/// Repasse devant la barre des tâches si elle vient de nous recouvrir, sans prendre le focus.
fn raise_if_covered() {
    let raw = GUARDED.load(Ordering::Relaxed);
    if raw == 0 || HIDDEN_FULLSCREEN.load(Ordering::Relaxed) {
        return;
    }
    let own = HWND(raw as _);
    if unsafe { IsWindowVisible(own) }.as_bool() && taskbar_above(own) {
        keep_on_top(raw);
    }
}

unsafe extern "system" fn on_reorder(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    raise_if_covered();
}

/// Windows signale chaque changement d'ordre des fenêtres : on repasse devant aussitôt, avant
/// que le recouvrement ne se voie. Il faut une boucle de messages sur le fil qui écoute.
fn watch_reorders() {
    std::thread::spawn(|| unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let _ = SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, None, Some(on_reorder), 0, 0, flags);
        let _ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_reorder), 0, 0, flags);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
}

/// Gardien : Windows remonte la barre des tâches à chaque clic sur une appli ou sur la barre
/// elle-même. On repasse devant dès que Windows signale le changement (`watch_reorders`) ; ce
/// relevé toutes les 40 ms gère le plein écran et sert de filet de sécurité.
/// On ne réagit qu'à la barre des tâches : pas de bras de fer avec le menu Démarrer ou une autre
/// fenêtre « toujours au premier plan ».
pub fn start_guard() {
    watch_reorders();
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(40));
        let raw = GUARDED.load(Ordering::Relaxed);
        if raw == 0 {
            continue;
        }
        let own = HWND(raw as _);
        unsafe {
            // Plein écran (jeu, vidéo) sur le même écran : on s'efface aussitôt, et on revient
            // dès qu'il se termine. ShowWindowAsync : jamais bloquant pour ce thread.
            // Posée à côté de la barre de Kiosky, elle s'efface avec elle.
            let fullscreen = fullscreen_app(raw) || (ON_TASKBAR.load(Ordering::Relaxed) && taskbar::away());
            if fullscreen {
                if IsWindowVisible(own).as_bool() {
                    let _ = ShowWindowAsync(own, SW_HIDE);
                    HIDDEN_FULLSCREEN.store(true, Ordering::Relaxed);
                }
                continue;
            }
            if HIDDEN_FULLSCREEN.swap(false, Ordering::Relaxed) {
                let _ = ShowWindowAsync(own, SW_SHOWNOACTIVATE);
                keep_on_top(raw);
                continue;
            }
            if !IsWindowVisible(own).as_bool() {
                continue;
            }
            // Filet de sécurité : statut « toujours au premier plan » perdu, ou recouverte malgré tout.
            let lost_topmost = GetWindowLongPtrW(own, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0;
            if lost_topmost || taskbar_above(own) {
                keep_on_top(raw);
            }
        }
    });
}

/// Fenêtre au premier plan (handle brut, 0 si aucune).
pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Une application occupe-t-elle tout l'écran (jeu, vidéo) ? Le bureau lui-même ne compte pas.
pub fn fullscreen_app(own: isize) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg.0 as isize == own {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        // Sans barre de Windows, une fenêtre simplement agrandie couvre aussi tout l'écran.
        let caption = GetWindowLongPtrW(fg, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        if taskbar::replaced_by().is_some() && caption && IsZoomed(fg).as_bool() {
            return false;
        }
        let Some(r) = rect(fg) else { return false };
        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        // Plein écran sur un autre écran que celui de la barre : rien à cacher.
        if monitor != MonitorFromWindow(HWND(own as _), MONITOR_DEFAULTTONEAREST) {
            return false;
        }
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let m = info.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

#[derive(Serialize)]
pub struct Battery {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
}

pub fn battery() -> Battery {
    let mut st = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut st) }.is_err() {
        return Battery { present: false, percent: 0, charging: false };
    }
    // BatteryFlag 128 = pas de batterie ; 255 = inconnu.
    let present = st.BatteryFlag & 128 == 0 && st.BatteryFlag != 255 && st.BatteryLifePercent <= 100;
    Battery { present, percent: st.BatteryLifePercent.min(100), charging: st.ACLineStatus == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_dock() {
        let dock = RECT { left: 500, top: 896, right: 1000, bottom: 952 };
        assert_eq!(beside(&dock, 0, 1536, true, 300, 40), (10, 904));
        assert_eq!(beside(&dock, 0, 1536, false, 300, 40), (1226, 904));
        // Pas la place à côté : au-dessus.
        assert_eq!(beside(&dock, 0, 1536, true, 600, 40), (10, 846));
    }
}
