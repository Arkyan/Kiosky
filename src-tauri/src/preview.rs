//! Aperçus des fenêtres au survol d'une application de la barre des tâches. L'interface dessine les
//! cadres et les titres ; Windows y peint l'image de chaque fenêtre, en direct (miniatures DWM).

use crate::{dock, widget};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, ShowWindowAsync, SW_HIDE, SW_SHOWNOACTIVATE,
};

const GAP: f64 = 8.0;
/// Délai avant de fermer, souris partie : le temps de passer de la barre à l'aperçu.
const LEAVE: Duration = Duration::from_millis(300);

struct Preview {
    /// Application montrée ; vide : aucun aperçu
    app: String,
    /// Barre survolée
    bar: String,
    /// Milieu de son bouton dans la barre, en pixels CSS
    center: f64,
    /// Miniature de chaque fenêtre (fenêtre, miniature)
    thumbs: Vec<(i64, isize)>,
    /// Celles de l'aperçu en préparation : les précédentes restent peintes jusqu'à ce qu'il soit prêt
    next: Vec<(i64, isize)>,
    shown: bool,
    left_at: Option<Instant>,
}

static PREVIEW: Mutex<Preview> = Mutex::new(Preview { app: String::new(), bar: String::new(), center: 0.0, thumbs: Vec::new(), next: Vec::new(), shown: false, left_at: None });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

#[derive(Serialize, Clone)]
struct Card {
    hwnd: i64,
    title: String,
    /// Taille de la fenêtre, pour garder ses proportions ; 0 : pas d'image (fenêtre réduite)
    width: i32,
    height: i32,
}

/// Place d'une miniature dans l'aperçu, en pixels CSS
#[derive(Deserialize)]
pub struct Slot {
    hwnd: i64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub fn raw() -> isize {
    WINDOW.load(Ordering::SeqCst)
}

/// Un aperçu est-il ouvert au-dessus de cette barre ?
pub fn is_open(bar: &str) -> bool {
    let p = PREVIEW.lock().unwrap();
    !p.app.is_empty() && p.bar == bar
}

pub fn prepare(app: &AppHandle) {
    if let Some(h) = crate::app_windows::window(app, "preview").and_then(|w| w.hwnd().ok()) {
        WINDOW.store(h.0 as isize, Ordering::SeqCst);
    }
}

pub fn destroy(app: &AppHandle) {
    hide();
    WINDOW.store(0, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("preview") {
        let _ = w.destroy();
    }
}

fn clear(thumbs: &mut Vec<(i64, isize)>) {
    for (_, t) in thumbs.drain(..) {
        let _ = unsafe { DwmUnregisterThumbnail(t) };
    }
}

pub fn hide() {
    let mut p = PREVIEW.lock().unwrap();
    if p.app.is_empty() {
        return;
    }
    p.app.clear();
    p.left_at = None;
    p.shown = false;
    clear(&mut p.thumbs);
    clear(&mut p.next);
    let _ = unsafe { ShowWindowAsync(HWND(raw() as _), SW_HIDE) };
}

/// Appelée par le fil de la barre : ferme l'aperçu quand la souris n'est ni dessus, ni sur la barre en dessous.
pub fn tick() {
    let mut p = PREVIEW.lock().unwrap();
    if p.app.is_empty() {
        return;
    }
    let mut r = RECT::default();
    let mut c = POINT::default();
    unsafe {
        let _ = GetWindowRect(HWND(raw() as _), &mut r);
        let _ = GetCursorPos(&mut c);
    }
    let bottom = dock::rect(&p.bar).map_or(r.bottom, |d| d.bottom);
    if (r.left..r.right).contains(&c.x) && (r.top..=bottom).contains(&c.y) {
        p.left_at = None;
    } else if p.left_at.get_or_insert_with(Instant::now).elapsed() > LEAVE {
        drop(p);
        hide();
    }
}

/// Prépare l'aperçu d'une application ; l'interface répond par `place_preview`.
#[tauri::command]
pub fn show_preview(app: AppHandle, window: WebviewWindow, id: String, center: f64) {
    let Some(a) = dock::app(&id).filter(|a| !a.windows.is_empty() && raw() != 0) else { return hide() };
    let mut p = PREVIEW.lock().unwrap();
    clear(&mut p.next);
    p.app = id;
    p.bar = window.label().to_string();
    p.center = center;
    p.left_at = None;
    let cards: Vec<Card> = a
        .windows
        .iter()
        .map(|w| {
            let mut card = Card { hwnd: w.hwnd, title: w.title.clone(), width: 0, height: 0 };
            // Réduite, une fenêtre n'a plus d'image : l'interface montre son icône.
            if !w.minimized {
                if let Ok(t) = unsafe { DwmRegisterThumbnail(HWND(raw() as _), HWND(w.hwnd as _)) } {
                    if let Ok(size) = unsafe { DwmQueryThumbnailSourceSize(t) } {
                        (card.width, card.height) = (size.cx, size.cy);
                    }
                    p.next.push((w.hwnd, t));
                }
            }
            card
        })
        .collect();
    let _ = app.emit_to("preview", "preview", serde_json::json!({ "id": a.id, "windows": cards }));
}

/// L'interface a disposé ses cadres : on y peint les miniatures, et on montre l'aperçu.
#[tauri::command]
pub fn place_preview(app: AppHandle, id: String, width: f64, height: f64, slots: Vec<Slot>) {
    let mut p = PREVIEW.lock().unwrap();
    let Some(bar) = dock::rect(&p.bar).filter(|_| p.app == id && !id.is_empty()) else { return }; // refermé ou remplacé entre-temps
    let own = HWND(raw() as _);
    let scale = app.get_webview_window(&p.bar).and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    unsafe {
        let px = |v: f64| (v * scale).round() as i32;
        let (w, h) = (px(width), px(height));
        let screen = widget::screen_of(bar);
        let x = left(bar.left + px(p.center), w, &screen, px(GAP));
        let y = bar.top - px(GAP) - h;
        widget::move_to(raw(), x, y, w, h);
        clear(&mut p.thumbs);
        p.thumbs = std::mem::take(&mut p.next);
        if !std::mem::replace(&mut p.shown, true) && widget::animations() {
            widget::slide_up(raw(), x, y, px(12.0));
        }
        for s in &slots {
            let Some((_, t)) = p.thumbs.iter().find(|(h, _)| *h == s.hwnd) else { continue };
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION,
                rcDestination: RECT { left: px(s.x), top: px(s.y), right: px(s.x + s.width), bottom: px(s.y + s.height) },
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(*t, &props);
        }
        let _ = ShowWindowAsync(own, SW_SHOWNOACTIVATE);
    }
}

/// Bord gauche d'un aperçu de largeur `w` centré sur `center`, sans sortir de l'écran.
fn left(center: i32, w: i32, screen: &RECT, gap: i32) -> i32 {
    (center - w / 2).min(screen.right - w - gap).max(screen.left + gap)
}

#[tauri::command]
pub fn hide_preview() {
    hide();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_screen() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1200 };
        assert_eq!(left(960, 400, &screen, 8), 760);
        assert_eq!(left(50, 400, &screen, 8), 8);
        assert_eq!(left(1900, 400, &screen, 8), 1512);
    }
}
