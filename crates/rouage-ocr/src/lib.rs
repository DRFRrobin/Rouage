//! Lecture de la carte grise (certificat d'immatriculation).
//!
//! Le moteur OCR est derrière le trait [`OcrEngine`] (Tesseract `fra` prévu en premier).
//! [`parse_registration`] transforme le texte reconnu en champs, en se servant des
//! codes de rubrique (A, B, C.1, D.1, E…) comme ancres.

use std::collections::BTreeMap;

use rouage_core::validate::{is_valid_vin, normalize_plate};

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("moteur OCR indisponible : {0}")]
    Unavailable(String),
    #[error("image illisible : {0}")]
    BadImage(String),
}

/// Un moteur OCR : image (octets PNG/JPEG) vers texte brut, ligne par ligne.
pub trait OcrEngine {
    fn name(&self) -> &str;
    fn recognize(&self, image: &[u8], lang: &str) -> Result<String, OcrError>;
}

/// Valeur proposée pour une rubrique, avec un indice de confiance 0..=1.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub value: String,
    pub confidence: f32,
}

/// Rubriques reconnues, indexées par leur code officiel (« A », « D.1 », « P.6 »…).
pub type RegistrationFields = BTreeMap<&'static str, Field>;

/// Codes de rubrique recherchés, du plus long au plus court pour éviter
/// que « D.2 » ne capture « D.2.1 ».
const CODES: &[&str] = &[
    "C.4.a", "D.2.1", "C.1", "C.4", "D.1", "D.2", "D.3", "F.1", "F.2", "F.3", "G.1", "J.1", "J.2",
    "J.3", "P.1", "P.2", "P.3", "P.6", "S.1", "S.2", "U.1", "U.2", "V.7", "V.9", "X.1", "Y.1",
    "Y.2", "Y.3", "Y.4", "Y.5", "Y.6", "A", "B", "E", "G", "H", "I", "J", "K", "Q", "Z",
];

/// Extrait les rubriques d'un texte OCR. Chaque ligne de la forme
/// `<code>[.)] valeur` est retenue ; les valeurs connues sont validées.
pub fn parse_registration(text: &str) -> RegistrationFields {
    let mut out = RegistrationFields::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((code, rest)) = CODES
            .iter()
            .find_map(|c| strip_code(line, c).map(|r| (*c, r)))
        else {
            continue;
        };
        let value = rest.trim();
        if value.is_empty() || out.contains_key(code) {
            continue;
        }
        out.insert(code, check(code, value));
    }
    out
}

fn strip_code<'a>(line: &'a str, code: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(code)?;
    // Le code doit être suivi d'un séparateur, pas d'un autre caractère de code.
    let rest = rest.strip_prefix(['.', ')', ':']).unwrap_or(rest);
    rest.starts_with(char::is_whitespace).then_some(rest)
}

fn check(code: &str, value: &str) -> Field {
    match code {
        "A" => {
            let plate = normalize_plate(value);
            let ok = rouage_core::validate::is_siv_plate(&plate);
            Field {
                value: plate,
                confidence: if ok { 0.95 } else { 0.4 },
            }
        }
        "E" => {
            let vin: String = value
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_uppercase();
            let ok = is_valid_vin(&vin);
            Field {
                value: vin,
                confidence: if ok { 0.95 } else { 0.4 },
            }
        }
        "B" | "I" | "X.1" => {
            let ok = parse_fr_date(value).is_some();
            Field {
                value: value.to_string(),
                confidence: if ok { 0.9 } else { 0.4 },
            }
        }
        _ => Field {
            value: value.to_string(),
            confidence: 0.7,
        },
    }
}

/// Date au format français JJ/MM/AAAA.
pub fn parse_fr_date(s: &str) -> Option<jiff::civil::Date> {
    jiff::civil::Date::strptime("%d/%m/%Y", s.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
A. AB-123-CD
B. 15/03/2019
C.1 DUPONT JEAN
D.1 RENAULT
D.2 RFBXXX
D.2.1 M10RENVP000A123
D.3 CLIO
E. VF1RFB00X61234567
J.1 VP
P.3 GO
P.6 5
X.1 15/03/2027
";

    #[test]
    fn reads_main_fields() {
        let f = parse_registration(SAMPLE);
        assert_eq!(f["A"].value, "AB-123-CD");
        assert_eq!(f["D.1"].value, "RENAULT");
        assert_eq!(f["D.2"].value, "RFBXXX");
        assert_eq!(f["D.2.1"].value, "M10RENVP000A123");
        assert_eq!(f["E"].value, "VF1RFB00X61234567");
        assert_eq!(f["P.6"].value, "5");
        assert!(f["X.1"].confidence > 0.8);
    }

    #[test]
    fn bad_vin_gets_low_confidence() {
        let f = parse_registration("E. VF1RFB00O6123");
        assert!(f["E"].confidence < 0.5);
    }
}
