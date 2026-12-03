//! Mise à jour automatique : au lancement, Rouage lit `latest.json` sur la dernière release GitHub.
//! Si une version plus récente existe, un bandeau propose de l'installer. L'installateur NSIS
//! téléchargé est vérifié avec la clé publique `app/updater.pub` avant d'être lancé
//! (signature faite par la CI avec la clé privée, secret `CARGO_PACKAGER_SIGN_PRIVATE_KEY`).

use cargo_packager_updater::{
    Config, Update, WindowsConfig, WindowsUpdateInstallMode, semver::Version,
};

/// Manifeste publié par `.github/workflows/release.yml` sur chaque release.
const ENDPOINT: &str = "https://github.com/DRFRrobin/Rouage/releases/latest/download/latest.json";

/// Clé publique de signature (générée par `cargo packager signer generate`, voir README).
const PUBKEY: &str = include_str!("../updater.pub");

/// Valeur provisoire de `app/updater.pub` tant que la clé n'a pas été générée.
const PLACEHOLDER: &str = "A_REMPLACER";

/// Désactive la vérification (tests, réseau d'entreprise…) : `ROUAGE_NO_UPDATE=1`.
/// Elle est aussi coupée tant que la clé publique n'est pas installée.
pub fn enabled() -> bool {
    std::env::var_os("ROUAGE_NO_UPDATE").is_none() && !PUBKEY.starts_with(PLACEHOLDER)
}

fn config() -> Config {
    Config {
        endpoints: vec![ENDPOINT.parse().expect("URL de mise à jour valide")],
        pubkey: PUBKEY.trim().to_string(),
        windows: Some(WindowsConfig {
            // Petite fenêtre de progression, aucune question : Rouage se relance ensuite.
            install_mode: Some(WindowsUpdateInstallMode::Passive),
            ..Default::default()
        }),
    }
}

/// Cherche une version plus récente. Bloquant : à appeler hors du fil de l'interface.
pub fn check() -> Result<Option<Update>, cargo_packager_updater::Error> {
    let current: Version = env!("CARGO_PKG_VERSION")
        .parse()
        .expect("version Cargo valide");
    cargo_packager_updater::check_update(current, config())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_valid() {
        let c = config();
        assert_eq!(c.endpoints.len(), 1);
        assert!(!c.pubkey.is_empty());
    }
}
