//! Règles d'alerte en temps et/ou en distance (vidange, CT, courroie…).

use jiff::{Span, civil::Date};

use crate::Km;

/// Une règle : « tous les N jours et/ou tous les M km depuis le dernier événement ».
/// Quand les deux sont fixés, le premier seuil atteint déclenche l'alerte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderRule {
    pub interval_days: Option<u32>,
    pub interval_km: Option<Km>,
    /// Préavis avant échéance pour passer en « bientôt ».
    pub warn_days: u32,
    pub warn_km: Km,
}

impl ReminderRule {
    pub fn every(interval_days: Option<u32>, interval_km: Option<Km>) -> Self {
        Self {
            interval_days,
            interval_km,
            warn_days: 30,
            warn_km: 1_000,
        }
    }
}

/// Le dernier événement de la catégorie (ou l'achat du véhicule à défaut).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastEvent {
    pub date: Date,
    pub km: Option<Km>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertStatus {
    UpToDate,
    Soon,
    Overdue,
}

/// Résultat du calcul pour une règle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub status: AlertStatus,
    pub due_date: Option<Date>,
    pub due_km: Option<Km>,
    /// Jours restants (négatif si dépassé).
    pub days_left: Option<i64>,
    /// Km restants (négatif si dépassé).
    pub km_left: Option<i64>,
}

impl ReminderRule {
    /// Calcule l'échéance à la date `today` avec le kilométrage actuel `current_km`.
    pub fn evaluate(&self, last: LastEvent, today: Date, current_km: Option<Km>) -> Due {
        let due_date = self
            .interval_days
            .and_then(|d| last.date.checked_add(Span::new().days(i64::from(d))).ok());
        let due_km = match (self.interval_km, last.km) {
            (Some(i), Some(k)) => Some(k.saturating_add(i)),
            _ => None,
        };
        let days_left = due_date.map(|d| i64::from((d - today).get_days()));
        let km_left = match (due_km, current_km) {
            (Some(d), Some(c)) => Some(i64::from(d) - i64::from(c)),
            _ => None,
        };

        let status_days = days_left.map(|l| classify(l, i64::from(self.warn_days)));
        let status_km = km_left.map(|l| classify(l, i64::from(self.warn_km)));
        let status = status_days
            .into_iter()
            .chain(status_km)
            .max()
            .unwrap_or(AlertStatus::UpToDate);

        Due {
            status,
            due_date,
            due_km,
            days_left,
            km_left,
        }
    }
}

fn classify(left: i64, warn: i64) -> AlertStatus {
    if left < 0 {
        AlertStatus::Overdue
    } else if left <= warn {
        AlertStatus::Soon
    } else {
        AlertStatus::UpToDate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i16, m: i8, day: i8) -> Date {
        Date::new(y, m, day).unwrap()
    }

    #[test]
    fn oil_change_by_time_only() {
        let rule = ReminderRule::every(Some(365), None);
        let last = LastEvent {
            date: d(2026, 1, 10),
            km: Some(50_000),
        };
        let due = rule.evaluate(last, d(2026, 6, 1), Some(55_000));
        assert_eq!(due.due_date, Some(d(2027, 1, 10)));
        assert_eq!(due.status, AlertStatus::UpToDate);
    }

    #[test]
    fn first_threshold_reached_wins() {
        // 12 mois ou 15 000 km : la distance est atteinte avant la date.
        let rule = ReminderRule::every(Some(365), Some(15_000));
        let last = LastEvent {
            date: d(2026, 1, 10),
            km: Some(50_000),
        };
        let due = rule.evaluate(last, d(2026, 6, 1), Some(65_200));
        assert_eq!(due.due_km, Some(65_000));
        assert_eq!(due.km_left, Some(-200));
        assert_eq!(due.status, AlertStatus::Overdue);
    }

    #[test]
    fn soon_within_warning_window() {
        let rule = ReminderRule::every(None, Some(15_000));
        let last = LastEvent {
            date: d(2026, 1, 10),
            km: Some(50_000),
        };
        let due = rule.evaluate(last, d(2026, 6, 1), Some(64_500));
        assert_eq!(due.status, AlertStatus::Soon);
    }

    #[test]
    fn unknown_km_falls_back_to_time() {
        let rule = ReminderRule::every(Some(30), Some(15_000));
        let last = LastEvent {
            date: d(2026, 1, 1),
            km: None,
        };
        let due = rule.evaluate(last, d(2026, 3, 1), None);
        assert_eq!(due.due_km, None);
        assert_eq!(due.status, AlertStatus::Overdue);
    }
}
