//! Carte grise (certificat d'immatriculation) : rubriques, contrôle des valeurs saisies ou lues
//! par OCR, et report sur la fiche du véhicule.

use std::collections::BTreeMap;

use jiff::civil::Date;

use crate::input::{format_date, parse_date};
use crate::validate::{is_siv_plate, is_valid_vin, normalize_plate};
use crate::vehicle::{Energy, Vehicle, VehicleKind};

/// Nature d'une rubrique, qui décide de sa validation et de son stockage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    /// JJ/MM/AAAA à l'écran, AAAA-MM-JJ dans le fichier.
    Date,
    /// Entier positif.
    Int,
    Plate,
    Vin,
}

/// Une rubrique : son code officiel, sa colonne dans la table `registration_card` et sa nature.
/// Le libellé affiché vient de l'interface (même ordre que [`FIELDS`]).
#[derive(Debug, Clone, Copy)]
pub struct FieldDef {
    pub code: &'static str,
    pub column: &'static str,
    pub kind: FieldKind,
    /// Groupe d'affichage, de 0 à [`SECTION_COUNT`] − 1.
    pub section: u8,
}

pub const SECTION_COUNT: u8 = 7;

const fn f(code: &'static str, column: &'static str, kind: FieldKind, section: u8) -> FieldDef {
    FieldDef {
        code,
        column,
        kind,
        section,
    }
}

use FieldKind::{Date as D, Int as I, Plate as P, Text as T, Vin as V};

/// Rubriques gérées, dans l'ordre d'affichage.
pub const FIELDS: [FieldDef; 35] = [
    // 0 : immatriculation
    f("A", "a_plate", P, 0),
    f("B", "b_first_registration", D, 0),
    f("I", "i_issue_date", D, 0),
    f("H", "h_validity", T, 0),
    f("X.1", "x1_next_inspection", D, 0),
    // 1 : titulaire
    f("C.1", "c1_holder", T, 1),
    f("C.4.a", "c4a_owner_mention", T, 1),
    // 2 : véhicule
    f("D.1", "d1_make", T, 2),
    f("D.3", "d3_model", T, 2),
    f("D.2", "d2_type", T, 2),
    f("D.2.1", "d21_cnit", T, 2),
    f("E", "e_vin", V, 2),
    f("K", "k_type_approval", T, 2),
    // 3 : catégorie et carrosserie
    f("J", "j_category", T, 3),
    f("J.1", "j1_genre", T, 3),
    f("J.2", "j2_body", T, 3),
    f("J.3", "j3_body_national", T, 3),
    // 4 : moteur et environnement
    f("P.1", "p1_displacement", T, 4),
    f("P.2", "p2_power_kw", T, 4),
    f("P.3", "p3_energy", T, 4),
    f("P.6", "p6_fiscal_hp", I, 4),
    f("Q", "q_power_mass_ratio", T, 4),
    f("V.7", "v7_co2", T, 4),
    f("V.9", "v9_env_class", T, 4),
    // 5 : masses et places
    f("F.1", "f1_max_mass", I, 5),
    f("F.2", "f2_max_mass_national", I, 5),
    f("F.3", "f3_max_train_mass", I, 5),
    f("G", "g_mass_in_service", I, 5),
    f("G.1", "g1_empty_mass", I, 5),
    f("S.1", "s1_seats", I, 5),
    f("S.2", "s2_standing", I, 5),
    // 6 : bruit, taxes et mentions
    f("U.1", "u1_noise_db", T, 6),
    f("U.2", "u2_engine_rpm", T, 6),
    f("Y.6", "y1_y6_taxes", T, 6),
    f("Z", "z_mentions", T, 6),
];

pub fn field(code: &str) -> Option<&'static FieldDef> {
    FIELDS.iter().find(|f| f.code == code)
}

/// Carte grise d'un véhicule. Les valeurs sont gardées telles qu'affichées (dates en JJ/MM/AAAA),
/// indexées par code de rubrique ; une rubrique vide est absente.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegistrationCard {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    /// Scan ou photo d'origine (pièce jointe), conservé tel quel.
    pub scan_id: Option<i64>,
    pub values: BTreeMap<&'static str, String>,
    /// Confiance de l'OCR par rubrique (0..=1), pour les rubriques lues automatiquement.
    pub confidence: BTreeMap<&'static str, f32>,
    /// Date de la dernière vérification par l'utilisateur.
    pub validated_at: Option<Date>,
}

impl RegistrationCard {
    pub fn new(vehicle_id: i64) -> Self {
        Self {
            vehicle_id,
            ..Self::default()
        }
    }

    pub fn get(&self, code: &str) -> Option<&str> {
        self.values.get(code).map(String::as_str)
    }

    /// Valeur d'une rubrique, nettoyée selon sa nature ; une valeur vide efface la rubrique.
    pub fn set(&mut self, code: &str, raw: &str) {
        let Some(def) = field(code) else { return };
        let v = clean(def.kind, raw);
        if v.is_empty() {
            self.values.remove(def.code);
        } else {
            self.values.insert(def.code, v);
        }
    }

    pub fn date(&self, code: &str) -> Option<Date> {
        self.get(code).and_then(|s| parse_date(s).ok().flatten())
    }

    /// Prochain contrôle technique indiqué sur la carte (rubrique X.1).
    pub fn next_inspection(&self) -> Option<Date> {
        self.date("X.1")
    }

    /// Rubriques dont la valeur ne respecte pas le format attendu.
    pub fn invalid_codes(&self) -> Vec<&'static str> {
        FIELDS
            .iter()
            .filter(|d| self.get(d.code).is_some_and(|v| !is_valid(d.kind, v)))
            .map(|d| d.code)
            .collect()
    }

    /// Reporte sur la fiche les rubriques utiles qui y diffèrent. Renvoie le nombre de champs
    /// modifiés. Les rubriques vides ou mal formées ne touchent pas la fiche.
    pub fn apply_to(&self, v: &mut Vehicle) -> usize {
        let mut n = 0;
        let mut put = |slot: &mut Option<String>, value: Option<&str>| {
            // Seule la casse diffère (« Yamaha » / « YAMAHA ») : la saisie de l'utilisateur reste.
            if let Some(value) = value.filter(|s| !s.is_empty())
                && !slot
                    .as_deref()
                    .is_some_and(|s| s.to_lowercase() == value.to_lowercase())
            {
                *slot = Some(value.to_string());
                n += 1;
            }
        };
        put(&mut v.plate, self.get("A"));
        put(&mut v.make, self.get("D.1"));
        put(&mut v.model, self.get("D.3"));
        put(&mut v.vin, self.get("E").filter(|s| is_valid_vin(s)));
        if let Some(d) = self.date("B")
            && v.first_registration != Some(d)
        {
            v.first_registration = Some(d);
            n += 1;
        }
        if let Some(e) = self.get("P.3").and_then(energy_from_code)
            && v.energy != Some(e)
        {
            v.energy = Some(e);
            n += 1;
        }
        if let Some(k) = self.get("J.1").and_then(kind_from_genre)
            && v.kind != k
        {
            v.kind = k;
            n += 1;
        }
        n
    }
}

/// Mise en forme d'une saisie : espaces superflus retirés, majuscules pour les identifiants.
pub fn clean(kind: FieldKind, raw: &str) -> String {
    let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    match kind {
        FieldKind::Plate if !t.is_empty() => normalize_plate(&t),
        FieldKind::Vin => t.replace(' ', "").to_uppercase(),
        FieldKind::Date => match parse_date(&t) {
            Ok(Some(d)) => format_date(d),
            _ => t,
        },
        FieldKind::Int => t.replace(' ', ""),
        _ => t,
    }
}

pub fn is_valid(kind: FieldKind, v: &str) -> bool {
    match kind {
        FieldKind::Text => true,
        FieldKind::Date => matches!(parse_date(v), Ok(Some(_))),
        FieldKind::Int => !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && v.len() <= 9,
        FieldKind::Plate => is_siv_plate(v) || is_fni_plate(v),
        FieldKind::Vin => is_valid_vin(v),
    }
}

/// Ancien format FNI (avant 2009) : 1 à 4 chiffres, 1 à 3 lettres, 2 chiffres ou 2A/2B.
fn is_fni_plate(v: &str) -> bool {
    let s: String = v.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &s[digits..];
    let letters = rest.bytes().take_while(u8::is_ascii_uppercase).count();
    let dept = &rest[letters..];
    (1..=4).contains(&digits)
        && (1..=3).contains(&letters)
        && (dept.len() == 2 || dept.len() == 3)
        && (dept.bytes().all(|b| b.is_ascii_digit()) || dept == "2A" || dept == "2B")
}

/// Énergie d'après le code P.3 (ES, GO, EL, EH, EE, GP…).
pub fn energy_from_code(code: &str) -> Option<Energy> {
    Some(match code.trim().to_uppercase().as_str() {
        "ES" | "FE" | "ET" => Energy::Petrol,
        "GO" | "GA" => Energy::Diesel,
        "EL" => Energy::Electric,
        "EH" | "GH" | "NH" => Energy::Hybrid,
        "EE" | "GL" | "NE" => Energy::PlugInHybrid,
        "GP" | "EG" | "PE" | "PH" => Energy::Lpg,
        "" => return None,
        _ => Energy::Other,
    })
}

/// Type de véhicule d'après le genre national J.1 (VP, CTTE, MTL, CAM…).
pub fn kind_from_genre(genre: &str) -> Option<VehicleKind> {
    let g = genre.trim().to_uppercase();
    Some(match g.as_str() {
        "VP" => VehicleKind::Car,
        "CTTE" | "VASP" | "DERIV-VP" => VehicleKind::Van,
        "CAM" | "TRR" => VehicleKind::Truck,
        "TCP" => VehicleKind::Bus,
        "REM" | "SREM" | "RESP" => VehicleKind::Trailer,
        _ if g.starts_with("MT") || g == "CL" || g == "CYCL" || g.starts_with("QM") => {
            VehicleKind::Motorcycle
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_sections_in_range() {
        let mut codes: Vec<_> = FIELDS.iter().map(|f| f.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), FIELDS.len());
        assert!(FIELDS.iter().all(|f| f.section < SECTION_COUNT));
    }

    #[test]
    fn set_cleans_values() {
        let mut c = RegistrationCard::new(1);
        c.set("A", "ab 123 cd");
        c.set("B", "1/3/2019");
        c.set("E", "vf1 rfb00x 61234567");
        c.set("D.1", "  RENAULT   SAS ");
        c.set("P.6", " 5 ");
        assert_eq!(c.get("A"), Some("AB-123-CD"));
        assert_eq!(c.get("B"), Some("01/03/2019"));
        assert_eq!(c.get("E"), Some("VF1RFB00X61234567"));
        assert_eq!(c.get("D.1"), Some("RENAULT SAS"));
        assert_eq!(c.get("P.6"), Some("5"));
        c.set("D.1", " ");
        assert_eq!(c.get("D.1"), None);
        assert!(c.invalid_codes().is_empty());
    }

    #[test]
    fn invalid_values_are_reported() {
        let mut c = RegistrationCard::new(1);
        c.set("B", "31/02/2019");
        c.set("E", "VF1RFB00O6123");
        c.set("P.6", "5 CV");
        c.set("A", "1234 AB 75");
        assert_eq!(c.invalid_codes(), vec!["B", "E", "P.6"]);
    }

    #[test]
    fn apply_fills_vehicle() {
        let mut c = RegistrationCard::new(1);
        c.set("A", "AB-123-CD");
        c.set("B", "15/03/2019");
        c.set("D.1", "RENAULT");
        c.set("D.3", "CLIO");
        c.set("E", "VF1RFB00X61234567");
        c.set("P.3", "GO");
        c.set("J.1", "VP");
        let mut v = Vehicle::new(VehicleKind::Other, "Clio");
        assert_eq!(c.apply_to(&mut v), 7);
        assert_eq!(v.kind, VehicleKind::Car);
        assert_eq!(v.energy, Some(Energy::Diesel));
        assert_eq!(v.first_registration, Date::new(2019, 3, 15).ok());
        assert_eq!(c.apply_to(&mut v), 0);
        v.make = Some("Renault".into());
        assert_eq!(c.apply_to(&mut v), 0);
    }

    #[test]
    fn genre_and_energy_codes() {
        assert_eq!(kind_from_genre("MTT2"), Some(VehicleKind::Motorcycle));
        assert_eq!(kind_from_genre("ctte"), Some(VehicleKind::Van));
        assert_eq!(kind_from_genre("XYZ"), None);
        assert_eq!(energy_from_code("EE"), Some(Energy::PlugInHybrid));
        assert_eq!(energy_from_code("ES"), Some(Energy::Petrol));
    }
}
