//! Barre des tâches de Windows : la masquer tant que celle de Kiosky la remplace, réserver l'espace
//! de cette dernière, et toujours rendre celle de Windows.
//!
//! Windows ne sait pas retirer sa barre. On la passe en masquage automatique, pour qu'elle ne prenne
//! plus de place, puis on cache sa fenêtre. Le réglage d'origine est noté dans un fichier, qui existe
//! tant que la barre est masquée. Un second processus attend la fin de Kiosky : si le fichier est
//! encore là (plantage, arrêt forcé), c'est lui qui rétablit la barre.

use crate::util::CREATE_NO_WINDOW;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE,
    ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowRect, GW_CHILD, GetWindowThreadProcessId,
    IsWindowVisible, SetForegroundWindow, ShowWindowAsync, SW_HIDE, SW_SHOWNA, WM_APP,
};

const GUARD: &str = "--taskbar-guard";
const GUARD_CHILD: &str = "--taskbar-guard-child";
/// Kiosky peut appartenir à un groupe de processus arrêté d'un bloc : le processus de secours en sort.
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
/// Barre de Windows remontrée un instant : délai avant de la recacher quand on ne s'en sert plus.
const PEEK: Duration = Duration::from_millis(1500);

struct Hold {
    /// Réglage de Windows avant le masquage ; None : barre de Windows en place
    original: Option<u32>,
    tray: isize,
    checked: Option<Instant>,
    /// Bandes réservées en bas des écrans, et au nom de quelle fenêtre
    reserved: Vec<(isize, RECT)>,
    /// Barre de Windows remontrée : dernière fois qu'elle servait
    peek: Option<Instant>,
    guarded: bool,
    quitting: bool,
}

static HOLD: Mutex<Hold> = Mutex::new(Hold {
    original: None,
    tray: 0,
    checked: None,
    reserved: Vec::new(),
    peek: None,
    guarded: false,
    quitting: false,
});
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Place de la barre de Kiosky, et bords gauche et droit de son écran, tant qu'elle remplace celle de Windows
static REPLACED_BY: Mutex<Option<(RECT, i32, i32)>> = Mutex::new(None);
/// La barre de Kiosky remplace celle de Windows, mais s'est effacée
static AWAY: AtomicBool = AtomicBool::new(false);

pub fn replaced_by() -> Option<(RECT, i32, i32)> {
    *REPLACED_BY.lock().unwrap()
}

pub fn set_replaced_by(place: Option<(RECT, i32, i32)>, away: bool) {
    *REPLACED_BY.lock().unwrap() = place;
    AWAY.store(place.is_some() && away, Ordering::Relaxed);
}

pub fn away() -> bool {
    AWAY.load(Ordering::Relaxed)
}

// ───────────────────────────── Windows ─────────────────────────────

/// La barre de Windows, et pas la fenêtre de même classe ouverte par notify.rs, qui est vide.
pub fn tray() -> Option<HWND> {
    all(w!("Shell_TrayWnd")).into_iter().find(|h| unsafe { GetWindow(*h, GW_CHILD) }.is_ok_and(|c| !c.0.is_null()))
}

/// Toutes les fenêtres d'une classe, de l'avant vers l'arrière.
fn all(class: PCWSTR) -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    while let Ok(h) = unsafe {
        FindWindowExW(HWND::default(), list.last().copied().unwrap_or_default(), class, None)
    } {
        if h.0.is_null() || list.contains(&h) {
            break;
        }
        list.push(h);
    }
    list
}

/// Barres de Windows sur les autres écrans.
fn show_others(show: bool) {
    for h in all(w!("Shell_SecondaryTrayWnd")) {
        if unsafe { IsWindowVisible(h) }.as_bool() != show {
            let _ = unsafe { ShowWindowAsync(h, if show { SW_SHOWNA } else { SW_HIDE }) };
        }
    }
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}

fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 }
}

fn set_state(tray: HWND, state: u32) {
    let mut d = data(tray);
    d.lParam = LPARAM(state as isize);
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}

fn restore(original: u32) {
    if let Some(h) = tray() {
        set_state(h, original);
        let _ = unsafe { ShowWindowAsync(h, SW_SHOWNA) };
    }
    show_others(true);
}

fn read_original(file: &Path) -> Option<u32> {
    // Fichier présent mais illisible : la barre a bien été masquée, on revient au réglage habituel.
    std::fs::read_to_string(file).ok().map(|t| t.trim().parse().unwrap_or(0))
}

/// Réglage à rendre plus tard. Le fichier ne compte que si la barre est encore en masquage automatique :
/// sinon il date d'un ancien Kiosky, et c'est le réglage actuel de Windows qui est le bon.
fn original_state(noted: Option<u32>, now: u32) -> u32 {
    noted.filter(|_| now & ABS_AUTOHIDE != 0).unwrap_or(now)
}

/// Se sert-on de la barre de Windows ou d'un de ses panneaux (icônes cachées, Wi-Fi, calendrier) ?
fn in_use(tray: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut p = POINT::default();
        if GetWindowRect(tray, &mut r).is_ok() && GetCursorPos(&mut p).is_ok() {
            // Les panneaux s'ouvrent au-dessus : seule la barre elle-même compte pour la souris.
            if p.y >= r.top && (r.left..r.right).contains(&p.x) && p.y < r.bottom {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        let (mut a, mut b) = (0, 0);
        GetWindowThreadProcessId(fg, Some(&mut a));
        GetWindowThreadProcessId(tray, Some(&mut b));
        is_panel(&class, a == b)
    }
}

/// `explorer` : la fenêtre appartient au même processus que la barre de Windows.
fn is_panel(class: &str, explorer: bool) -> bool {
    match class {
        "ControlCenterWindow" | "Windows.UI.Core.CoreWindow" => true,
        // Le bureau et les dossiers sont aussi à l'Explorateur. La barre elle-même reste active après un
        // clic : seule la souris dit si on s'en sert encore.
        "Progman" | "WorkerW" | "CabinetWClass" | "Shell_TrayWnd" => false,
        _ => explorer,
    }
}

// ───────────────────────────── Masquage ─────────────────────────────

/// Au lancement. `keep` : la barre de Kiosky va reprendre la place tout de suite.
pub fn init(dir: &Path, keep: bool) {
    let file = dir.join("windows-taskbar.txt");
    if !keep {
        if let Some(original) = read_original(&file) {
            restore(original);
            let _ = std::fs::remove_file(&file);
        }
    }
    let _ = FILE.set(file);
}

/// Tient la barre de Windows masquée ; à appeler régulièrement, car l'Explorateur la remontre parfois.
/// `strips` : bandes à réserver, chacune au nom d'une de nos barres. `all` : il y en a sur tous les écrans.
/// Renvoie false quand celle de l'écran principal doit lui laisser la place (voir `peek`).
pub fn hold(strips: &[(isize, RECT)], all: bool) -> bool {
    let mut s = HOLD.lock().unwrap();
    let (Some(tray), Some(file), false) = (tray(), FILE.get(), s.quitting) else {
        return true;
    };
    if s.original.is_none() {
        let original = original_state(read_original(file), state());
        // Sans ce fichier, le processus de secours ne saurait rien rétablir : on ne masque pas.
        if let Err(e) = std::fs::write(file, original.to_string()) {
            eprintln!("Barre de Windows laissée en place : {e}");
            return true;
        }
        if !s.guarded {
            if let Err(e) = start_guard(file) {
                eprintln!("Barre de Windows laissée en place : {e}");
                let _ = std::fs::remove_file(file);
                return true;
            }
            s.guarded = true;
        }
        s.original = Some(original);
    }
    if s.tray != tray.0 as isize {
        // Explorateur relancé : il a tout oublié.
        s.tray = tray.0 as isize;
        s.reserved.clear();
        s.checked = None;
    }
    if s.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
        s.checked = Some(Instant::now());
        let now = state();
        if now & ABS_AUTOHIDE == 0 {
            set_state(tray, now | ABS_AUTOHIDE);
        }
    }
    reserve(&mut s.reserved, strips);
    show_others(!all);

    let visible = unsafe { IsWindowVisible(tray) }.as_bool();
    if let Some(used) = s.peek {
        if in_use(tray) {
            s.peek = Some(Instant::now());
        } else if used.elapsed() > PEEK {
            s.peek = None;
        }
    }
    if s.peek.is_none() && visible {
        let _ = unsafe { ShowWindowAsync(tray, SW_HIDE) };
    }
    s.peek.is_none()
}

/// Réserve des bandes d'écran : les fenêtres agrandies s'arrêtent au-dessus.
fn reserve(reserved: &mut Vec<(isize, RECT)>, want: &[(isize, RECT)]) {
    reserved.retain(|(bar, _)| {
        let keep = want.iter().any(|(b, _)| b == bar);
        if !keep {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(HWND(*bar as _))) };
        }
        keep
    });
    for &(bar, strip) in want {
        let known = reserved.iter().position(|(b, _)| *b == bar);
        if known.is_some_and(|i| reserved[i].1 == strip) {
            continue;
        }
        unsafe {
            let mut d = data(HWND(bar as _));
            if known.is_none() {
                d.uCallbackMessage = WM_APP + 77; // obligatoire, mais on relit tout à chaque passage
                SHAppBarMessage(ABM_NEW, &mut d);
            }
            d.uEdge = ABE_BOTTOM;
            d.rc = strip;
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            d.rc.top = d.rc.bottom - (strip.bottom - strip.top);
            SHAppBarMessage(ABM_SETPOS, &mut d);
        }
        match known {
            Some(i) => reserved[i].1 = strip,
            None => reserved.push((bar, strip)),
        }
    }
}

/// À appeler avant de détruire une barre : libère la bande réservée à son nom.
pub fn forget(bar: isize) {
    HOLD.lock().unwrap().reserved.retain(|(b, _)| {
        if *b == bar {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(HWND(bar as _))) };
        }
        *b != bar
    });
}

fn release(s: &mut Hold) {
    let Some(original) = s.original.take() else { return };
    reserve(&mut s.reserved, &[]);
    s.peek = None;
    s.tray = 0;
    restore(original);
    if let Some(file) = FILE.get() {
        let _ = std::fs::remove_file(file);
    }
}

/// Rend la barre de Windows. Sans effet si elle est déjà en place.
pub fn show() {
    release(&mut HOLD.lock().unwrap());
}

/// Kiosky se ferme : rend la barre de Windows, et ne la masque plus.
pub fn quit() {
    let mut s = HOLD.lock().unwrap();
    s.quitting = true;
    release(&mut s);
}

/// Remontre la barre de Windows le temps de s'en servir (icônes de notification, Wi-Fi, volume).
pub fn peek() {
    let mut s = HOLD.lock().unwrap();
    if let (Some(_), Some(h)) = (s.original, tray()) {
        s.peek = Some(Instant::now());
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
            // Active, elle sort du bord de l'écran.
            let _ = SetForegroundWindow(h);
        }
    }
}

// ───────────────────────────── Processus de secours ─────────────────────────────

fn spawn(args: &[&str], file: &Path) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let run = |flags: u32| {
        Command::new(&exe)
            .args(args)
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
            .map(|_| ())
    };
    // Certains groupes interdisent d'en sortir.
    run(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB).or_else(|_| run(CREATE_NO_WINDOW))
}

/// Passe par un intermédiaire, qui se termine aussitôt : le processus de secours n'est ainsi plus un
/// enfant de Kiosky, et « Fin de tâche » ne l'arrête pas avec lui.
fn start_guard(file: &Path) -> std::io::Result<()> {
    spawn(&[GUARD, &std::process::id().to_string()], file)
}

/// À appeler en tout premier : renvoie true si ce processus est celui de secours, et a fini.
pub fn run_guard() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let [_, mode, pid, file] = args.as_slice() else { return false };
    match mode.as_str() {
        GUARD => {
            let _ = spawn(&[GUARD_CHILD, pid], Path::new(file));
        }
        GUARD_CHILD => {
            let Ok(pid) = pid.parse::<u32>() else { return true };
            unsafe {
                // Introuvable : Kiosky est déjà terminé.
                if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    WaitForSingleObject(h, INFINITE);
                    let _ = CloseHandle(h);
                }
            }
            // Fichier laissé en place : un Kiosky relancé entre-temps s'en sert peut-être déjà.
            if let Some(original) = read_original(Path::new(file)) {
                restore(original);
                // L'Explorateur peut être occupé, ou en train de redémarrer.
                for _ in 0..10 {
                    std::thread::sleep(Duration::from_millis(500));
                    if tray().is_some_and(|h| unsafe { IsWindowVisible(h) }.as_bool()) {
                        break;
                    }
                    restore(original);
                }
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels() {
        assert!(!is_panel("Shell_TrayWnd", true));
        assert!(is_panel("TopLevelWindowForOverflowXamlIsland", true));
        assert!(is_panel("ControlCenterWindow", false));
        assert!(!is_panel("CabinetWClass", true));
        assert!(!is_panel("Progman", true));
        assert!(!is_panel("Chrome_WidgetWin_1", false));
    }

    #[test]
    fn stale_file_ignored() {
        assert_eq!(super::original_state(Some(1), 0), 0);
        assert_eq!(super::original_state(Some(0), 1), 0);
        assert_eq!(super::original_state(None, 1), 1);
    }

    #[test]
    fn original_file() {
        let file = std::env::temp_dir().join(format!("kiosky-taskbar-{}", std::process::id()));
        assert_eq!(read_original(&file), None);
        std::fs::write(&file, "1").unwrap();
        assert_eq!(read_original(&file), Some(1));
        std::fs::write(&file, "").unwrap();
        assert_eq!(read_original(&file), Some(0));
        let _ = std::fs::remove_file(&file);
    }
}
