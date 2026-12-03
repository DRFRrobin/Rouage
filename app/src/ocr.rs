//! Lecture automatique de la carte grise : téléchargement unique des modèles du moteur OCR dans le
//! dossier de configuration, puis reconnaissance sur cet ordinateur (le scan n'est envoyé nulle
//! part).

use std::path::PathBuf;
use std::time::Duration;

use cargo_packager_updater::reqwest;
use rouage_ocr::engine::{Engine, MODELS, Reading, models_ready, verify_bytes};

fn models_dir() -> Option<PathBuf> {
    crate::settings::config_dir().map(|d| d.join("ocr"))
}

/// Les modèles sont-ils déjà là (et intacts) ?
pub fn ready() -> bool {
    models_dir().is_some_and(|d| models_ready(&d))
}

/// Télécharge les modèles manquants ; chacun est vérifié avant d'être gardé.
pub fn download() -> Result<(), String> {
    let dir = models_dir().ok_or("dossier de configuration introuvable")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .user_agent(concat!("Rouage/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    for m in MODELS {
        let path = dir.join(m.name);
        if rouage_ocr::engine::verify_file(&path, m.sha256) {
            continue;
        }
        let bytes = client
            .get(m.url)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .and_then(reqwest::blocking::Response::bytes)
            .map_err(|e| e.to_string())?;
        if !verify_bytes(&bytes, m.sha256) {
            return Err(format!("{} : empreinte inattendue", m.name));
        }
        let tmp = path.with_extension("part");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Lit la carte grise d'une image (à lancer hors du fil de l'interface).
pub fn read(bytes: &[u8]) -> Result<Reading, String> {
    let dir = models_dir().ok_or("dossier de configuration introuvable")?;
    let engine = Engine::load(&dir).map_err(|e| e.to_string())?;
    engine.read_registration(bytes).map_err(|e| e.to_string())
}
