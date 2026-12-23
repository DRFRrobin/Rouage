//! Lecture de la carte grise (certificat d'immatriculation) et des factures.
//!
//! - [`preprocess`] prépare la photo ou le scan : orientation EXIF, réduction, contraste.
//! - [`engine`] fait la reconnaissance avec `ocrs`, moteur OCR écrit en Rust qui tourne hors ligne
//!   (aucune donnée ne quitte l'ordinateur). Ses deux modèles sont téléchargés une fois.
//! - [`parse_registration`] transforme le texte reconnu en rubriques, en se servant des codes
//!   officiels (A, B, C.1, D.1, E…) comme ancres et en corrigeant les confusions courantes de
//!   l'OCR (O/0, I/1, S/5…) quand le format de la rubrique le permet.
//! - [`pdf`] lit le texte d'un PDF, sans reconnaissance, ou en fait une image s'il est scanné.
//! - [`invoice`] trouve dans une facture la date, le compteur, le total, le garage et les travaux.

pub mod engine;
pub mod invoice;
pub mod pdf;
pub mod preprocess;
mod rows;

use std::collections::BTreeMap;

use rouage_core::Energy;
use rouage_core::registration::{
    FIELDS, FieldKind, clean, energy_from_code, field, is_valid, kind_from_genre,
};

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("moteur OCR indisponible : {0}")]
    Unavailable(String),
    #[error("image illisible : {0}")]
    BadImage(String),
}

/// Valeur proposée pour une rubrique, avec un indice de confiance 0..=1.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub value: String,
    pub confidence: f32,
}

/// Rubriques reconnues, indexées par leur code officiel (« A », « D.1 », « P.6 »…).
pub type RegistrationFields = BTreeMap<&'static str, Field>;

/// Valeur au format attendu, lue sans correction.
const SURE: f32 = 0.95;
/// Valeur au format attendu après correction de confusions de caractères : à faire vérifier.
const FIXED: f32 = 0.75;
/// Texte libre, sans format à contrôler.
const TEXT: f32 = 0.85;
/// Valeur au format inattendu.
const DOUBTFUL: f32 = 0.4;

/// Extrait les rubriques d'un texte OCR (une ligne par ligne reconnue).
///
/// Une ligne peut porter plusieurs rubriques (« A AB-123-CD B 15/03/2019 ») ; un code seul sur sa
/// ligne prend la ligne suivante pour valeur.
pub fn parse_registration(text: &str) -> RegistrationFields {
    let mut out = RegistrationFields::new();
    let owned: Vec<Vec<String>> = text
        .lines()
        .map(split_tokens)
        .filter(|t| !t.is_empty())
        .collect();
    let lines: Vec<Vec<&str>> = owned
        .iter()
        .map(|l| l.iter().map(String::as_str).collect())
        .collect();
    // Dates seules sur leur ligne, dont le code (B, I ou X.1) n'a pas été lu.
    let mut orphan_dates: Vec<String> = Vec::new();
    // VIN seul sur sa ligne, pour le cas où la ligne « E » n'a donné qu'un texte illisible.
    let mut orphan_vin: Option<String> = None;
    let mut i = 0;
    while i < lines.len() {
        let tokens = &lines[i];
        // Découpe la ligne en (code, valeur) successifs.
        let mut pending: Option<(&'static str, Vec<&str>)> = None;
        let mut found: Vec<(&'static str, Vec<&str>)> = Vec::new();
        let mut j = 0;
        while j < tokens.len() {
            let (code, used) = match code_at(tokens, j) {
                Some(c) => c,
                None => {
                    if let Some((_, v)) = pending.as_mut() {
                        v.push(tokens[j]);
                    }
                    j += 1;
                    continue;
                }
            };
            // Hors début de ligne, un code d'une lettre n'est retenu que si la suite a la forme
            // attendue (sinon « CLASSE E » couperait la valeur).
            let accept = j == 0 || code.contains('.') || value_fits(code, &tokens[j + used..]);
            if accept {
                if let Some(p) = pending.take() {
                    found.push(p);
                }
                pending = Some((code, Vec::new()));
                j += used;
            } else {
                if let Some((_, v)) = pending.as_mut() {
                    v.push(tokens[j]);
                }
                j += 1;
            }
        }
        if let Some(p) = pending.take() {
            found.push(p);
        }
        if found.is_empty() && tokens.len() == 1 {
            if let Some(d) = fix_date(tokens[0]) {
                orphan_dates.push(d);
            } else if let Some(v) = fix_vin(tokens[0]) {
                orphan_vin.get_or_insert(v);
            }
        }
        // Code seul en fin de ligne : la valeur est sur la ligne suivante, si elle n'a pas de code.
        if let Some((code, v)) = found.last_mut()
            && v.is_empty()
            && let Some(next) = lines.get(i + 1)
            && code_at(next, 0).is_none()
        {
            v.extend(next.iter().copied());
            let _ = code;
            i += 1;
        }
        for (code, value) in found {
            if value.is_empty() || out.contains_key(code) {
                continue;
            }
            out.insert(code, check(code, &value.join(" ")));
        }
        i += 1;
    }
    if let Some(vin) = orphan_vin
        && out.get("E").is_none_or(|f| f.confidence <= DOUBTFUL)
    {
        out.insert(
            "E",
            Field {
                value: vin,
                confidence: FIXED,
            },
        );
    }
    // Une seule date orpheline et une seule rubrique de date manquante : elle lui revient, à
    // vérifier.
    let missing: Vec<&'static str> = ["B", "I", "X.1"]
        .into_iter()
        .filter(|c| !out.contains_key(c))
        .collect();
    if let ([date], [code]) = (orphan_dates.as_slice(), missing.as_slice()) {
        out.insert(
            code,
            Field {
                value: date.clone(),
                confidence: FIXED,
            },
        );
    }
    out
}

/// Jetons d'une ligne ; un code collé à sa valeur (« S.15 », « P.6:7 ») est séparé.
fn split_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tok in line.split_whitespace() {
        let tok = tok.trim_matches(['"', '\'', ';', '«', '»']);
        if tok.is_empty() {
            continue;
        }
        // « X:1:17/04/2025 » : deux-points pris pour le point du code.
        let colon_fixed;
        let tok =
            if tok.len() > 3 && tok.as_bytes()[1] == b':' && tok.as_bytes()[2].is_ascii_digit() {
                colon_fixed = format!("{}.{}", &tok[..1], &tok[2..]);
                colon_fixed.as_str()
            } else {
                tok
            };
        // Date collée à la valeur précédente : « LE-504-XBB27/09/2010 ».
        if let Some(p) = embedded_date(tok)
            && p >= 2
        {
            let code = match tok[..p].chars().last() {
                Some('B' | '3' | '8') => Some("B"),
                Some('I' | '1' | 'l' | '|') => Some("I"),
                _ => None,
            };
            if let Some(code) = code {
                let before = &tok[..p - 1];
                out.extend(split_tokens(before));
                out.push(code.to_string());
                out.push(tok[p..].trim_end_matches([':', '.', ',']).to_string());
                continue;
            }
        }
        let bare = tok.trim_end_matches([':', ')', '.', ',']);
        if normalize_code(bare).is_some() {
            out.push(tok.to_string());
            continue;
        }
        // « 119/02/2023 » : le code I (ou B) collé à sa date.
        if tok.chars().count() == 11
            && let Some(first) = tok.chars().next()
            && fix_date(&tok[first.len_utf8()..]).is_some()
        {
            let code = match first {
                '1' | 'l' | '|' | '!' | 'I' => Some("I"),
                '3' | '8' | 'B' => Some("B"),
                _ => None,
            };
            if let Some(code) = code {
                out.push(code.to_string());
                out.push(tok[first.len_utf8()..].to_string());
                continue;
            }
        }
        let split = FIELDS
            .iter()
            .filter(|f| f.code.contains('.'))
            .map(|f| f.code)
            .filter(|c| tok.starts_with(c) && tok.len() > c.len())
            .max_by_key(|c| c.len());
        match split {
            Some(code) => {
                out.push(code.to_string());
                let rest = tok[code.len()..].trim_start_matches([':', '.', ')', '-']);
                if !rest.is_empty() {
                    out.push(rest.to_string());
                }
            }
            None => out.push(tok.to_string()),
        }
    }
    out
}

/// Position d'une date JJ/MM/AAAA à l'intérieur d'un jeton.
fn embedded_date(tok: &str) -> Option<usize> {
    let b = tok.as_bytes();
    (0..b.len().saturating_sub(9)).find(|&i| {
        let w = &b[i..i + 10];
        w[2] == b'/'
            && w[5] == b'/'
            && [0, 1, 3, 4, 6, 7, 8, 9]
                .iter()
                .all(|&k| w[k].is_ascii_digit())
    })
}

/// Code de rubrique commençant au jeton `j` : le code et le nombre de jetons qu'il occupe.
fn code_at(tokens: &[&str], j: usize) -> Option<(&'static str, usize)> {
    let t = tokens[j].trim_end_matches([':', ')', '.', ',']);
    if let Some(c) = normalize_code(t) {
        return Some((c, 1));
    }
    // B et I, codes d'une lettre suivis d'une date, sont souvent lus « 3 », « 8 » ou « 1 », « l ».
    if t.chars().count() == 1
        && let Some(next) = tokens.get(j + 1)
        && fix_date(next).is_some()
    {
        match t {
            "3" | "8" | "b" => return Some(("B", 1)),
            "1" | "l" | "|" | "!" | "i" => return Some(("I", 1)),
            _ => {}
        }
    }
    // « D . 1 », « C. 1 »
    if j + 1 < tokens.len() {
        let joined = format!("{}{}", t, tokens[j + 1]);
        let joined = joined.trim_end_matches([':', ')', ',']);
        if t.len() <= 2
            && let Some(c) = normalize_code(joined)
            && c.contains('.')
        {
            return Some((c, 2));
        }
    }
    None
}

/// Reconnaît un code, y compris sous les formes abîmées par l'OCR (« D1 », « 0.1 », « X,1 »).
fn normalize_code(raw: &str) -> Option<&'static str> {
    if raw.is_empty() || raw.len() > 6 {
        return None;
    }
    let mut s: String = raw.replace(',', ".");
    // Lettre initiale confondue avec un chiffre.
    let first = s.chars().next()?;
    let fixed_first = match first {
        '0' => 'D',
        '1' => 'J',
        '5' => 'S',
        '8' => 'B',
        c => c.to_ascii_uppercase(),
    };
    if first != fixed_first {
        // Un chiffre seul (« 1 », « 5 ») est une valeur, pas un code.
        if s.len() < 3 {
            return None;
        }
        s.replace_range(..first.len_utf8(), &fixed_first.to_string());
    }
    // « D1 » → « D.1 », « D21 » → « D.2.1 », « C4a » → « C.4.a ».
    let compact: String = s.chars().filter(|c| *c != '.').collect();
    let mut dotted = String::new();
    for (k, c) in compact.chars().enumerate() {
        if k > 0 {
            dotted.push('.');
        }
        dotted.push(if k == 0 { c.to_ascii_uppercase() } else { c });
    }
    let dotted = dotted
        .replace(".l", ".1")
        .replace(".I", ".1")
        .replace(".A", ".a");
    FIELDS.iter().map(|f| f.code).find(|c| *c == dotted)
}

/// La suite de la ligne ressemble-t-elle à une valeur de cette rubrique ?
fn value_fits(code: &str, rest: &[&str]) -> bool {
    let Some(def) = field(code) else { return false };
    let Some(first) = rest.first() else {
        return false;
    };
    match def.kind {
        FieldKind::Date => fix_date(first).is_some(),
        FieldKind::Plate => fix_plate(&rest.iter().take(3).copied().collect::<String>()).is_some(),
        FieldKind::Vin => first.len() >= 15,
        FieldKind::Int => first.chars().all(|c| c.is_ascii_digit()),
        FieldKind::Text => false,
    }
}

fn check(code: &'static str, raw: &str) -> Field {
    let kind = field(code).map_or(FieldKind::Text, |d| d.kind);
    let direct = clean(kind, raw);
    if kind == FieldKind::Text {
        let letters = direct.chars().filter(|c| c.is_alphanumeric()).count();
        // Un code mêlant lettres et chiffres (CNIT, réception) peut confondre O et 0, I et 1.
        let ambiguous = direct.split_whitespace().any(|w| {
            w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| matches!(c, 'O' | 'I' | 'l'))
        });
        // Genre (J.1) et énergie (P.3) sont des codes d'une liste connue.
        let known = match code {
            "J.1" => kind_from_genre(&direct).is_some(),
            "P.3" => energy_from_code(&direct).is_some_and(|e| e != Energy::Other),
            _ => true,
        };
        let ok = letters * 2 >= direct.chars().count() && !ambiguous && known;
        return Field {
            value: direct,
            confidence: if ok { TEXT } else { DOUBTFUL },
        };
    }
    if is_valid(kind, &direct) {
        return Field {
            value: direct,
            confidence: SURE,
        };
    }
    let fixed = match kind {
        FieldKind::Plate => fix_plate(raw),
        FieldKind::Vin => fix_vin(raw),
        FieldKind::Date => fix_date(raw),
        FieldKind::Int => fix_int(raw),
        FieldKind::Text => None,
    };
    match fixed {
        Some(v) => Field {
            value: v,
            confidence: FIXED,
        },
        None => Field {
            value: direct,
            confidence: DOUBTFUL,
        },
    }
}

fn to_digit(c: char) -> char {
    match c {
        'O' | 'o' | 'Q' | 'D' => '0',
        'I' | 'l' | 'i' | '|' | '!' => '1',
        'Z' | 'z' => '2',
        'S' | 's' => '5',
        'B' => '8',
        'G' => '6',
        'T' => '7',
        c => c,
    }
}

fn to_letter(c: char) -> char {
    match c {
        '0' => 'O',
        '1' => 'I',
        '2' => 'Z',
        '5' => 'S',
        '8' => 'B',
        '6' => 'G',
        '7' => 'T',
        c => c.to_ascii_uppercase(),
    }
}

/// Immatriculation SIV (AA-123-AA) après correction des confusions lettre/chiffre.
fn fix_plate(raw: &str) -> Option<String> {
    let c: Vec<char> = raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if c.len() != 7 {
        return None;
    }
    let s: String = c
        .iter()
        .enumerate()
        .map(|(i, &ch)| {
            if (2..5).contains(&i) {
                to_digit(ch)
            } else {
                to_letter(ch)
            }
        })
        .collect();
    let plate = format!("{}-{}-{}", &s[..2], &s[2..5], &s[5..]);
    is_valid(FieldKind::Plate, &plate).then_some(plate)
}

/// VIN : jamais de I, O ni Q, qui sont donc des 1 et des 0 mal lus.
fn fix_vin(raw: &str) -> Option<String> {
    let s: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_uppercase() {
            'O' | 'Q' => '0',
            'I' => '1',
            c => c,
        })
        .collect();
    is_valid(FieldKind::Vin, &s).then_some(s)
}

fn fix_date(raw: &str) -> Option<String> {
    let s: String = raw
        .chars()
        .map(|c| match c {
            '.' | '-' | ',' | '\\' | '|' => '/',
            c if c.is_ascii_digit() || c == '/' => c,
            c => to_digit(c),
        })
        .filter(|c| c.is_ascii_digit() || *c == '/')
        .collect();
    // « 15032019 » sans séparateurs
    let s = if s.len() == 8 && !s.contains('/') {
        format!("{}/{}/{}", &s[..2], &s[2..4], &s[4..])
    } else {
        s
    };
    let v = clean(FieldKind::Date, &s);
    is_valid(FieldKind::Date, &v).then_some(v)
}

fn fix_int(raw: &str) -> Option<String> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(to_digit)
        .collect();
    is_valid(FieldKind::Int, &s).then_some(s)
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
        assert_eq!(f["B"].value, "15/03/2019");
        assert_eq!(f["D.1"].value, "RENAULT");
        assert_eq!(f["D.2"].value, "RFBXXX");
        assert_eq!(f["D.2.1"].value, "M10RENVP000A123");
        assert_eq!(f["E"].value, "VF1RFB00X61234567");
        assert_eq!(f["P.6"].value, "5");
        assert!(f["X.1"].confidence > 0.9);
    }

    #[test]
    fn several_fields_on_one_line() {
        let f = parse_registration(
            "A AB-123-CD B 15/03/2019\nD.1 RENAULT D.3 CLIO\nJ.1 VP P.3 ES P.6 7",
        );
        assert_eq!(f["A"].value, "AB-123-CD");
        assert_eq!(f["B"].value, "15/03/2019");
        assert_eq!(f["D.1"].value, "RENAULT");
        assert_eq!(f["D.3"].value, "CLIO");
        assert_eq!(f["J.1"].value, "VP");
        assert_eq!(f["P.3"].value, "ES");
        assert_eq!(f["P.6"].value, "7");
    }

    #[test]
    fn single_letter_inside_value_is_not_a_code() {
        let f = parse_registration("V.9 CLASSE E EURO 6");
        assert_eq!(f["V.9"].value, "CLASSE E EURO 6");
        assert!(!f.contains_key("E"));
    }

    #[test]
    fn value_on_next_line() {
        let f = parse_registration("I\n16/11/2023\nX.1\n26/04/2028");
        assert_eq!(f["I"].value, "16/11/2023");
        assert_eq!(f["X.1"].value, "26/04/2028");
    }

    #[test]
    fn damaged_codes_and_values() {
        let f = parse_registration(
            "0.1 PEUGEOT\nX1 O1/O3/2O27\nE VF3 ABCDE0 FG12345I\nA AB-I23-CD\n1.1 VP\nP6 S",
        );
        assert_eq!(f["D.1"].value, "PEUGEOT");
        assert_eq!(f["X.1"].value, "01/03/2027");
        assert!((f["X.1"].confidence - FIXED).abs() < 1e-6);
        assert_eq!(f["E"].value, "VF3ABCDE0FG123451");
        assert_eq!(f["A"].value, "AB-123-CD");
        assert_eq!(f["J.1"].value, "VP");
        assert_eq!(f["P.6"].value, "5");
    }

    #[test]
    fn misread_single_letter_codes() {
        let f = parse_registration("3 26/11/2020\nl 28/05/2023\nD.2.1 M1OLMSRB");
        assert_eq!(f["B"].value, "26/11/2020");
        assert_eq!(f["I"].value, "28/05/2023");
        assert!(f["D.2.1"].confidence < 0.8);
    }

    #[test]
    fn glued_code_and_orphan_date() {
        let f = parse_registration("S.15\nP.6:7\nB 01/02/2019\n04/06/2023\nX.1 01/02/2027");
        let g = parse_registration("119/02/2023\n315/03/2019");
        assert_eq!(g["I"].value, "19/02/2023");
        assert_eq!(g["B"].value, "15/03/2019");
        assert_eq!(f["S.1"].value, "5");
        assert_eq!(f["P.6"].value, "7");
        assert_eq!(f["I"].value, "04/06/2023");
        assert!(f["I"].confidence < 0.8);
    }

    #[test]
    fn noisy_separators() {
        let f = parse_registration(
            "A LE-504-XBB27/09/2010:\"\nF.2-1977\nX:1:17/04/2025\nE \"\nVF1F43ESF4DHRD2DR",
        );
        let g = parse_registration("E \" N'1N\nR l\nVF1F43ESF4DHRD2DR\n1.1 P:P3ESP68;\nP.3 ES");
        assert_eq!(g["E"].value, "VF1F43ESF4DHRD2DR");
        assert!(g["J.1"].confidence < 0.8);
        assert!(g["P.3"].confidence > 0.8);
        assert_eq!(f["A"].value, "LE-504-XB");
        assert_eq!(f["B"].value, "27/09/2010");
        assert_eq!(f["F.2"].value, "1977");
        assert_eq!(f["X.1"].value, "17/04/2025");
        assert_eq!(f["E"].value, "VF1F43ESF4DHRD2DR");
    }

    #[test]
    fn bad_vin_gets_low_confidence() {
        let f = parse_registration("E. VF1RFB00O6123");
        assert!(f["E"].confidence < 0.5);
    }
}
