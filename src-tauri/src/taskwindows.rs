//! Fenêtres ouvertes, regroupées par application, comme dans la barre des tâches de Windows.
//!
//! Une application est désignée par « app:<identifiant> » si elle est dans le menu Démarrer (l'action
//! de la palette, qui donne aussi son icône), sinon par « exe:<chemin> ».

use crate::audio::{pretty_name, process_path};
use crate::settings::DockPin;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::{Interface, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
use windows::Win32::UI::Shell::{IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindowAsync, SwitchToThisWindow, GWL_EXSTYLE,
    GW_OWNER, SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// System.AppUserModel.ID : l'identifiant par lequel Windows regroupe les fenêtres.
const PKEY_APP_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

const EXPLORER_ID: &str = "Microsoft.Windows.Explorer";

#[derive(Serialize, Clone, PartialEq)]
pub struct Win {
    pub hwnd: i64,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}

#[derive(Serialize, Clone, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub pinned: bool,
    pub windows: Vec<Win>,
}

// ───────────────────────────── Applications du menu Démarrer ─────────────────────────────

/// Un raccourci .lnk, réduit à ce qui permet de reconnaître son programme.
struct Link {
    name: String,
    app_id: String,
    target: String,
    args: String,
}

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

fn read_link(path: &Path) -> Option<Link> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let (mut target, mut args) = ([0u16; 1024], [0u16; 1024]);
        let _ = link.GetPath(&mut target, std::ptr::null_mut(), 0);
        let _ = link.GetArguments(&mut args);
        let app_id = link.cast::<IPropertyStore>().ok().map(|s| store_app_id(&s)).unwrap_or_default();
        Some(Link { name: path.file_stem()?.to_string_lossy().into_owned(), app_id, target: text(&target), args: text(&args) })
    }
}

fn store_app_id(store: &IPropertyStore) -> String {
    unsafe { store.GetValue(&PKEY_APP_ID) }.map(|v| v.to_string()).unwrap_or_default()
}

fn links_in(dir: &Path, depth: u32, out: &mut Vec<Link>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            if depth > 0 {
                links_in(&path, depth - 1, out);
            }
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.extend(read_link(&path));
        }
    }
}

fn known_folder(id: &GUID) -> Option<String> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path
    }
}

/// « {6D809377-…}\Git\git-bash.exe » → chemin complet. Les autres identifiants ne changent pas.
fn expand_folder(id: &str, folder: impl Fn(&GUID) -> Option<String>) -> String {
    let expanded = id.strip_prefix('{').and_then(|r| r.split_once('}')).and_then(|(guid, rest)| {
        let guid = u128::from_str_radix(&guid.replace('-', ""), 16).ok()?;
        Some(folder(&GUID::from_u128(guid))? + rest)
    });
    expanded.unwrap_or_else(|| id.to_string())
}

/// Applications du menu Démarrer, retrouvables par identifiant ou par programme.
#[derive(Default)]
pub struct Index {
    /// Identifiant en minuscules → (identifiant, nom)
    by_id: HashMap<String, (String, String)>,
    /// Programme en minuscules → identifiant en minuscules
    by_exe: HashMap<String, String>,
    /// Installateurs « Squirrel » (Discord…) : dossier, programme → identifiant
    updaters: Vec<(String, String, String)>,
}

impl Index {
    /// `apps` : (nom, identifiant), voir search::start_apps.
    fn new(apps: &[(String, String)], links: &[Link], folder: impl Fn(&GUID) -> Option<String>) -> Self {
        let mut index = Index::default();
        let mut by_name = HashMap::new();
        for (name, id) in apps {
            let key = id.to_lowercase();
            let path = expand_folder(id, &folder).to_lowercase();
            if path.ends_with(".exe") && path.contains(":\\") {
                index.by_exe.entry(path).or_insert_with(|| key.clone());
            }
            by_name.entry(name.to_lowercase()).or_insert_with(|| key.clone());
            index.by_id.entry(key).or_insert_with(|| (id.clone(), name.clone()));
        }
        for l in links {
            let id = l.app_id.to_lowercase();
            // Sans identifiant propre, Windows en invente un : il reste le nom du raccourci.
            let Some(id) = index.by_id.contains_key(&id).then_some(id).or_else(|| by_name.get(&l.name.to_lowercase()).cloned())
            else {
                continue;
            };
            let target = l.target.to_lowercase();
            if let (Some((_, exe)), Some((dir, _))) = (l.args.split_once("--processStart"), target.rsplit_once('\\')) {
                let exe = exe.trim_start_matches(['=', ' ']).split(' ').next().unwrap_or_default().trim_matches('"');
                index.updaters.push((format!("{dir}\\"), format!("\\{}", exe.to_lowercase()), id));
            } else if l.args.trim().is_empty() && target.ends_with(".exe") {
                // Avec des arguments, le programme sert à plusieurs raccourcis (cmd.exe…).
                index.by_exe.entry(target).or_insert(id);
            }
        }
        index
    }

    pub fn load(apps: &[(String, String)]) -> Self {
        let mut links = Vec::new();
        for var in ["ProgramData", "APPDATA"] {
            let dir = PathBuf::from(std::env::var(var).unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs");
            links_in(&dir, 3, &mut links);
        }
        Self::new(apps, &links, known_folder)
    }

    /// (désignation, nom) d'une fenêtre, d'après ses identifiants possibles et son programme.
    fn resolve(&self, app_ids: &[String], exe: &str) -> (String, String) {
        let path = exe.to_lowercase();
        let key = if let Some(key) = app_ids.iter().map(|id| id.to_lowercase()).find(|id| self.by_id.contains_key(id)) {
            Some(key)
        } else if path.ends_with("\\explorer.exe") {
            Some(EXPLORER_ID.to_lowercase())
        } else {
            self.by_exe.get(&path).cloned().or_else(|| {
                self.updaters.iter().find(|(d, e, _)| path.starts_with(d) && path.ends_with(e)).map(|u| u.2.clone())
            })
        };
        match key.and_then(|k| self.by_id.get(&k)) {
            Some((id, name)) => (format!("app:{id}"), name.clone()),
            None => (format!("exe:{exe}"), pretty_name(path.rsplit('\\').next().unwrap_or(&path))),
        }
    }
}

/// Applications épinglées à la barre des tâches de Windows (les raccourcis classiques : les
/// applications du Store n'y laissent pas de fichier).
pub fn windows_pins(index: &Index) -> Vec<DockPin> {
    let dir = PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut links = Vec::new();
    links_in(&dir, 0, &mut links);
    let mut pins: Vec<DockPin> = Vec::new();
    for l in links {
        // Le raccourci de l'Explorateur n'a pas de programme cible.
        let named = index.by_id.values().find(|(_, name)| name.eq_ignore_ascii_case(&l.name));
        let (id, name) = match named {
            Some((id, name)) => (format!("app:{id}"), name.clone()),
            None if l.target.is_empty() && l.app_id.is_empty() => index.resolve(&[EXPLORER_ID.into()], ""),
            None => index.resolve(&[l.app_id], &l.target),
        };
        let usable = id.starts_with("app:") || id.to_lowercase().ends_with(".exe");
        if usable && !pins.iter().any(|p| p.id == id) {
            pins.push(DockPin { id, name });
        }
    }
    pins
}

// ───────────────────────────── Fenêtres ─────────────────────────────

fn hwnd(raw: i64) -> HWND {
    HWND(raw as isize as _)
}

unsafe extern "system" fn collect(h: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(h);
    BOOL::from(true)
}

/// Même règle que Windows : une fenêtre visible, avec un titre, sans propriétaire, qui n'est pas une
/// palette d'outils. Celles des autres bureaux virtuels et les applis suspendues sont « masquées ».
fn on_taskbar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_APPWINDOW.0 == 0 {
            let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null());
            if owned || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
                return false;
            }
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
        if cloaked != 0 {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class) as usize;
        !matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW")
    }
}

fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Identifiants possibles : celui de la fenêtre, puis celui du paquet (applis du Store). Certaines,
/// comme Claude, donnent à leur fenêtre un identifiant que le menu Démarrer ne connaît pas.
fn app_ids(h: HWND, pid: u32) -> Vec<String> {
    let mut ids = Vec::new();
    unsafe {
        if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(h) {
            ids.push(store_app_id(&store));
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return ids };
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let result = GetApplicationUserModelId(process, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(process);
        if result.is_ok() {
            ids.push(text(&buf));
        }
    }
    ids
}

struct Known {
    hwnd: i64,
    pid: u32,
    id: String,
    name: String,
}

/// Suit les fenêtres d'un relevé à l'autre : l'ordre d'apparition ne change pas, et une
/// application n'est identifiée qu'une fois par fenêtre.
#[derive(Default)]
pub struct Tracker {
    known: Vec<Known>,
}

impl Tracker {
    /// Les applications ont changé : tout est à identifier de nouveau, sans perdre l'ordre.
    pub fn forget_names(&mut self) {
        self.known.iter_mut().for_each(|k| k.id.clear());
    }

    /// `own_main` : fenêtre principale de Kiosky, la seule des nôtres à montrer.
    pub fn apps(&mut self, index: &Index, pins: &[DockPin], active: i64, own_main: Option<i64>) -> Vec<App> {
        let mut all: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        }
        let own = std::process::id();
        let mut titles = HashMap::new();
        for h in all {
            let raw = h.0 as isize as i64;
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if !on_taskbar(h) || (pid == own && own_main != Some(raw)) {
                continue;
            }
            let title = title(h);
            if title.is_empty() {
                continue;
            }
            titles.insert(raw, title);
            // Windows réutilise les numéros de fenêtre : le processus doit être le même.
            match self.known.iter_mut().find(|k| k.hwnd == raw) {
                Some(k) if k.pid == pid && !k.id.is_empty() => {}
                found => {
                    let (id, name) = index.resolve(&app_ids(h, pid), &process_path(pid).unwrap_or_default());
                    let new = Known { hwnd: raw, pid, id, name };
                    match found {
                        Some(k) => *k = new,
                        None => self.known.push(new),
                    }
                }
            }
        }
        self.known.retain(|k| titles.contains_key(&k.hwnd));
        let windows = self.known.iter().map(|k| {
            let minimized = unsafe { IsIconic(hwnd(k.hwnd)) }.as_bool();
            let win = Win { hwnd: k.hwnd, title: titles[&k.hwnd].clone(), active: k.hwnd == active && !minimized, minimized };
            (k.id.as_str(), k.name.as_str(), win)
        });
        group(pins, windows)
    }
}

/// Les épinglées d'abord, dans leur ordre, puis les autres par ordre d'apparition.
fn group<'a>(pins: &[DockPin], windows: impl Iterator<Item = (&'a str, &'a str, Win)>) -> Vec<App> {
    let mut apps: Vec<App> =
        pins.iter().map(|p| App { id: p.id.clone(), name: p.name.clone(), pinned: true, windows: Vec::new() }).collect();
    for (id, name, win) in windows {
        match apps.iter_mut().find(|a| a.id.eq_ignore_ascii_case(id)) {
            Some(a) => a.windows.push(win),
            None => apps.push(App { id: id.into(), name: name.into(), pinned: false, windows: vec![win] }),
        }
    }
    apps
}

// ───────────────────────────── Actions ─────────────────────────────

fn check(raw: i64) -> Result<HWND, String> {
    let h = hwnd(raw);
    if unsafe { IsWindow(h) }.as_bool() { Ok(h) } else { Err("Cette fenêtre n'existe plus".into()) }
}

pub fn focus(raw: i64) -> Result<(), String> {
    let h = check(raw)?;
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        // Windows refuse parfois le premier plan à un programme qui ne l'a pas : seconde voie.
        if !SetForegroundWindow(h).as_bool() {
            SwitchToThisWindow(h, true);
        }
    }
    Ok(())
}

pub fn minimize(raw: i64) -> Result<(), String> {
    let h = check(raw)?;
    unsafe {
        let _ = ShowWindowAsync(h, SW_MINIMIZE);
    }
    Ok(())
}

/// Demande à la fenêtre de se fermer, comme sa croix : elle peut proposer d'enregistrer.
pub fn close(raw: i64) -> Result<(), String> {
    let h = check(raw)?;
    unsafe { PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0)) }
        .map_err(|_| "Windows refuse de fermer cette fenêtre (programme lancé en administrateur ?)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: &str, app_id: &str, target: &str, args: &str) -> Link {
        Link { name: name.into(), app_id: app_id.into(), target: target.into(), args: args.into() }
    }

    #[test]
    fn identifies_apps() {
        let apps: Vec<(String, String)> = [
            ("Discord", "com.squirrel.Discord.Discord"),
            ("Git Bash", r"{6D809377-6AF0-444B-8957-A3773F02200E}\Git\git-bash.exe"),
            ("Outil", "Microsoft.AutoGenerated.{67DEE369-C509-982D-F248-ABCEA8A27352}"),
            ("Invite spéciale", "Microsoft.AutoGenerated.{00000000-C509-982D-F248-ABCEA8A27352}"),
            ("Explorateur de fichiers", EXPLORER_ID),
            ("Bloc-notes", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
        ]
        .map(|(n, i)| (n.to_string(), i.to_string()))
        .into();
        let links = [
            link("Discord", "com.squirrel.Discord.Discord", r"C:\U\Discord\Update.exe", "--processStart Discord.exe"),
            link("Outil", "", r"C:\Outil\outil.exe", ""),
            link("Invite spéciale", "", r"C:\Windows\System32\cmd.exe", "/k vcvars"),
        ];
        let index = Index::new(&apps, &links, |_| Some(r"C:\Program Files".into()));
        let id = |a: &str, e: &str| index.resolve(&["inconnu".into(), a.into()], e).0;
        assert_eq!(id("", r"C:\U\Discord\app-1.0.9\Discord.exe"), "app:com.squirrel.Discord.Discord");
        assert_eq!(id("", r"C:\Program Files\Git\git-bash.exe"), format!("app:{}", apps[1].1));
        assert_eq!(id("", r"c:\outil\OUTIL.exe"), format!("app:{}", apps[2].1));
        assert_eq!(id("", r"C:\Windows\explorer.exe"), format!("app:{EXPLORER_ID}"));
        assert_eq!(id("microsoft.windowsnotepad_8wekyb3d8bbwe!App", r"C:\x\Notepad.exe"), format!("app:{}", apps[5].1));
        // cmd.exe n'est pas « Invite spéciale » : ce raccourci lui passe des arguments.
        assert_eq!(id("", r"C:\Windows\System32\cmd.exe"), r"exe:C:\Windows\System32\cmd.exe");
    }

    #[test]
    fn groups_windows() {
        let win = |hwnd| Win { hwnd, title: "t".into(), active: false, minimized: false };
        let pins = [DockPin { id: "app:B".into(), name: "B".into() }, DockPin { id: "app:C".into(), name: "C".into() }];
        let apps = group(&pins, [("app:A", "A", win(1)), ("app:b", "B", win(2)), ("app:A", "A", win(3))].into_iter());
        let seen: Vec<(&str, bool, usize)> = apps.iter().map(|a| (a.name.as_str(), a.pinned, a.windows.len())).collect();
        assert_eq!(seen, [("B", true, 1), ("C", true, 0), ("A", false, 2)]);
    }
}
