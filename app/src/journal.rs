//! Journal d'erreurs : `journal.txt` dans le dossier des réglages. Sous Windows, un programme
//! sans console perd ce qu'il écrit sur la sortie d'erreur ; ce fichier le garde.
//!
//! Il reste sur l'ordinateur : rien n'est envoyé.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::settings;

/// Au-delà, le journal est remis à zéro au lancement (l'ancien est gardé en `journal.ancien.txt`).
const MAX_SIZE: u64 = 256 * 1024;

pub fn path() -> Option<PathBuf> {
    settings::config_dir().map(|d| d.join("journal.txt"))
}

/// À appeler une fois au lancement : limite la taille et note aussi les plantages.
pub fn init() {
    if let Some(path) = path() {
        rotate(&path);
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        note(&format!("plantage : {info}"));
        default(info);
    }));
}

/// Note une erreur dans le journal (et sur la sortie d'erreur).
pub fn note(text: &str) {
    eprintln!("{text}");
    if let Some(path) = path() {
        append(&path, text);
    }
}

fn append(path: &Path, text: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S");
    let line = format!("{now} [{}] {text}\n", env!("CARGO_PKG_VERSION"));
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(line.as_bytes()));
}

fn rotate(path: &Path) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_SIZE) {
        let _ = std::fs::rename(path, path.with_file_name("journal.ancien.txt"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_keeps_lines_and_stays_small() {
        let dir = std::env::temp_dir().join(format!("rouage-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("journal.txt");
        append(&path, "premier");
        append(&path, "second");
        rotate(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().next().unwrap().ends_with("premier"));

        std::fs::write(&path, vec![b'x'; MAX_SIZE as usize + 1]).unwrap();
        rotate(&path);
        assert!(!path.exists());
        assert!(dir.join("journal.ancien.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
