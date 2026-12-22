//! Fenêtres ouvertes depuis la barre des tâches de Kiosky (menu des applis, centre de contrôle) :
//! posées au-dessus d'elle, et fermées dès qu'on clique ailleurs.

use crate::app_windows::window;
use crate::{dock, widget};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::RECT;

pub struct Popup {
    label: &'static str,
    /// Alignée sur la droite de la barre, au lieu de son milieu
    right: bool,
    /// Taille voulue, en pixels CSS
    size: Mutex<(f64, f64)>,
    window: AtomicIsize,
    open: AtomicBool,
    /// Un clic sur le bouton qui l'ouvre lui fait d'abord perdre le focus, donc se fermer : ce clic ne
    /// doit pas la rouvrir.
    closed: Mutex<Option<Instant>>,
}

pub static START: Popup = Popup::new("start", false, (640.0, 620.0));
pub static CONTROL: Popup = Popup::new("control", true, (380.0, 640.0));
pub static ALL: [&Popup; 2] = [&START, &CONTROL];

/// Position et taille (pixels physiques) dans `area`, au-dessus de `bar` si la barre est là.
fn bounds(area: &RECT, bar: Option<RECT>, size: (f64, f64), right: bool, scale: f64) -> (i32, i32, i32, i32) {
    let gap = (8.0 * scale).round() as i32;
    let floor = bar.map_or(area.bottom, |b| b.top);
    let w = ((size.0 * scale) as i32).min(area.right - area.left - 2 * gap);
    let h = ((size.1 * scale) as i32).min(floor - area.top - 2 * gap);
    let x = if right {
        bar.map_or(area.right, |b| b.right) - w
    } else {
        bar.map_or(area.left + area.right, |b| b.left + b.right) / 2 - w / 2
    };
    (x.clamp(area.left + gap, area.right - w - gap), floor - gap - h, w, h)
}

impl Popup {
    const fn new(label: &'static str, right: bool, size: (f64, f64)) -> Self {
        Self {
            label,
            right,
            size: Mutex::new(size),
            window: AtomicIsize::new(0),
            open: AtomicBool::new(false),
            closed: Mutex::new(None),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    pub fn raw(&self) -> isize {
        self.window.load(Ordering::SeqCst)
    }

    /// Crée la fenêtre à l'avance, pour que la première ouverture soit immédiate. Pas depuis le fil principal.
    pub fn prepare(&self, app: &AppHandle) {
        if let Some(h) = window(app, self.label).and_then(|w| w.hwnd().ok()) {
            self.window.store(h.0 as isize, Ordering::SeqCst);
        }
    }

    /// Renvoie sa place (gauche, haut) et la distance à parcourir pour y monter.
    fn place(&self, app: &AppHandle) -> Option<(i32, i32, i32)> {
        let w = app.get_webview_window(self.label)?;
        let bar = dock::anchor();
        let middle = bar.map(|b| ((b.left + b.right) as f64 / 2.0, (b.top + b.bottom) as f64 / 2.0));
        let on_bar = middle.and_then(|(x, y)| w.monitor_from_point(x, y).ok().flatten());
        let m = on_bar.or_else(|| w.primary_monitor().ok().flatten())?;
        let a = m.work_area();
        let (left, top) = (a.position.x, a.position.y);
        let area = RECT { left, top, right: left + a.size.width as i32, bottom: top + a.size.height as i32 };
        let size = *self.size.lock().unwrap();
        let (x, y, width, height) = bounds(&area, bar, size, self.right, m.scale_factor());
        // Directement par Windows : tant que la fenêtre n'a jamais été montrée, Tauri compte une barre de
        // titre qu'elle n'a pas, et le menu débordait sur la barre.
        widget::move_to(self.raw(), x, y, width, height);
        Some((x, y, (24.0 * m.scale_factor()) as i32))
    }

    /// L'interface connaît la hauteur de son contenu.
    pub fn set_height(&self, app: &AppHandle, height: f64) {
        self.size.lock().unwrap().1 = height;
        self.place(app);
    }

    fn show(&self, app: &AppHandle) {
        self.prepare(app);
        dock::anchor_at_cursor();
        let Some(w) = app.get_webview_window(self.label) else { return };
        let place = self.place(app).filter(|_| widget::animations());
        self.open.store(true, Ordering::SeqCst);
        let _ = app.emit_to(self.label, "palette-open", ());
        // Première image déjà en bas de sa course, pour ne pas la voir sauter.
        if let Some((x, y, distance)) = place {
            widget::slide_up(self.raw(), x, y, distance);
        }
        let _ = w.show();
        // Windows peut refuser le premier plan un instant (menu Démarrer qui se ferme). Sans le focus, la
        // fenêtre ne saurait pas quand se fermer : on insiste un peu, sinon on renonce.
        for _ in 0..12 {
            let _ = w.set_focus();
            std::thread::sleep(Duration::from_millis(40));
            if !self.is_open() || widget::foreground() == self.raw() {
                return;
            }
        }
        self.hide(app);
    }

    pub fn hide(&self, app: &AppHandle) {
        if self.open.swap(false, Ordering::SeqCst) {
            *self.closed.lock().unwrap() = Some(Instant::now());
        }
        if let Some(w) = app.get_webview_window(self.label) {
            let _ = w.hide();
        }
    }

    /// Ouvre ou ferme. Pas depuis le fil principal : la fenêtre est peut-être à créer.
    pub fn toggle(&self, app: &AppHandle) {
        let just_closed = self.closed.lock().unwrap().take().is_some_and(|t| t.elapsed() < Duration::from_millis(400));
        if self.is_open() || just_closed { self.hide(app) } else { self.show(app) }
    }

    pub fn destroy(&self, app: &AppHandle) {
        self.open.store(false, Ordering::SeqCst);
        self.window.store(0, Ordering::SeqCst);
        if let Some(w) = app.get_webview_window(self.label) {
            let _ = w.destroy();
        }
    }
}

/// Une fenêtre a perdu le focus : si c'est l'une des nôtres, elle se ferme (même délai que la palette).
pub fn on_blur(app: &AppHandle, label: &str) {
    let Some(p) = ALL.into_iter().find(|p| p.label == label) else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        if p.is_open() && widget::foreground() != p.raw() {
            p.hide(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let screen = rect(0, 0, 1920, 1200);
        let bar = Some(rect(460, 1120, 1460, 1190));
        let size = (640.0, 620.0);
        // Au-dessus de la barre, centrée sur elle ou alignée à sa droite.
        assert_eq!(bounds(&screen, bar, size, false, 1.0), (640, 492, 640, 620));
        assert_eq!(bounds(&screen, bar, size, true, 1.0), (820, 492, 640, 620));
        // Sans barre : en bas de la zone de travail.
        assert_eq!(bounds(&screen, None, size, false, 1.0), (640, 572, 640, 620));
        assert_eq!(bounds(&screen, None, size, true, 1.0), (1272, 572, 640, 620));
        // Petit écran : jamais plus haut que la place disponible.
        assert_eq!(bounds(&rect(0, 0, 1280, 600), Some(rect(0, 540, 200, 590)), size, false, 1.0), (8, 8, 640, 524));
    }
}
