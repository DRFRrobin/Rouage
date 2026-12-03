//! Moteur d'alertes : règles enregistrées par véhicule, modèles prêts à l'emploi et projection de
//! la date d'échéance d'après le kilométrage parcouru récemment.

use jiff::{Span, civil::Date};

use crate::Km;
use crate::alert::{AlertStatus, Due, LastEvent, ReminderRule};
use crate::maintenance::ItemCategory;
use crate::odometer::OdometerReading;

/// Règle d'alerte enregistrée pour un véhicule : elle suit les lignes d'entretien de sa catégorie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRule {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    pub category: ItemCategory,
    /// Libellé libre ; à défaut, celui de la catégorie.
    pub label: Option<String>,
    pub rule: ReminderRule,
    pub active: bool,
}

/// Modèle de règle proposé à la création.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    pub category: ItemCategory,
    pub months: Option<u32>,
    pub km: Option<Km>,
}

/// Modèles prêts à l'emploi, pour une voiture courante. Les préconisations du constructeur
/// (carnet d'entretien) priment : chaque valeur reste modifiable.
pub const TEMPLATES: [Template; 8] = [
    Template {
        category: ItemCategory::OilChange,
        months: Some(12),
        km: Some(15_000),
    },
    Template {
        category: ItemCategory::TimingBelt,
        months: Some(72),
        km: Some(120_000),
    },
    Template {
        category: ItemCategory::BrakeFluid,
        months: Some(24),
        km: None,
    },
    Template {
        category: ItemCategory::Tires,
        months: Some(72),
        km: Some(40_000),
    },
    Template {
        category: ItemCategory::AirFilter,
        months: Some(24),
        km: Some(30_000),
    },
    Template {
        category: ItemCategory::CabinFilter,
        months: Some(12),
        km: Some(15_000),
    },
    Template {
        category: ItemCategory::Coolant,
        months: Some(48),
        km: Some(100_000),
    },
    Template {
        category: ItemCategory::SparkPlugs,
        months: None,
        km: Some(60_000),
    },
];

/// Mois → jours : 365 jours par année entière, puis 365 / 12 par mois restant (arrondi).
/// 12 mois = 365 jours, 24 mois = 730 jours, 6 mois = 183 jours.
pub fn months_to_days(months: u32) -> u32 {
    months / 12 * 365 + (f64::from(months % 12) * 365.0 / 12.0).round() as u32
}

/// Jours → mois, pour l'affichage d'une règle enregistrée.
pub fn days_to_months(days: u32) -> u32 {
    (f64::from(days) * 12.0 / 365.25).round() as u32
}

impl Template {
    pub fn rule(self) -> ReminderRule {
        ReminderRule::every(self.months.map(months_to_days), self.km)
    }
}

/// Période d'observation pour la moyenne de kilomètres par jour.
pub const RATE_WINDOW_DAYS: i64 = 90;

/// Kilomètres parcourus par jour, d'après les relevés des 90 derniers jours (avec le relevé qui
/// précède cette période comme point de départ) ; à défaut, sur tout l'historique.
/// `None` sans deux relevés espacés d'au moins une semaine.
pub fn km_per_day(readings: &[OdometerReading], today: Date) -> Option<f64> {
    let mut sorted: Vec<&OdometerReading> = readings.iter().collect();
    sorted.sort_by_key(|r| (r.date, r.km));
    let start = today.checked_sub(Span::new().days(RATE_WINDOW_DAYS)).ok()?;
    let first_recent = sorted.iter().position(|r| r.date >= start);
    let window: &[&OdometerReading] = match first_recent {
        // Le relevé juste avant la fenêtre sert de point de départ.
        Some(i) => &sorted[i.saturating_sub(1)..],
        None => &[],
    };
    rate(window).or_else(|| rate(&sorted))
}

fn rate(readings: &[&OdometerReading]) -> Option<f64> {
    let (first, last) = (readings.first()?, readings.last()?);
    let days = (last.date - first.date).get_days();
    if days < 7 || last.km < first.km {
        return None;
    }
    Some(f64::from(last.km - first.km) / f64::from(days))
}

/// État d'une règle à la date du jour.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleState {
    pub due: Due,
    /// Date à laquelle le seuil en km devrait être atteint, au rythme actuel.
    pub projected_date: Option<Date>,
    /// Échéance la plus proche entre la date prévue et la date projetée.
    pub effective_date: Option<Date>,
}

/// Évalue une règle. `last` : dernier entretien de la catégorie, ou à défaut l'achat du véhicule ;
/// `None` si l'on ne sait rien (l'alerte ne peut pas être calculée).
pub fn evaluate(
    rule: &ReminderRule,
    last: Option<LastEvent>,
    today: Date,
    current_km: Option<Km>,
    km_per_day: Option<f64>,
) -> Option<RuleState> {
    let last = last?;
    let mut due = rule.evaluate(last, today, current_km);
    let projected_date = match (due.km_left, km_per_day) {
        (Some(left), Some(rate)) if left >= 0 && rate > 0.0 => {
            let days = (left as f64 / rate).floor() as i64;
            today.checked_add(Span::new().days(days.min(36_500))).ok()
        }
        (Some(left), _) if left < 0 => Some(today),
        _ => None,
    };
    if let Some(p) = projected_date {
        let days_left = i64::from((p - today).get_days());
        if days_left <= i64::from(rule.warn_days) && due.status == AlertStatus::UpToDate {
            due.status = AlertStatus::Soon;
        }
    }
    let effective_date = match (due.due_date, projected_date) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    Some(RuleState {
        due,
        projected_date,
        effective_date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odometer::OdometerSource;
    use jiff::civil::date;

    fn reading(d: Date, km: Km) -> OdometerReading {
        OdometerReading {
            id: None,
            date: d,
            km,
            source: OdometerSource::Manual,
        }
    }

    #[test]
    fn months_and_days() {
        assert_eq!(months_to_days(12), 365);
        assert_eq!(months_to_days(24), 730);
        assert_eq!(days_to_months(365), 12);
        assert_eq!(days_to_months(730), 24);
        assert_eq!(days_to_months(months_to_days(72)), 72);
    }

    #[test]
    fn rate_uses_recent_readings() {
        let today = date(2026, 12, 1);
        let list = [
            reading(date(2020, 1, 1), 0),
            reading(date(2026, 8, 1), 60_000),
            reading(date(2026, 11, 30), 63_000),
        ];
        // Du 1er août au 30 novembre : 3 000 km en 121 jours.
        let r = km_per_day(&list, today).unwrap();
        assert!((r - 3000.0 / 121.0).abs() < 1e-9, "{r}");
    }

    #[test]
    fn rate_falls_back_to_whole_history() {
        let today = date(2026, 12, 1);
        let list = [
            reading(date(2025, 1, 1), 10_000),
            reading(date(2025, 12, 31), 20_000),
        ];
        let r = km_per_day(&list, today).unwrap();
        assert!((r - 10_000.0 / 364.0).abs() < 1e-9);
        assert_eq!(km_per_day(&[reading(date(2026, 1, 1), 5)], today), None);
        assert_eq!(km_per_day(&[], today), None);
        // Deux relevés le même jour ne suffisent pas.
        let same = [
            reading(date(2026, 11, 1), 5),
            reading(date(2026, 11, 3), 50),
        ];
        assert_eq!(km_per_day(&same, today), None);
    }

    #[test]
    fn projection_brings_the_date_forward() {
        // Vidange 1 an / 15 000 km faite le 1er janvier à 50 000 km ; 64 000 km le 1er juin,
        // 100 km/jour : 15 000 km atteints le 11 juin, bien avant le 1er janvier suivant.
        let rule = TEMPLATES[0].rule();
        let last = LastEvent {
            date: date(2026, 1, 1),
            km: Some(50_000),
        };
        let s = evaluate(
            &rule,
            Some(last),
            date(2026, 6, 1),
            Some(64_000),
            Some(100.0),
        )
        .unwrap();
        assert_eq!(s.projected_date, Some(date(2026, 6, 11)));
        assert_eq!(s.effective_date, Some(date(2026, 6, 11)));
        assert_eq!(s.due.status, AlertStatus::Soon);
    }

    #[test]
    fn slow_driver_keeps_time_limit() {
        let rule = TEMPLATES[0].rule();
        let last = LastEvent {
            date: date(2026, 1, 1),
            km: Some(50_000),
        };
        let s = evaluate(
            &rule,
            Some(last),
            date(2026, 3, 1),
            Some(51_000),
            Some(10.0),
        )
        .unwrap();
        assert_eq!(s.due.status, AlertStatus::UpToDate);
        assert_eq!(s.effective_date, Some(date(2027, 1, 1)));
    }

    #[test]
    fn edge_cases() {
        let today = date(2026, 6, 1);
        // Pas d'historique : impossible à calculer.
        assert_eq!(
            evaluate(&TEMPLATES[0].rule(), None, today, Some(1), Some(1.0)),
            None
        );
        // Km inconnu : seule la date compte.
        let last = LastEvent {
            date: date(2025, 1, 1),
            km: None,
        };
        let s = evaluate(&TEMPLATES[0].rule(), Some(last), today, None, None).unwrap();
        assert_eq!(s.due.status, AlertStatus::Overdue);
        assert_eq!(s.projected_date, None);
        // Règle en km seulement, sans rythme connu.
        let km_only = ReminderRule::every(None, Some(60_000));
        let last = LastEvent {
            date: date(2020, 1, 1),
            km: Some(10_000),
        };
        let s = evaluate(&km_only, Some(last), today, Some(65_000), None).unwrap();
        assert_eq!(s.due.status, AlertStatus::UpToDate);
        assert_eq!(s.effective_date, None);
        // Règle dépassée en km : projetée à aujourd'hui.
        let s = evaluate(&km_only, Some(last), today, Some(71_000), None).unwrap();
        assert_eq!(s.due.status, AlertStatus::Overdue);
        assert_eq!(s.effective_date, Some(today));
        // Règle en temps seulement.
        let time_only = ReminderRule::every(Some(730), None);
        let s = evaluate(&time_only, Some(last), today, Some(71_000), Some(50.0)).unwrap();
        assert_eq!(s.due.status, AlertStatus::Overdue);
        assert_eq!(s.due.due_km, None);
    }
}
