//! Réglages persistants, stockés en JSON dans %APPDATA%\com.kiosky.desktop\settings.json

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PresetRule {
    /// Nom de l'exécutable en minuscules (ex. "spotify.exe")
    pub key: String,
    pub volume: f32,
    pub muted: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VolumePreset {
    pub name: String,
    pub rules: Vec<PresetRule>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FolderShortcut {
    pub name: String,
    pub path: String,
    /// Raccourci global (« Ctrl+Shift+1 »), vide = aucun
    pub shortcut: String,
    /// Application d'ouverture : « explorer », « terminal », « vscode »… (voir launcher.rs)
    pub open_with: String,
}

/// Application épinglée à la barre des tâches de Kiosky
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DockPin {
    /// « app:<identifiant> » ou « exe:<chemin> » (voir taskwindows.rs)
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub palette_shortcut: String,
    /// Couper / rétablir le micro, partout (vide = aucun raccourci)
    pub mic_shortcut: String,
    pub expander_enabled: bool,
    pub snippets: Vec<Snippet>,
    pub presets: Vec<VolumePreset>,
    pub picker_shortcut: String,
    /// Format copié par la pipette : "hex" | "rgb" | "hsl"
    pub color_format: String,
    /// Dernières couleurs prises, la plus récente en premier ("#RRGGBB")
    pub colors: Vec<String>,
    /// Affiche CPU / RAM / réseau dans l'infobulle de l'icône
    pub monitor_tooltip: bool,
    /// Remplace l'icône de la zone de notification par une jauge du CPU
    pub monitor_tray_icon: bool,
    /// Total libéré par le module Nettoyage depuis l'installation (octets)
    pub cleaned_total: u64,
    /// Masque les ports ouverts par Windows dans la page Ports
    pub ports_hide_system: bool,
    /// Noms de dossiers recherchés par le nettoyage (« node_modules »…)
    pub clean_folder_names: Vec<String>,
    /// Dossiers dans lesquels les chercher
    pub clean_roots: Vec<String>,
    pub folder_shortcuts: Vec<FolderShortcut>,
    /// Dossiers où chercher les projets (tous les disques si vide)
    pub project_roots: Vec<String>,
    pub project_favorites: Vec<String>,
    /// Dernière ouverture de chaque projet depuis Kiosky (chemin → secondes Unix)
    pub project_opened: HashMap<String, u64>,
    /// Nombre d'ouvertures de chaque résultat de la palette (action → compteur)
    pub launch_counts: HashMap<String, u32>,
    /// Dernières commandes « > » de la palette, la plus récente en premier
    pub shell_history: Vec<String>,
    /// Modules désactivés : cachés de l'interface et de la palette, sans travail en arrière-plan
    pub disabled_modules: Vec<String>,
    /// Sources de la palette désactivées (« apps », « web », « shell »…)
    pub palette_disabled: Vec<String>,
    pub widget_enabled: bool,
    /// Éléments affichés (« cpu », « ram », « net », « time »…)
    pub widget_items: Vec<String>,
    /// Ordre de tous les éléments, cochés ou non : cocher ne déplace rien
    pub widget_order: Vec<String>,
    /// « free » (déplaçable), « taskbar-left » ou « taskbar-right »
    pub widget_mode: String,
    /// Position en mode libre (pixels physiques), retenue après un déplacement
    pub widget_pos: Option<(i32, i32)>,
    pub widget_vertical: bool,
    /// Opacité du fond, de 0.3 à 1
    pub widget_opacity: f32,
    /// Barre des tâches de Kiosky
    pub dock_enabled: bool,
    /// Sur toute la largeur de l'écran, collée au bord
    pub dock_full: bool,
    /// S'efface quand la fenêtre utilisée passe à sa place
    pub dock_hide: bool,
    /// Remplace la barre des tâches de Windows, masquée (voir taskbar.rs)
    pub dock_replace: bool,
    /// La touche Windows ouvre le menu des applis de Kiosky (voir startmenu.rs)
    pub dock_winkey: bool,
    /// Une barre sur chaque écran, plutôt que sur le principal seulement
    pub dock_all_screens: bool,
    /// Icônes de notification dans la barre, quand elle remplace celle de Windows
    pub dock_tray: bool,
    pub dock_pins: Vec<DockPin>,
    /// Éléments affichés à droite (« projects », « docker », « clock »…), dans l'ordre
    pub dock_items: Vec<String>,
    /// La batterie, venue après coup, a été ajoutée aux éléments déjà enregistrés (absent : pas encore)
    #[serde(default)]
    pub dock_battery_added: bool,
    /// Cherche une nouvelle version au lancement, puis de temps en temps
    pub update_check: bool,
    /// Applications dont on ne propose plus la mise à jour (identifiants winget)
    pub updates_ignored: Vec<String>,
    /// Assistant de la palette : « claude » ou « gemini » (les clés API sont à part, voir ai.rs)
    pub ai_provider: String,
    pub ai_claude_model: String,
    pub ai_gemini_model: String,
    /// Tunnels SSH enregistrés (page SSH), ouverts à la demande
    pub ssh_tunnels: Vec<crate::ssh::Tunnel>,
    /// Dossiers de projet sur les serveurs SSH, ouverts directement depuis la palette
    pub ssh_projects: Vec<crate::ssh::RemoteProject>,
}

impl Settings {
    pub fn module_on(&self, id: &str) -> bool {
        !self.disabled_modules.iter().any(|m| m == id)
    }

    pub fn source_on(&self, id: &str) -> bool {
        !self.palette_disabled.iter().any(|m| m == id)
    }

    pub fn expander_active(&self) -> bool {
        self.expander_enabled && self.module_on("expander")
    }

    pub fn dock_active(&self) -> bool {
        self.dock_enabled && self.module_on("dock")
    }

    pub fn tooltip_active(&self) -> bool {
        self.monitor_tooltip && self.module_on("monitor")
    }

    pub fn gauge_active(&self) -> bool {
        self.monitor_tray_icon && self.module_on("monitor")
    }
}

impl Default for Settings {
    fn default() -> Self {
        let s = |t: &str, x: &str| Snippet { trigger: t.into(), text: x.into() };
        Self {
            palette_shortcut: "Ctrl+Shift+Space".into(),
            mic_shortcut: "Ctrl+Alt+M".into(),
            expander_enabled: true,
            snippets: vec![
                s(";date", "{date}"),
                s(";heure", "{heure}"),
                s(";mail", "ton.adresse@mail.fr"),
                s(";sig", "Cordialement,\nPrénom Nom"),
            ],
            presets: vec![],
            picker_shortcut: "Super+Shift+C".into(),
            color_format: "hex".into(),
            colors: vec![],
            monitor_tooltip: true,
            monitor_tray_icon: true,
            cleaned_total: 0,
            ports_hide_system: true,
            clean_folder_names: vec!["node_modules".into()],
            clean_roots: vec![],
            folder_shortcuts: vec![],
            project_roots: vec![],
            project_favorites: vec![],
            project_opened: HashMap::new(),
            launch_counts: HashMap::new(),
            shell_history: vec![],
            disabled_modules: vec![],
            palette_disabled: vec![],
            widget_enabled: false,
            widget_items: ["cpu", "ram", "net", "time"].iter().map(|s| s.to_string()).collect(),
            widget_order: ["cpu", "gpu", "ram", "net", "time", "date", "battery", "ports", "tunnels", "docker", "updates", "media", "volume", "mic"].iter().map(|s| s.to_string()).collect(),
            widget_mode: "taskbar-left".into(),
            widget_pos: None,
            widget_vertical: false,
            widget_opacity: 0.85,
            dock_enabled: false,
            dock_full: false,
            dock_hide: true,
            dock_replace: false,
            dock_winkey: false,
            dock_all_screens: true,
            dock_tray: true,
            dock_pins: vec![],
            dock_items: ["projects", "docker", "ports", "ssh", "cpu", "ram", "battery", "clock"].iter().map(|s| s.to_string()).collect(),
            dock_battery_added: true,
            update_check: true,
            updates_ignored: vec![],
            ai_provider: "claude".into(),
            ai_claude_model: "claude-opus-5-6".into(),
            ai_gemini_model: "gemini-flash-latest".into(),
            ssh_tunnels: vec![],
            ssh_projects: vec![],
        }
    }
}

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub path: PathBuf,
    /// Réglages illisibles au lancement : message montré jusqu'à ce que l'utilisateur le ferme
    pub warning: Mutex<Option<String>>,
}

/// Le fichier en place n'a pas pu être lu ni mis de côté : `save` ne doit pas l'écraser.
static UNREAD_FILE: AtomicBool = AtomicBool::new(false);

/// Lit les réglages. Un fichier illisible n'est jamais écrasé : il est mis de côté, et le second
/// élément renvoyé explique à l'utilisateur ce qui s'est passé.
pub fn load(path: &Path) -> (Settings, Option<String>) {
    let error = match read(path) {
        Ok(None) => return (Settings::default(), None), // premier lancement
        Ok(Some(bytes)) => match serde_json::from_slice::<Settings>(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)) {
            Ok(mut s) => {
                add_battery(&mut s);
                s.ai_claude_model = current_claude_model(&s.ai_claude_model).to_string();
                return (s, None);
            }
            Err(e) => e.to_string(),
        },
        Err(e) => e.to_string(),
    };
    let settings = Settings::default();
    let warning = match set_aside(path) {
        Ok(copy) => {
            // Un fichier sain tout de suite : sans lui, le prochain lancement se croirait le premier.
            let _ = save(path, &settings);
            format!(
                "Tes réglages étaient illisibles ({error}). Kiosky est reparti des réglages par défaut ; l'ancien fichier est gardé ici : {}",
                copy.display()
            )
        }
        Err(e) => {
            UNREAD_FILE.store(true, Ordering::SeqCst);
            format!(
                "Tes réglages n'ont pas pu être lus ({error}) ni mis de côté ({e}). Kiosky utilise les réglages par défaut, sans toucher au fichier : {}",
                path.display()
            )
        }
    };
    (settings, Some(warning))
}

/// Une seule fois : ensuite, la retirer de la barre est un choix.
fn add_battery(s: &mut Settings) {
    if !std::mem::replace(&mut s.dock_battery_added, true) && !s.dock_items.iter().any(|i| i == "battery") {
        let at = s.dock_items.iter().position(|i| i == "clock").unwrap_or(s.dock_items.len());
        s.dock_items.insert(at, "battery".into());
    }
}

/// Contenu du fichier, None s'il n'existe pas. Quelques essais : OneDrive ou un antivirus peut le
/// tenir un court instant.
fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if tries >= 5 => return Err(e),
            Err(_) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}

/// Renomme le fichier en « settings-illisible-<date>.json », à côté.
fn set_aside(path: &Path) -> std::io::Result<PathBuf> {
    let copy = path.with_file_name(format!("settings-illisible-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")));
    std::fs::rename(path, &copy)?;
    Ok(copy)
}

/// Modèles retirés de la liste des réglages → leur successeur dans la même gamme.
fn current_claude_model(model: &str) -> &str {
    match model {
        "claude-opus-5-5" => "claude-opus-5-6",
        "claude-sonnet-5-5" => "claude-sonnet-5-6",
        "claude-haiku-4-5" => "claude-haiku-5-5",
        other => other,
    }
}

pub fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if UNREAD_FILE.load(Ordering::SeqCst) {
        if path.exists() {
            set_aside(path).map_err(|e| format!("Réglages non enregistrés, l'ancien fichier est inaccessible : {e}"))?;
        }
        UNREAD_FILE.store(false, Ordering::SeqCst);
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    // Écriture atomique : fichier temporaire puis renommage.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    fn set_aside_files(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        v.retain(|p| p.file_name().unwrap().to_string_lossy().starts_with("settings-illisible-"));
        v
    }

    // Un seul test : UNREAD_FILE est commun à tout le programme.
    #[test]
    fn battery_added_once() {
        let mut s: Settings = serde_json::from_str(r#"{"dock_items":["cpu","clock"]}"#).unwrap();
        add_battery(&mut s);
        assert_eq!(s.dock_items, ["cpu", "battery", "clock"]);
        s.dock_items.remove(1);
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        add_battery(&mut s);
        assert_eq!(s.dock_items, ["cpu", "clock"]);
    }

    #[test]
    fn unreadable_settings_are_kept() {
        let dir = std::env::temp_dir().join(format!("kiosky-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");

        // Premier lancement : rien à signaler.
        assert!(load(&path).1.is_none());

        // Aller-retour, avec un BOM (fichier retouché dans un éditeur) et un ancien modèle.
        let s = Settings { palette_shortcut: "Ctrl+K".into(), ai_claude_model: "claude-haiku-4-5".into(), ..Default::default() };
        save(&path, &s).unwrap();
        let json = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("\u{feff}{json}")).unwrap();
        let (read, warning) = load(&path);
        assert!(warning.is_none());
        assert_eq!((read.palette_shortcut.as_str(), read.ai_claude_model.as_str()), ("Ctrl+K", "claude-haiku-5-5"));

        // Fichier abîmé : gardé tel quel à côté, et un fichier sain à sa place.
        std::fs::write(&path, "{ \"snippets\": [").unwrap();
        assert!(load(&path).1.is_some());
        let kept = set_aside_files(&dir);
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), "{ \"snippets\": [");
        assert!(load(&path).1.is_none());

        // Fichier tenu par un autre programme : ni lu, ni écrasé, puis mis de côté une fois libéré.
        std::fs::write(&path, "précieux").unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert!(load(&path).1.is_some());
        assert!(save(&path, &s).is_err());
        drop(lock);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "précieux");
        save(&path, &s).unwrap();
        assert!(set_aside_files(&dir).iter().any(|p| std::fs::read_to_string(p).unwrap() == "précieux"));
        assert_eq!(load(&path).0.palette_shortcut, "Ctrl+K");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
