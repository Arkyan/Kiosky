//! Centre de contrôle : Wi-Fi, Bluetooth, luminosité et minuteur. Le son, la musique et la batterie
//! viennent des modules existants (audio.rs, media.rs, widget.rs).

use crate::commands::blocking;
use crate::popup;
use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use windows::core::w;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Serialize)]
pub struct Control {
    /// None : pas de Wi-Fi sur ce PC
    wifi: Option<bool>,
    /// Réseau Wi-Fi connecté
    wifi_name: String,
    bluetooth: Option<bool>,
    /// En pourcentage ; None : écran non réglable (écran externe)
    brightness: Option<u8>,
}

// ───────────────────────────── Wi-Fi et Bluetooth ─────────────────────────────

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.get().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}

fn radio_on(kind: RadioKind) -> Option<bool> {
    radio(kind)?.State().ok().map(|s| s == RadioState::On)
}

fn wifi_name() -> Option<String> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    profile.IsWlanConnectionProfile().ok()?.then(|| profile.ProfileName().map(|n| n.to_string()).ok())?
}

fn set_radio_state(kind: RadioKind, on: bool) -> Result<(), String> {
    let r = radio(kind).ok_or("Introuvable sur ce PC")?;
    let status = Radio::RequestAccessAsync()
        .and_then(|a| a.get())
        .and_then(|a| if a == RadioAccessStatus::Allowed { r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.get() } else { Ok(a) })
        .map_err(|e| e.message())?;
    if status == RadioAccessStatus::Allowed { Ok(()) } else { Err("Windows a refusé le changement".into()) }
}

// ───────────────────────────── Luminosité ─────────────────────────────

const QUERY_BRIGHTNESS: u32 = 0x0023_0498;
const SET_BRIGHTNESS: u32 = 0x0023_049C;

/// Ouvre l'écran intégré le temps de `f`.
fn with_lcd<T>(f: impl FnOnce(HANDLE) -> windows::core::Result<T>) -> windows::core::Result<T> {
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let h = CreateFileW(w!(r"\\.\LCD"), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), HANDLE::default())?;
        let result = f(h);
        let _ = CloseHandle(h);
        result
    }
}

fn brightness() -> Option<u8> {
    // Source d'alimentation en cours (1 : secteur, 2 : batterie), puis le niveau pour chacune.
    let mut b = [0u8; 3];
    let mut n = 0;
    with_lcd(|h| unsafe { DeviceIoControl(h, QUERY_BRIGHTNESS, None, 0, Some(b.as_mut_ptr().cast()), 3, Some(&mut n), None) }).ok()?;
    (n == 3).then(|| if b[0] == 2 { b[2] } else { b[1] })
}

fn set_level(level: u8) -> Result<(), String> {
    let b = [3u8, level, level];
    with_lcd(|h| unsafe { DeviceIoControl(h, SET_BRIGHTNESS, Some(b.as_ptr().cast()), 3, None, 0, None, None) })
        .map_err(|e| format!("Luminosité : {}", e.message()))
}

// ───────────────────────────── Minuteur ─────────────────────────────

#[derive(Serialize, Clone, Copy, Default, PartialEq, Debug)]
pub struct Timer {
    /// Fin, en millisecondes Unix ; 0 : aucun minuteur
    ends: u64,
    /// Durée demandée, en secondes
    total: u32,
    /// Terminé, et pas encore arrêté
    done: bool,
}

static TIMER: Mutex<Timer> = Mutex::new(Timer { ends: 0, total: 0, done: false });

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn change_timer(app: &AppHandle, t: Timer) {
    *TIMER.lock().unwrap() = t;
    let _ = app.emit("timer", t);
}

/// Attend la fin de ce minuteur-là : remplacé ou arrêté entre-temps, il ne sonne pas.
fn watch(app: AppHandle, timer: Timer) {
    std::thread::spawn(move || {
        loop {
            // L'heure plutôt qu'une longue attente : elle continue de courir pendant la veille.
            std::thread::sleep(Duration::from_millis(250));
            let mut t = TIMER.lock().unwrap();
            if *t != timer {
                return;
            }
            if now_ms() >= timer.ends {
                t.done = true;
                let done = *t;
                drop(t);
                let _ = app.emit("timer", done);
                break;
            }
        }
        // Seulement un son et la barre : ouvrir le panneau volerait le focus en pleine frappe.
        let _ = unsafe { PlaySoundW(w!(r"C:\Windows\Media\Alarm01.wav"), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT) };
    });
}

// ───────────────────────────── Commandes ─────────────────────────────

#[tauri::command]
pub async fn get_control() -> Result<Control, String> {
    blocking(|| {
        let wifi = radio_on(RadioKind::WiFi);
        Ok(Control {
            wifi,
            wifi_name: if wifi == Some(true) { wifi_name().unwrap_or_default() } else { String::new() },
            bluetooth: radio_on(RadioKind::Bluetooth),
            brightness: brightness(),
        })
    })
    .await
}

#[tauri::command]
pub async fn set_radio(kind: String, on: bool) -> Result<(), String> {
    let kind = match kind.as_str() {
        "wifi" => RadioKind::WiFi,
        "bluetooth" => RadioKind::Bluetooth,
        _ => return Err("Réglage inconnu".into()),
    };
    blocking(move || set_radio_state(kind, on)).await
}

#[tauri::command]
pub async fn set_brightness(level: u8) -> Result<(), String> {
    blocking(move || set_level(level.min(100))).await
}

#[tauri::command]
pub fn get_timer() -> Timer {
    *TIMER.lock().unwrap()
}

/// 0 : arrête le minuteur, et l'alarme si elle sonne.
#[tauri::command]
pub fn set_timer(app: AppHandle, seconds: u32) {
    let _ = unsafe { PlaySoundW(None, None, SND_ASYNC) };
    let seconds = seconds.min(24 * 3600);
    let timer = if seconds == 0 { Timer::default() } else { Timer { ends: now_ms() + seconds as u64 * 1000, total: seconds, done: false } };
    change_timer(&app, timer);
    if seconds > 0 {
        watch(app, timer);
    }
}

#[tauri::command]
pub fn fit_control(app: AppHandle, height: f64) {
    popup::CONTROL.set_height(&app, height);
}

#[tauri::command]
pub fn hide_control(app: AppHandle) {
    popup::CONTROL.hide(&app);
}
