//! Réglages de l'utilisateur (fichiers récents, thème, langue), dans un petit fichier JSON :
//! `%APPDATA%\Rouage\reglages.json` sous Windows, `~/Library/Application Support/Rouage` sous
//! macOS, `$XDG_CONFIG_HOME/rouage` (ou `~/.config/rouage`) ailleurs.
//! `ROUAGE_CONFIG_DIR` remplace ce dossier (tests, captures d'écran).
//!
//! Un fichier absent ou illisible donne les réglages par défaut : rien ne doit empêcher Rouage
//! de démarrer.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Extension des fichiers Rouage.
pub const EXTENSION: &str = "rge";
/// Ancienne extension (jusqu'à la v0.1.3), toujours ouverte.
pub const OLD_EXTENSION: &str = "rouage";
/// Nombre de fichiers gardés dans « Fichiers récents ».
const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Le plus récent en premier.
    pub recent: Vec<PathBuf>,
    /// 0 : comme le système, 1 : clair, 2 : sombre.
    pub theme: i32,
    /// Notification des échéances au lancement.
    pub notifications: bool,
    /// Langue de l'interface : `"fr"` ou `"en"`.
    pub language: String,
    /// Animations de l'interface (Affichage → Animations).
    pub animations: bool,
    /// Second dossier où ranger les copies de sécurité (autre disque, cloud…).
    pub backup_dir: Option<PathBuf>,
    /// Fichiers dont les échéances sont vérifiées au démarrage de l'ordinateur.
    pub watched: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            theme: 0,
            notifications: true,
            language: "fr".into(),
            animations: true,
            backup_dir: None,
            watched: Vec::new(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        config_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|text| Self::from_json(&text))
            .unwrap_or_default()
    }

    /// Enregistre les réglages ; une erreur est ignorée (dossier en lecture seule…).
    pub fn save(&self) {
        let Some(path) = config_file() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, self.to_json());
    }

    fn from_json(text: &str) -> Self {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let paths = |v: &Value| -> Option<Vec<PathBuf>> {
            let a = v.as_array()?;
            Some(
                a.iter()
                    .filter_map(Value::as_str)
                    .map(PathBuf::from)
                    .collect(),
            )
        };
        let mut recent = paths(&v["recent"]).unwrap_or_default();
        recent.truncate(MAX_RECENT);
        // Avant la 0.1.34, seul le dernier fichier ouvert était suivi.
        let watched =
            paths(&v["watched"]).unwrap_or_else(|| recent.first().cloned().into_iter().collect());
        let backup_dir = v["backup_dir"].as_str().map(PathBuf::from);
        let theme = v["theme"]
            .as_i64()
            .filter(|t| (0..=2).contains(t))
            .unwrap_or(0) as i32;
        let notifications = v["notifications"].as_bool().unwrap_or(true);
        let animations = v["animations"].as_bool().unwrap_or(true);
        let language = match v["language"].as_str() {
            Some("en") => "en",
            _ => "fr",
        }
        .to_string();
        Self {
            recent,
            theme,
            notifications,
            language,
            animations,
            backup_dir,
            watched,
        }
    }

    fn to_json(&self) -> String {
        let texts = |paths: &[PathBuf]| -> Vec<String> {
            paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        };
        serde_json::to_string_pretty(&json!({
            "recent": texts(&self.recent),
            "theme": self.theme,
            "notifications": self.notifications,
            "language": self.language,
            "animations": self.animations,
            "backup_dir": self.backup_dir.as_ref().map(|d| d.to_string_lossy()),
            "watched": texts(&self.watched),
        }))
        .unwrap_or_default()
    }

    /// Place `path` en tête des fichiers récents.
    pub fn push_recent(&mut self, path: &Path) {
        let path = absolute(path);
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn is_watched(&self, path: &Path) -> bool {
        self.watched.contains(&absolute(path))
    }

    pub fn set_watched(&mut self, path: &Path, on: bool) {
        let path = absolute(path);
        self.watched.retain(|p| p != &path);
        if on {
            self.watched.push(path);
        }
    }

    pub fn remove_recent(&mut self, path: &Path) {
        let path = absolute(path);
        self.recent.retain(|p| p != &path);
    }
}

/// Chemin absolu, sans résoudre les liens (le fichier peut ne pas encore exister).
pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Ajoute `.rge` si le nom choisi n'a pas déjà une extension Rouage.
pub fn with_rouage_extension(path: PathBuf) -> PathBuf {
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case(EXTENSION) || e.eq_ignore_ascii_case(OLD_EXTENSION) => {
            path
        }
        _ => {
            let mut name = path.as_os_str().to_owned();
            name.push(".");
            name.push(EXTENSION);
            PathBuf::from(name)
        }
    }
}

pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("ROUAGE_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Rouage"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/Rouage"));
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|d| d.join("rouage"))
}

fn config_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("reglages.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = Settings {
            theme: 2,
            notifications: false,
            language: "en".into(),
            animations: false,
            ..Default::default()
        };
        let a = std::env::temp_dir().join("garage.rge");
        let b = std::env::temp_dir().join("famille.rge");
        s.push_recent(&a);
        s.push_recent(&b);
        s.push_recent(&a);
        assert_eq!(s.recent, vec![a.clone(), b.clone()]);
        s.set_watched(&a, true);
        s.set_watched(&b, true);
        s.set_watched(&a, false);
        assert!(s.is_watched(&b) && !s.is_watched(&a));
        s.backup_dir = Some(std::env::temp_dir());
        assert_eq!(Settings::from_json(&s.to_json()), s);
    }

    #[test]
    fn last_file_was_the_watched_one() {
        let s = Settings::from_json(r#"{"recent": ["/x/a.rge", "/x/b.rge"]}"#);
        assert_eq!(s.watched, [PathBuf::from("/x/a.rge")]);
        assert!(
            Settings::from_json(r#"{"recent": ["/x/a.rge"], "watched": []}"#)
                .watched
                .is_empty()
        );
    }

    #[test]
    fn recent_list_is_bounded() {
        let mut s = Settings::default();
        let dir = std::env::temp_dir();
        for i in 0..20 {
            s.push_recent(&dir.join(format!("f{i}.rge")));
        }
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], dir.join("f19.rge"));
    }

    #[test]
    fn bad_json_gives_defaults() {
        assert_eq!(Settings::from_json("pas du json"), Settings::default());
        assert_eq!(Settings::from_json(r#"{"theme": 9}"#).theme, 0);
        assert_eq!(Settings::from_json(r#"{"language": "de"}"#).language, "fr");
    }

    #[test]
    fn extension_is_added_when_missing() {
        assert_eq!(
            with_rouage_extension(PathBuf::from("/x/garage")),
            PathBuf::from("/x/garage.rge")
        );
        assert_eq!(
            with_rouage_extension(PathBuf::from("/x/garage.RGE")),
            PathBuf::from("/x/garage.RGE")
        );
        assert_eq!(
            with_rouage_extension(PathBuf::from("/x/ancien.rouage")),
            PathBuf::from("/x/ancien.rouage")
        );
        assert_eq!(
            with_rouage_extension(PathBuf::from("/x/v1.2")),
            PathBuf::from("/x/v1.2.rge")
        );
    }
}
