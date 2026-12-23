//! Mise à jour : au lancement, Rouage cherche une version plus récente sur les releases GitHub.
//!
//! - Mode signé : la clé publique est intégrée à la compilation (variable `ROUAGE_UPDATER_PUBKEY`,
//!   posée par `.github/workflows/release.yml` quand les secrets de signature existent). Rouage lit
//!   `latest.json`, télécharge l'installateur, vérifie sa signature et l'installe.
//! - Mode non signé (pas de clé) : Rouage lit `version.json` et propose d'ouvrir la page de
//!   téléchargement de la release. Aucun fichier n'est exécuté sans signature vérifiée.
//!
//! Sous Windows, la mise à jour doit remplacer l'exécutable qui tourne, pas en installer un second
//! ailleurs : l'installateur téléchargé dépend donc de la façon dont Rouage a été installé (voir
//! [`Installation`]). Un Setup.exe (NSIS, par utilisateur, `%LOCALAPPDATA%\Rouage`) lancé sur une
//! installation MSI (`C:\Program Files\Rouage`) en mode passif ne désinstalle pas le MSI : on se
//! retrouvait avec deux copies, et les raccourcis relançaient l'ancienne à chaque démarrage.

use std::path::{Path, PathBuf};
use std::time::Duration;

use cargo_packager_updater::{
    Config, Update, UpdaterBuilder, WindowsConfig, WindowsUpdateInstallMode, reqwest,
    semver::Version,
};

const RELEASES: &str = "https://github.com/DRFRrobin/Rouage/releases/latest/download";

/// Clé publique de signature, intégrée à la compilation (absente en développement).
const PUBKEY: Option<&str> = option_env!("ROUAGE_UPDATER_PUBKEY");

/// Une nouvelle version trouvée.
pub enum Available {
    /// Installable directement (signature vérifiée avant de lancer l'installateur).
    Install(Box<Update>),
    /// Seulement signalée : on ouvre la page de la release.
    Download { version: String, url: String },
}

impl Available {
    pub fn version(&self) -> &str {
        match self {
            Self::Install(u) => &u.version,
            Self::Download { version, .. } => version,
        }
    }
}

/// Désactive la vérification (tests, réseau d'entreprise…) : `ROUAGE_NO_UPDATE=1`.
pub fn enabled() -> bool {
    std::env::var_os("ROUAGE_NO_UPDATE").is_none()
}

fn current() -> Version {
    env!("CARGO_PKG_VERSION")
        .parse()
        .expect("version Cargo valide")
}

fn pubkey() -> Option<&'static str> {
    PUBKEY.map(str::trim).filter(|k| !k.is_empty())
}

/// Cherche une version plus récente. Bloquant : à appeler hors du fil de l'interface.
pub fn check() -> Result<Option<Available>, String> {
    if let Some(key) = pubkey() {
        // Sous Windows, la clé de `latest.json` dépend de l'installation qui tourne. Version
        // portable : aucun installateur ne la remplacerait, on signale seulement la version.
        #[cfg(windows)]
        let Some(target) = manifest_key(Installation::current()) else {
            return check_manual();
        };
        let config = Config {
            endpoints: vec![
                format!("{RELEASES}/latest.json")
                    .parse()
                    .expect("URL valide"),
            ],
            pubkey: key.to_string(),
            windows: Some(WindowsConfig {
                // Petite fenêtre de progression, aucune question : Rouage se relance ensuite.
                install_mode: Some(WindowsUpdateInstallMode::Passive),
                ..Default::default()
            }),
        };
        let builder = UpdaterBuilder::new(current(), config);
        #[cfg(windows)]
        let builder = builder.target(target);
        match builder.build().and_then(|u| u.check()) {
            Ok(Some(up)) => return Ok(Some(Available::Install(Box::new(up)))),
            Ok(None) => return Ok(None),
            // Release publiée sans signature : on se rabat sur le simple signalement.
            Err(e) => crate::journal::note(&format!(
                "latest.json indisponible ({e}), essai de version.json"
            )),
        }
    }
    check_manual()
}

/// Façon dont l'exécutable qui tourne a été installé.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Installation {
    /// Setup.exe (NSIS, par utilisateur) : `uninstall.exe` est à côté de `rouage.exe`.
    Nsis,
    /// MSI (WiX, pour toute la machine) : dossier choisi à l'installation, `Program Files` par défaut.
    Msi,
    /// `rouage.exe` lancé tel quel, hors de toute installation.
    Portable,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Installation {
    /// Classe le dossier de l'exécutable. `msi_dirs` : dossiers où le MSI a pu installer Rouage.
    fn classify(exe_dir: &Path, has_uninstaller: bool, msi_dirs: &[PathBuf]) -> Self {
        if has_uninstaller {
            return Self::Nsis;
        }
        let exe_dir = normalize(exe_dir);
        if msi_dirs.iter().any(|d| normalize(d) == exe_dir) {
            Self::Msi
        } else {
            Self::Portable
        }
    }

    #[cfg(windows)]
    fn current() -> Self {
        let Some(exe_dir) = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf))
        else {
            return Self::Portable;
        };
        let mut msi_dirs: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|d| PathBuf::from(d).join("Rouage"))
            .collect();
        // Le MSI note son dossier d'installation (packager : main.wxs, composant RegistryEntries).
        if let Ok(dir) = windows_registry::CURRENT_USER
            .open(r"Software\Rouage\Rouage")
            .and_then(|k| k.get_string("InstallDir"))
        {
            msi_dirs.push(PathBuf::from(dir));
        }
        Self::classify(&exe_dir, exe_dir.join("uninstall.exe").is_file(), &msi_dirs)
    }
}

/// Chemin comparable sous Windows : sans préfixe `\\?\`, sans séparateur final, en minuscules.
#[cfg_attr(not(windows), allow(dead_code))]
fn normalize(path: &Path) -> String {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Entrée de `latest.json` (écrit par `.github/workflows/release.yml`) qui remplace cette
/// installation sur place, ou `None` si aucune ne le peut.
#[cfg_attr(not(windows), allow(dead_code))]
fn manifest_key(installation: Installation) -> Option<&'static str> {
    match installation {
        Installation::Nsis => Some("windows-x86_64"),
        Installation::Msi => Some("windows-x86_64-msi"),
        Installation::Portable => None,
    }
}

fn check_manual() -> Result<Option<Available>, String> {
    let body = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("Rouage/", env!("CARGO_PKG_VERSION")))
        .build()
        .and_then(|c| c.get(format!("{RELEASES}/version.json")).send())
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .map_err(|e| e.to_string())?;
    parse_version_json(&body, &current())
}

/// Lit `version.json` (`{"version": "0.1.2", "url": "https://…"}`) et garde seulement une version
/// plus récente que `current`.
fn parse_version_json(body: &str, current: &Version) -> Result<Option<Available>, String> {
    let json: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let version = json["version"]
        .as_str()
        .ok_or("version.json sans champ version")?;
    let url = json["url"].as_str().ok_or("version.json sans champ url")?;
    let remote: Version = version
        .trim_start_matches('v')
        .parse()
        .map_err(|e: cargo_packager_updater::semver::Error| e.to_string())?;
    if !url.starts_with("https://github.com/DRFRrobin/Rouage/") {
        return Err(format!("adresse de téléchargement inattendue : {url}"));
    }
    Ok((remote > *current).then(|| Available::Download {
        version: remote.to_string(),
        url: url.to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str =
        r#"{"version":"0.1.5","url":"https://github.com/DRFRrobin/Rouage/releases/tag/v0.1.5"}"#;

    #[test]
    fn newer_version_is_offered() {
        let found = parse_version_json(JSON, &"0.1.1".parse().unwrap()).unwrap();
        assert_eq!(found.map(|a| a.version().to_string()), Some("0.1.5".into()));
    }

    #[test]
    fn same_or_older_version_is_ignored() {
        assert!(
            parse_version_json(JSON, &"0.1.5".parse().unwrap())
                .unwrap()
                .is_none()
        );
        assert!(
            parse_version_json(JSON, &"0.2.0".parse().unwrap())
                .unwrap()
                .is_none()
        );
    }

    fn dirs(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn setup_exe_installation_updates_with_setup_exe() {
        let kind = Installation::classify(
            Path::new(r"C:\Users\Utilisateur\AppData\Local\Rouage"),
            true,
            &dirs(&[r"C:\Program Files\Rouage"]),
        );
        assert_eq!(kind, Installation::Nsis);
        assert_eq!(manifest_key(kind), Some("windows-x86_64"));
    }

    #[test]
    fn msi_installation_updates_with_msi() {
        // Le registre garde « [INSTALLDIR] » avec un séparateur final ; la casse peut différer.
        let kind = Installation::classify(
            Path::new(r"C:\Program Files\Rouage"),
            false,
            &dirs(&[r"c:\program files\rouage\"]),
        );
        assert_eq!(kind, Installation::Msi);
        assert_eq!(manifest_key(kind), Some("windows-x86_64-msi"));
        let custom = Installation::classify(
            Path::new(r"\\?\D:\Logiciels\Rouage"),
            false,
            &dirs(&[r"C:\Program Files\Rouage", r"D:\Logiciels\Rouage\"]),
        );
        assert_eq!(custom, Installation::Msi);
    }

    #[test]
    fn portable_copy_is_never_replaced_by_an_installer() {
        let kind = Installation::classify(
            Path::new(r"C:\Users\Utilisateur\Downloads"),
            false,
            &dirs(&[r"C:\Program Files\Rouage"]),
        );
        assert_eq!(kind, Installation::Portable);
        assert_eq!(manifest_key(kind), None);
    }

    #[test]
    fn foreign_url_is_refused() {
        let json = r#"{"version":"9.0.0","url":"https://exemple.com/piege.exe"}"#;
        assert!(parse_version_json(json, &"0.1.1".parse().unwrap()).is_err());
    }
}
