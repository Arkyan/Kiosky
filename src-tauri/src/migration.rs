//! Traces des anciens noms de l'application (« Toolbox », puis « Kiosk »).

/// Anciens identifiants de l'application, du plus récent au plus ancien : au premier lancement,
/// les réglages sont recopiés depuis le premier dossier trouvé. L'ancien reste en place.
const OLD_IDENTIFIERS: &[&str] = &["com.kiosk.desktop", "com.bebou.toolbox"];

pub fn migrate_old_config(new_dir: &std::path::Path) {
    if new_dir.join("settings.json").exists() {
        return;
    }
    let Some(parent) = new_dir.parent() else { return };
    let Some(old_dir) = OLD_IDENTIFIERS.iter().map(|id| parent.join(id)).find(|d| d.join("settings.json").exists())
    else {
        return;
    };
    if std::fs::create_dir_all(new_dir).is_err() {
        return;
    }
    for file in ["settings.json", "projects.json", "env-backups.json"] {
        let from = old_dir.join(file);
        if from.exists() {
            let _ = std::fs::copy(&from, new_dir.join(file));
        }
    }
}

/// L'application s'est appelée « Toolbox » puis « Kiosk » : ces anciennes entrées de démarrage
/// automatique pointeraient vers un exe disparu. On ne retire que la nôtre (lancée avec --minimized), jamais celle d'un autre
/// logiciel du même nom (JetBrains Toolbox…).
pub fn remove_old_autostart() {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    let Ok(run) = winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_READ | KEY_WRITE)
    else {
        return;
    };
    for (name, exe) in [("Toolbox", "toolbox.exe"), ("Kiosk", "kiosk.exe")] {
        if let Ok(cmd) = run.get_value::<String, _>(name) {
            let lower = cmd.to_lowercase();
            if lower.contains(exe) && lower.contains("--minimized") {
                let _ = run.delete_value(name);
            }
        }
    }
}
