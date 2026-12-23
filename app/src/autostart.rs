//! Lancement discret au démarrage de l'ordinateur : Rouage est lancé avec [`FLAG`], vérifie les
//! échéances du dernier fichier ouvert, affiche une notification s'il y en a, puis se ferme sans
//! ouvrir de fenêtre.
//!
//! - Windows : valeur `Rouage` de `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` ;
//! - Linux : `~/.config/autostart/rouage.desktop` (norme freedesktop) ;
//! - macOS : `~/Library/LaunchAgents/fr.rouage.echeances.plist`.

use std::path::PathBuf;

/// Argument de la ligne de commande du lancement au démarrage.
pub const FLAG: &str = "--echeances";

/// Chemin de l'exécutable à lancer. Une AppImage s'exécute depuis un point de montage temporaire :
/// c'est le fichier `.AppImage` lui-même qu'il faut lancer.
fn executable() -> std::io::Result<PathBuf> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        return Ok(PathBuf::from(appimage));
    }
    std::env::current_exe()
}

/// Inscrit (ou retire) Rouage des programmes lancés au démarrage.
pub fn set_enabled(on: bool) -> std::io::Result<()> {
    if on {
        platform::enable(&executable()?)
    } else {
        platform::disable()
    }
}

/// Garde l'inscription au démarrage sur l'exécutable lancé : il a pu changer de dossier (passage
/// d'une installation à une autre), et l'ancienne inscription relancerait une ancienne version.
pub fn refresh() {
    if is_enabled()
        && let Err(e) = set_enabled(true)
    {
        crate::journal::note(&format!("inscription au démarrage non mise à jour : {e}"));
    }
}

/// Rouage est-il inscrit au démarrage ?
pub fn is_enabled() -> bool {
    platform::is_enabled()
}

#[cfg(windows)]
mod platform {
    use std::path::Path;

    use windows_registry::CURRENT_USER;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "Rouage";

    fn io(e: impl std::fmt::Display) -> std::io::Error {
        std::io::Error::other(e.to_string())
    }

    pub fn enable(exe: &Path) -> std::io::Result<()> {
        let command = format!("\"{}\" {}", exe.display(), super::FLAG);
        CURRENT_USER
            .create(RUN)
            .and_then(|key| key.set_string(NAME, &command))
            .map_err(io)
    }

    pub fn disable() -> std::io::Result<()> {
        let key = CURRENT_USER.create(RUN).map_err(io)?;
        if key.get_string(NAME).is_ok() {
            key.remove_value(NAME).map_err(io)?;
        }
        Ok(())
    }

    pub fn is_enabled() -> bool {
        CURRENT_USER
            .open(RUN)
            .and_then(|key| key.get_string(NAME))
            .is_ok()
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::{Path, PathBuf};

    fn plist() -> Option<PathBuf> {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library/LaunchAgents/fr.rouage.echeances.plist"))
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    pub fn enable(exe: &Path) -> std::io::Result<()> {
        let path = plist().ok_or_else(|| std::io::Error::other("HOME"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let exe = xml_escape(&exe.to_string_lossy());
        std::fs::write(
            path,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>fr.rouage.echeances</string>
  <key>ProgramArguments</key>
  <array><string>{exe}</string><string>{}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
                super::FLAG
            ),
        )
    }

    pub fn disable() -> std::io::Result<()> {
        match plist() {
            Some(p) if p.exists() => std::fs::remove_file(p),
            _ => Ok(()),
        }
    }

    pub fn is_enabled() -> bool {
        plist().is_some_and(|p| p.exists())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::path::{Path, PathBuf};

    fn desktop_file() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("autostart/rouage.desktop"))
    }

    pub fn enable(exe: &Path) -> std::io::Result<()> {
        let path = desktop_file().ok_or_else(|| std::io::Error::other("HOME"))?;
        write_entry(&path, exe)
    }

    pub(super) fn write_entry(path: &Path, exe: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Exec : chemin entre guillemets, avec `"`, `` ` ``, `$` et `\` échappés (norme freedesktop).
        let exe: String = exe
            .to_string_lossy()
            .chars()
            .flat_map(|c| {
                let escape = matches!(c, '"' | '`' | '$' | '\\');
                escape.then_some('\\').into_iter().chain([c])
            })
            .collect();
        std::fs::write(
            path,
            format!(
                "[Desktop Entry]\nType=Application\nName=Rouage\n\
                 Comment=Échéances des véhicules\nExec=\"{exe}\" {}\n\
                 Terminal=false\nX-GNOME-Autostart-enabled=true\n",
                super::FLAG
            ),
        )
    }

    pub fn disable() -> std::io::Result<()> {
        match desktop_file() {
            Some(p) if p.exists() => std::fs::remove_file(p),
            _ => Ok(()),
        }
    }

    pub fn is_enabled() -> bool {
        desktop_file().is_some_and(|p| p.exists())
    }
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_quotes_the_path() {
        let dir = std::env::temp_dir().join(format!("rouage-autostart-{}", std::process::id()));
        let path = dir.join("autostart/rouage.desktop");
        platform::write_entry(&path, std::path::Path::new("/opt/Rouage $1/rouage")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Exec=\"/opt/Rouage \\$1/rouage\" --echeances\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
