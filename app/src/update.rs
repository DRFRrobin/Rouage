//! Mise à jour : au lancement, Rouage cherche une version plus récente sur les releases GitHub.
//!
//! - Mode signé : la clé publique est intégrée à la compilation (variable `ROUAGE_UPDATER_PUBKEY`,
//!   posée par `.github/workflows/release.yml` quand les secrets de signature existent). Rouage lit
//!   `latest.json`, télécharge l'installateur, vérifie sa signature et l'installe.
//! - Mode non signé (pas de clé) : Rouage lit `version.json` et propose d'ouvrir la page de
//!   téléchargement de la release. Aucun fichier n'est exécuté sans signature vérifiée.

use std::time::Duration;

use cargo_packager_updater::{
    Config, Update, WindowsConfig, WindowsUpdateInstallMode, reqwest, semver::Version,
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
        match cargo_packager_updater::check_update(current(), config) {
            Ok(Some(up)) => return Ok(Some(Available::Install(Box::new(up)))),
            Ok(None) => return Ok(None),
            // Release publiée sans signature : on se rabat sur le simple signalement.
            Err(e) => eprintln!("latest.json indisponible ({e}), essai de version.json"),
        }
    }
    check_manual()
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

    #[test]
    fn foreign_url_is_refused() {
        let json = r#"{"version":"9.0.0","url":"https://exemple.com/piege.exe"}"#;
        assert!(parse_version_json(json, &"0.1.1".parse().unwrap()).is_err());
    }
}
