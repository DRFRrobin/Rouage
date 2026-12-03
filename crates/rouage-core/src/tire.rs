//! Pneus : jeux montés ou stockés, usure mesurée et âge (code DOT).
//!
//! Témoins d'usure : 1,6 mm est le minimum légal en France ; en dessous de 3 mm le freinage sur
//! sol mouillé se dégrade nettement, d'où l'avertissement. L'âge se lit sur le flanc (DOT,
//! semaine et année de fabrication sur 4 chiffres) : à partir de 6 ans un contrôle est conseillé,
//! au-delà de 10 ans le remplacement.

use jiff::civil::Date;

use crate::{Cents, Km};

/// Profondeur minimale légale (mm).
pub const MIN_TREAD_MM: f64 = 1.6;
/// Profondeur à partir de laquelle on prévient (mm).
pub const WARN_TREAD_MM: f64 = 3.0;
/// Âge à partir duquel on conseille un contrôle (années).
pub const WARN_AGE_YEARS: i32 = 6;
/// Âge à partir duquel on conseille le remplacement (années).
pub const MAX_AGE_YEARS: i32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TireSeason {
    #[default]
    Summer,
    Winter,
    AllSeason,
}

impl TireSeason {
    pub const ALL: [TireSeason; 3] = [Self::Summer, Self::Winter, Self::AllSeason];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Summer => "summer",
            Self::Winter => "winter",
            Self::AllSeason => "all_season",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or_default()
    }
}

/// État d'un jeu : 0 bon, 1 à surveiller, 2 à remplacer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum TireState {
    #[default]
    Good,
    Watch,
    Replace,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TireSet {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    /// Dimension, par exemple « 205/55 R16 91V ».
    pub dimension: Option<String>,
    pub brand: Option<String>,
    pub model: Option<String>,
    pub season: TireSeason,
    /// Code DOT : semaine et année de fabrication (« 2321 » = semaine 23 de 2021).
    pub dot: Option<String>,
    pub mounted_date: Date,
    pub mounted_km: Option<Km>,
    /// Démontage ; vide tant que le jeu est monté.
    pub removed_date: Option<Date>,
    pub removed_km: Option<Km>,
    /// Dernière profondeur mesurée (mm) et sa date.
    pub tread_mm: Option<f64>,
    pub tread_date: Option<Date>,
    pub price: Option<Cents>,
    pub notes: Option<String>,
}

impl TireSet {
    pub fn new(vehicle_id: i64, mounted_date: Date) -> Self {
        Self {
            id: None,
            vehicle_id,
            dimension: None,
            brand: None,
            model: None,
            season: TireSeason::Summer,
            dot: None,
            mounted_date,
            mounted_km: None,
            removed_date: None,
            removed_km: None,
            tread_mm: None,
            tread_date: None,
            price: None,
            notes: None,
        }
    }

    pub fn is_mounted(&self) -> bool {
        self.removed_date.is_none()
    }

    /// Distance parcourue avec ce jeu ; `current_km` sert tant qu'il est monté.
    pub fn distance(&self, current_km: Option<Km>) -> Option<Km> {
        let start = self.mounted_km?;
        let end = if self.is_mounted() {
            current_km?
        } else {
            self.removed_km?
        };
        end.checked_sub(start)
    }

    /// Année de fabrication lue dans le code DOT.
    pub fn manufacture_year(&self) -> Option<i32> {
        parse_dot(self.dot.as_deref()?).map(|(_, y)| y)
    }

    /// Âge en années révolues (à la semaine près ignorée : année seule).
    pub fn age_years(&self, today: Date) -> Option<i32> {
        let (week, year) = parse_dot(self.dot.as_deref()?)?;
        let mut age = i32::from(today.year()) - year;
        // La semaine de fabrication pas encore atteinte cette année : une année de moins.
        let today_week = i32::from(today.iso_week_date().week());
        if today_week < week {
            age -= 1;
        }
        Some(age.max(0))
    }

    pub fn tread_state(&self) -> TireState {
        match self.tread_mm {
            Some(mm) if mm <= MIN_TREAD_MM => TireState::Replace,
            Some(mm) if mm < WARN_TREAD_MM => TireState::Watch,
            _ => TireState::Good,
        }
    }

    pub fn age_state(&self, today: Date) -> TireState {
        match self.age_years(today) {
            Some(a) if a >= MAX_AGE_YEARS => TireState::Replace,
            Some(a) if a >= WARN_AGE_YEARS => TireState::Watch,
            _ => TireState::Good,
        }
    }

    /// État le plus grave entre l'usure et l'âge.
    pub fn state(&self, today: Date) -> TireState {
        self.tread_state().max(self.age_state(today))
    }
}

/// Lit un code DOT de 4 chiffres (semaine, année) ; les espaces sont ignorés.
pub fn parse_dot(s: &str) -> Option<(i32, i32)> {
    let digits: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.len() != 4 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let week: i32 = digits[..2].parse().ok()?;
    let year: i32 = digits[2..].parse().ok()?;
    (1..=53).contains(&week).then_some((week, 2000 + year))
}

/// Profondeur saisie (« 4,5 » ou « 4.5 ») ; vide accepté.
pub fn parse_tread(s: &str) -> Result<Option<f64>, crate::input::InvalidInput> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(None);
    }
    match t.replace(',', ".").parse::<f64>() {
        Ok(v) if (0.0..=20.0).contains(&v) => Ok(Some((v * 10.0).round() / 10.0)),
        _ => Err(crate::input::InvalidInput),
    }
}

/// Profondeur à la française : « 4,5 mm ».
pub fn format_tread(mm: f64) -> String {
    crate::input::decimal(format!("{mm:.1} mm"))
}

/// Profondeur pour un champ de saisie : « 4,5 ».
pub fn tread_for_input(mm: f64) -> String {
    crate::input::decimal(format!("{mm:.1}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn dot_and_age() {
        assert_eq!(parse_dot("2321"), Some((23, 2021)));
        assert_eq!(parse_dot("23 21"), Some((23, 2021)));
        assert_eq!(parse_dot("5821"), None);
        assert_eq!(parse_dot("321"), None);
        let mut t = TireSet::new(1, date(2022, 1, 1));
        t.dot = Some("2316".into());
        // Semaine 23 pas encore atteinte au 1er mars 2026 : 9 ans.
        assert_eq!(t.age_years(date(2026, 3, 1)), Some(9));
        assert_eq!(t.age_state(date(2026, 3, 1)), TireState::Watch);
        assert_eq!(t.age_years(date(2026, 12, 1)), Some(10));
        assert_eq!(t.age_state(date(2026, 12, 1)), TireState::Replace);
    }

    #[test]
    fn tread() {
        let mut t = TireSet::new(1, date(2024, 1, 1));
        assert_eq!(t.tread_state(), TireState::Good);
        t.tread_mm = Some(2.5);
        assert_eq!(t.tread_state(), TireState::Watch);
        t.tread_mm = Some(1.6);
        assert_eq!(t.tread_state(), TireState::Replace);
        assert_eq!(parse_tread("4,5"), Ok(Some(4.5)));
        assert_eq!(parse_tread(""), Ok(None));
        assert!(parse_tread("abc").is_err());
        assert_eq!(format_tread(4.5), "4,5 mm");
    }

    #[test]
    fn distance() {
        let mut t = TireSet::new(1, date(2024, 1, 1));
        t.mounted_km = Some(50_000);
        assert_eq!(t.distance(Some(62_000)), Some(12_000));
        t.removed_date = Some(date(2024, 4, 1));
        t.removed_km = Some(55_000);
        assert_eq!(t.distance(Some(62_000)), Some(5_000));
        assert_eq!(TireSeason::parse("all_season"), Some(TireSeason::AllSeason));
    }
}
