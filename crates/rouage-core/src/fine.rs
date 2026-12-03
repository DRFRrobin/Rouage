//! Amendes : suivi du paiement et alerte avant la majoration.
//!
//! En France, l'amende forfaitaire est majorée si elle n'est pas payée dans les 45 jours suivant
//! l'envoi de l'avis (60 jours en paiement dématérialisé). La date limite proposée par défaut est
//! donc la date de l'infraction + 45 jours ; l'avis reçu fait foi et la date se corrige à la main.

use jiff::Span;
use jiff::civil::Date;

use crate::Cents;

/// Délai proposé avant majoration.
pub const DEFAULT_PAY_DAYS: i64 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FineStatus {
    #[default]
    ToPay,
    Paid,
    Contested,
}

impl FineStatus {
    pub const ALL: [FineStatus; 3] = [Self::ToPay, Self::Paid, Self::Contested];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ToPay => "to_pay",
            Self::Paid => "paid",
            Self::Contested => "contested",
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

#[derive(Debug, Clone, PartialEq)]
pub struct Fine {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    pub date: Date,
    pub place: Option<String>,
    pub reason: Option<String>,
    pub amount: Option<Cents>,
    /// Points retirés du permis.
    pub points: Option<i32>,
    /// Conducteur au moment de l'infraction.
    pub driver: Option<String>,
    pub status: FineStatus,
    /// Date limite avant majoration.
    pub pay_before: Option<Date>,
    /// Avis de contravention (pièce jointe).
    pub notice_id: Option<i64>,
}

impl Fine {
    pub fn new(vehicle_id: i64, date: Date) -> Self {
        Self {
            id: None,
            vehicle_id,
            date,
            place: None,
            reason: None,
            amount: None,
            points: None,
            driver: None,
            status: FineStatus::ToPay,
            pay_before: None,
            notice_id: None,
        }
    }

    /// Date limite à surveiller : celle saisie, sinon la date de l'infraction + 45 jours ; aucune
    /// une fois l'amende payée ou contestée.
    pub fn deadline(&self) -> Option<Date> {
        if self.status != FineStatus::ToPay {
            return None;
        }
        self.pay_before.or_else(|| default_deadline(self.date))
    }
}

pub fn default_deadline(date: Date) -> Option<Date> {
    date.checked_add(Span::new().days(DEFAULT_PAY_DAYS)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn deadline() {
        let mut f = Fine::new(1, date(2026, 3, 1));
        assert_eq!(f.deadline(), Some(date(2026, 4, 15)));
        f.pay_before = Some(date(2026, 4, 30));
        assert_eq!(f.deadline(), Some(date(2026, 4, 30)));
        f.status = FineStatus::Paid;
        assert_eq!(f.deadline(), None);
        assert_eq!(FineStatus::parse("contested"), Some(FineStatus::Contested));
    }
}
