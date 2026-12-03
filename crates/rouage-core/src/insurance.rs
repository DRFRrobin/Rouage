//! Contrats d'assurance et alerte de fin de contrat.

use jiff::civil::Date;

use crate::Cents;

#[derive(Debug, Clone, PartialEq)]
pub struct InsurancePolicy {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    /// Assureur (table `provider`).
    pub provider_id: Option<i64>,
    pub contract_no: Option<String>,
    /// Formule : au tiers, tous risques…
    pub coverage: Option<String>,
    pub start_date: Date,
    /// Échéance ou fin du contrat ; vide pour un contrat reconduit sans date saisie.
    pub end_date: Option<Date>,
    /// Prime annuelle.
    pub premium: Option<Cents>,
    pub deductible: Option<Cents>,
    /// Attestation ou conditions particulières (pièce jointe).
    pub certificate_id: Option<i64>,
}

impl InsurancePolicy {
    pub fn new(vehicle_id: i64, start_date: Date) -> Self {
        Self {
            id: None,
            vehicle_id,
            provider_id: None,
            contract_no: None,
            coverage: None,
            start_date,
            end_date: None,
            premium: None,
            deductible: None,
            certificate_id: None,
        }
    }

    pub fn state(&self, today: Date) -> PolicyState {
        if self.start_date > today {
            PolicyState::Upcoming
        } else if self.end_date.is_some_and(|e| e < today) {
            PolicyState::Ended
        } else {
            PolicyState::Active
        }
    }
}

/// Situation d'un contrat à une date donnée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyState {
    Upcoming,
    Active,
    Ended,
}

/// Échéance à surveiller : la fin du contrat qui couvre le plus loin dans le temps. `None` si aucun
/// contrat n'a de date de fin (ou s'il n'y a pas de contrat).
pub fn coverage_end(policies: &[InsurancePolicy]) -> Option<Date> {
    // Un contrat sans fin couvre indéfiniment : rien à surveiller.
    if policies.iter().any(|p| p.end_date.is_none()) {
        return None;
    }
    policies.iter().filter_map(|p| p.end_date).max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn p(start: Date, end: Option<Date>) -> InsurancePolicy {
        let mut x = InsurancePolicy::new(1, start);
        x.end_date = end;
        x
    }

    #[test]
    fn states() {
        let today = date(2026, 6, 1);
        assert_eq!(
            p(date(2026, 7, 1), None).state(today),
            PolicyState::Upcoming
        );
        assert_eq!(
            p(date(2025, 7, 1), Some(date(2026, 6, 30))).state(today),
            PolicyState::Active
        );
        assert_eq!(
            p(date(2025, 1, 1), Some(date(2025, 12, 31))).state(today),
            PolicyState::Ended
        );
    }

    #[test]
    fn end_of_coverage() {
        let a = p(date(2025, 1, 1), Some(date(2025, 12, 31)));
        let b = p(date(2026, 1, 1), Some(date(2026, 12, 31)));
        assert_eq!(
            coverage_end(&[a.clone(), b.clone()]),
            Some(date(2026, 12, 31))
        );
        assert_eq!(coverage_end(&[a, p(date(2026, 1, 1), None)]), None);
        assert_eq!(coverage_end(&[]), None);
        assert_eq!(coverage_end(&[b]), Some(date(2026, 12, 31)));
    }
}
