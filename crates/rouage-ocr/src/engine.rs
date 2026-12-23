//! Reconnaissance avec `ocrs`. Les deux modèles (détection du texte, puis lecture des lignes)
//! pèsent 12 Mo : ils ne sont pas intégrés au programme mais téléchargés une fois, et vérifiés
//! par leur empreinte SHA-256 avant chaque chargement.

use std::io::Read;
use std::path::Path;

use image::RgbImage;
use ocrs::{ImageSource, OcrEngine, OcrEngineParams, TextItem};
use rten::Model;
use sha2::{Digest, Sha256};

use crate::invoice::{Invoice, parse_invoice};
use crate::preprocess::{prepare, rotate};
use crate::rows::{Piece, rows};
use crate::{OcrError, RegistrationFields, invoice, parse_registration, pdf};

/// Un fichier de modèle à télécharger.
#[derive(Debug, Clone, Copy)]
pub struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// Modèles publiés par le projet ocrs (licence MIT/Apache, entraînés sur des jeux de données
/// ouverts). L'empreinte fige la version : un fichier modifié est refusé.
pub const MODELS: [ModelFile; 2] = [
    ModelFile {
        name: "text-detection.onnx",
        url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx",
        sha256: "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
        size: 2_499_479,
    },
    ModelFile {
        name: "text-recognition.onnx",
        url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx",
        sha256: "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
        size: 9_713_177,
    },
];

/// Taille totale à télécharger.
pub fn download_size() -> u64 {
    MODELS.iter().map(|m| m.size).sum()
}

/// Les modèles sont-ils présents et intacts dans ce dossier ?
pub fn models_ready(dir: &Path) -> bool {
    MODELS
        .iter()
        .all(|m| verify_file(&dir.join(m.name), m.sha256))
}

/// Empreinte SHA-256 d'un fichier, comparée à celle attendue.
pub fn verify_file(path: &Path, sha256: &str) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hex(&hasher.finalize()) == sha256
}

pub fn verify_bytes(bytes: &[u8], sha256: &str) -> bool {
    hex(&Sha256::digest(bytes)) == sha256
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Résultat d'une lecture de carte grise.
#[derive(Debug, Clone)]
pub struct Reading {
    pub fields: RegistrationFields,
    /// Texte brut reconnu, ligne par ligne.
    pub text: String,
    /// Quarts de tour appliqués pour trouver le bon sens de l'image.
    pub turns: u8,
}

pub struct Engine {
    inner: OcrEngine,
}

impl Engine {
    /// Charge les modèles depuis `dir` après vérification de leur empreinte.
    pub fn load(dir: &Path) -> Result<Self, OcrError> {
        if !models_ready(dir) {
            return Err(OcrError::Unavailable("modèles absents ou abîmés".into()));
        }
        let load = |name: &str| {
            Model::load_file(dir.join(name)).map_err(|e| OcrError::Unavailable(e.to_string()))
        };
        let inner = OcrEngine::new(OcrEngineParams {
            detection_model: Some(load(MODELS[0].name)?),
            recognition_model: Some(load(MODELS[1].name)?),
            ..Default::default()
        })
        .map_err(|e| OcrError::Unavailable(e.to_string()))?;
        Ok(Self { inner })
    }

    /// Texte d'une image déjà préparée, une ligne par ligne reconnue.
    pub fn read_text(&self, img: &RgbImage) -> Result<String, OcrError> {
        let fail = |e: &dyn std::fmt::Display| OcrError::BadImage(e.to_string());
        let src = ImageSource::from_bytes(img.as_raw(), img.dimensions()).map_err(|e| fail(&e))?;
        let input = self.inner.prepare_input(src).map_err(|e| fail(&e))?;
        let words = self.inner.detect_words(&input).map_err(|e| fail(&e))?;
        let lines = self.inner.find_text_lines(&input, &words);
        let texts = self
            .inner
            .recognize_text(&input, &lines)
            .map_err(|e| fail(&e))?;
        Ok(texts
            .iter()
            .flatten()
            .map(ToString::to_string)
            .filter(|l| l.trim().chars().count() > 1)
            .collect::<Vec<_>>()
            .join("\n"))
    }

    /// Texte remis en rangées, colonnes séparées par une tabulation : pour un tableau.
    pub fn read_rows(&self, img: &RgbImage) -> Result<String, OcrError> {
        let fail = |e: &dyn std::fmt::Display| OcrError::BadImage(e.to_string());
        let src = ImageSource::from_bytes(img.as_raw(), img.dimensions()).map_err(|e| fail(&e))?;
        let input = self.inner.prepare_input(src).map_err(|e| fail(&e))?;
        let words = self.inner.detect_words(&input).map_err(|e| fail(&e))?;
        let lines = self.inner.find_text_lines(&input, &words);
        let texts = self
            .inner
            .recognize_text(&input, &lines)
            .map_err(|e| fail(&e))?;
        let mut pieces = Vec::new();
        let mut slopes = Vec::new();
        for line in texts.iter().flatten() {
            let first = pieces.len();
            for word in line.words() {
                let r = word.bounding_rect();
                pieces.push(Piece {
                    x0: r.left() as f32,
                    x1: r.right() as f32,
                    y: (r.top() + r.bottom()) as f32 / 2.0,
                    size: r.height() as f32,
                    text: word.to_string(),
                });
            }
            if let [a, .., b] = &pieces[first..]
                && b.x0 - a.x0 > 4.0 * a.size
            {
                slopes.push((b.y - a.y) / (b.x0 - a.x0));
            }
        }
        // Photo un peu de travers : les rangées sont remises à l'horizontale.
        slopes.sort_by(f32::total_cmp);
        if let Some(slope) = slopes.get(slopes.len() / 2) {
            for p in &mut pieces {
                p.y -= slope * p.x0;
            }
        }
        Ok(invoice::repair(&rows(pieces)))
    }

    /// Lit une facture en photo ou scannée ; les autres sens sont essayés si rien n'est reconnu.
    pub fn read_invoice(
        &self,
        bytes: &[u8],
        garages: &[String],
        today: jiff::civil::Date,
    ) -> Result<Invoice, OcrError> {
        let img = page(bytes)?;
        for turns in [0u8, 1, 3, 2] {
            let found = parse_invoice(&self.read_rows(&rotate(&img, turns))?, garages, today);
            if !found.is_empty() {
                return Ok(found);
            }
        }
        Ok(Invoice::default())
    }

    /// Lit une carte grise (photo ou scan). Si l'image semble couchée ou à l'envers (peu de
    /// rubriques trouvées), les autres sens sont essayés et le meilleur est gardé.
    pub fn read_registration(&self, bytes: &[u8]) -> Result<Reading, OcrError> {
        let img = page(bytes)?;
        let mut best: Option<(usize, Reading)> = None;
        for turns in [0u8, 1, 3, 2] {
            let text = self.read_text(&rotate(&img, turns))?;
            let fields = parse_registration(&text);
            let score = score(&fields);
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((
                    score,
                    Reading {
                        fields,
                        text,
                        turns,
                    },
                ));
            }
            if score >= GOOD_ENOUGH {
                break;
            }
        }
        Ok(best.map(|(_, r)| r).expect("au moins un essai"))
    }
}

/// Image à lire : la photo préparée, ou la première page d'un PDF scanné.
fn page(bytes: &[u8]) -> Result<RgbImage, OcrError> {
    if pdf::is_pdf(bytes) {
        pdf::first_page(bytes, PAGE_SIDE)
    } else {
        prepare(bytes)
    }
}

/// Plus grand côté d'une page de PDF scanné, en pixels.
const PAGE_SIDE: u16 = 2200;

/// Nombre de rubriques à partir duquel le sens de l'image est jugé bon.
const GOOD_ENOUGH: usize = 6;

/// Rubriques trouvées, celles au format vérifié comptant double.
fn score(fields: &RegistrationFields) -> usize {
    fields
        .values()
        .map(|f| if f.confidence >= 0.9 { 2 } else { 1 })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        assert!(verify_bytes(
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        ));
        assert!(!verify_bytes(
            b"abd",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        ));
        assert_eq!(download_size(), 12_212_656);
        assert!(!models_ready(Path::new("/dossier/inexistant")));
    }
}
