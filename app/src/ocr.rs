//! Lecture automatique de la carte grise et des factures : téléchargement unique des modèles du moteur OCR dans le
//! dossier de configuration, puis reconnaissance sur cet ordinateur (le scan n'est envoyé nulle
//! part).

use std::path::PathBuf;
use std::time::Duration;

use cargo_packager_updater::reqwest;
use jiff::civil::Date;
use rouage_ocr::engine::{Engine, MODELS, Reading, models_ready, verify_bytes};
use rouage_ocr::invoice::{Invoice, parse_invoice};
use rouage_ocr::pdf;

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

/// Un fichier abîmé peut faire échouer un décodeur : l'erreur est rendue comme les autres.
fn guarded<T>(read: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read))
        .unwrap_or_else(|_| Err("document illisible".into()))
}

/// Lit la carte grise d'une image ou d'un PDF (à lancer hors du fil de l'interface).
pub fn read(bytes: &[u8]) -> Result<Reading, String> {
    guarded(|| {
        let dir = models_dir().ok_or("dossier de configuration introuvable")?;
        let engine = Engine::load(&dir).map_err(|e| e.to_string())?;
        engine.read_registration(bytes).map_err(|e| e.to_string())
    })
}

/// Lit une facture (à lancer hors du fil de l'interface) ; `None` si le document est une image et
/// que le moteur de reconnaissance n'est pas encore téléchargé.
pub fn read_invoice(
    bytes: &[u8],
    garages: &[String],
    today: Date,
) -> Result<Option<Invoice>, String> {
    guarded(|| {
        if pdf::is_pdf(bytes) {
            let text = pdf::text(bytes).map_err(|e| e.to_string())?;
            let found = parse_invoice(&text, garages, today);
            if !found.is_empty() {
                return Ok(Some(found));
            }
        }
        if !ready() {
            return Ok(None);
        }
        let dir = models_dir().ok_or("dossier de configuration introuvable")?;
        let engine = Engine::load(&dir).map_err(|e| e.to_string())?;
        engine
            .read_invoice(bytes, garages, today)
            .map(Some)
            .map_err(|e| e.to_string())
    })
}
