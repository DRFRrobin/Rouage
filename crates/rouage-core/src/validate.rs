//! Validation des identifiants lus par OCR ou saisis à la main.

/// Normalise une immatriculation : majuscules, sans espaces, tirets standard.
pub fn normalize_plate(raw: &str) -> String {
    let compact: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if is_siv_compact(&compact) {
        format!("{}-{}-{}", &compact[..2], &compact[2..5], &compact[5..])
    } else {
        compact
    }
}

/// Format SIV français (depuis 2009) : AA-123-AA.
pub fn is_siv_plate(plate: &str) -> bool {
    let compact: String = plate.chars().filter(|c| *c != '-' && *c != ' ').collect();
    is_siv_compact(&compact)
}

fn is_siv_compact(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2..5].iter().all(u8::is_ascii_digit)
        && b[5..].iter().all(u8::is_ascii_uppercase)
}

/// Vérifie un VIN : 17 caractères, sans I, O ni Q.
/// La clé de contrôle (9e caractère) n'est obligatoire qu'en Amérique du Nord,
/// elle n'est donc pas vérifiée ici.
pub fn is_valid_vin(vin: &str) -> bool {
    vin.len() == 17
        && vin.bytes().all(|c| {
            (c.is_ascii_uppercase() || c.is_ascii_digit()) && !matches!(c, b'I' | b'O' | b'Q')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plates() {
        assert_eq!(normalize_plate("ab 123 cd"), "AB-123-CD");
        assert!(is_siv_plate("AB-123-CD"));
        assert!(!is_siv_plate("1234 AB 75"));
    }

    #[test]
    fn vins() {
        assert!(is_valid_vin("VF1RFB00X61234567"));
        assert!(!is_valid_vin("VF1RFB00X6123456"));
        assert!(!is_valid_vin("VF1RFB00O61234567"));
    }
}
