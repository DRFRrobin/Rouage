//! Contrôle technique : saisie et calcul de la prochaine échéance.
//!
//! Périodicités en France (service-public.gouv.fr, fiches F33354 et F37538, vérifiées le
//! 3 décembre 2026) :
//! - voiture et utilitaire léger : premier contrôle avant le 4e anniversaire de la première mise en
//!   circulation, puis tous les 2 ans ;
//! - deux-roues, trois-roues et quadricycles à moteur : avant le 5e anniversaire, puis tous les
//!   3 ans ; les véhicules immatriculés avant 2022 suivent un calendrier de transition ;
//! - camion : tous les ans ;
//! - bus et car (transport en commun, plus de 9 places) : tous les 6 mois (fiche F22299, vérifiée le
//!   22 décembre 2026) ;
//! - utilitaire léger : en plus, contrôle de la pollution dans les 2 mois qui précèdent la fin de
//!   l'année suivant chaque contrôle technique (fiche F33353, vérifiée le 22 décembre 2026) ;
//! - contre-visite : dans les 2 mois qui suivent un contrôle défavorable.

use jiff::{Span, civil::Date};

use crate::vehicle::{Energy, VehicleKind};
use crate::{Cents, Km};

/// Résultat d'un contrôle. La valeur texte est celle stockée dans le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InspectionResult {
    /// Favorable (éventuellement avec défaillances mineures).
    Pass,
    /// Défavorable pour défaillance majeure : contre-visite sous 2 mois.
    Recheck,
    /// Défavorable pour défaillance critique : circulation limitée au jour du contrôle.
    Fail,
}

impl InspectionResult {
    pub const ALL: [InspectionResult; 3] = [Self::Pass, Self::Recheck, Self::Fail];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Recheck => "recheck",
            Self::Fail => "fail",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Pass)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Inspection {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    pub date: Date,
    pub km: Option<Km>,
    /// Centre de contrôle (table `provider`).
    pub provider_id: Option<i64>,
    pub result: InspectionResult,
    pub defects: Option<String>,
    /// Échéance inscrite sur le procès-verbal ; prioritaire sur le calcul.
    pub next_due: Option<Date>,
    /// Procès-verbal joint (table `attachment`).
    pub report_id: Option<i64>,
    pub price: Option<Cents>,
    /// Contrôle complémentaire « pollution » d'un utilitaire léger, et non un contrôle technique.
    pub pollution: bool,
}

impl Inspection {
    pub fn new(vehicle_id: i64, date: Date, result: InspectionResult) -> Self {
        Self {
            id: None,
            vehicle_id,
            date,
            km: None,
            provider_id: None,
            result,
            defects: None,
            next_due: None,
            report_id: None,
            price: None,
            pollution: false,
        }
    }
}

/// Périodicité du contrôle technique d'un type de véhicule, en mois.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InspectionPeriod {
    pub first_months: i64,
    pub then_months: i64,
}

/// `None` : pas de contrôle technique périodique connu pour ce type (remorque, autre).
pub fn inspection_period(kind: VehicleKind) -> Option<InspectionPeriod> {
    match kind {
        VehicleKind::Car | VehicleKind::Van => Some(InspectionPeriod {
            first_months: 48,
            then_months: 24,
        }),
        VehicleKind::Motorcycle => Some(InspectionPeriod {
            first_months: 60,
            then_months: 36,
        }),
        VehicleKind::Truck => Some(InspectionPeriod {
            first_months: 12,
            then_months: 12,
        }),
        VehicleKind::Bus => Some(InspectionPeriod {
            first_months: 6,
            then_months: 6,
        }),
        VehicleKind::Trailer | VehicleKind::Other => None,
    }
}

/// Délai de la contre-visite après un contrôle défavorable.
pub const RECHECK_MONTHS: i64 = 2;

/// D'où vient l'échéance calculée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueSource {
    /// Inscrite sur le dernier procès-verbal.
    Report,
    /// Calculée depuis le dernier contrôle favorable.
    LastInspection,
    /// Contre-visite à faire après un contrôle défavorable.
    Recheck,
    /// Premier contrôle, depuis la date de première mise en circulation.
    FirstRegistration,
}

/// Dernier jour pour passer le contrôle technique.
///
/// `inspections` peut être dans n'importe quel ordre. Renvoie `None` si le type de véhicule n'a pas
/// de contrôle périodique, ou si l'on ne connaît ni contrôle ni date de mise en circulation.
pub fn next_inspection_due(
    kind: VehicleKind,
    first_registration: Option<Date>,
    inspections: &[Inspection],
) -> Option<(Date, DueSource)> {
    let period = inspection_period(kind)?;
    let sorted = technical(inspections);

    if let Some(last) = sorted.last() {
        if let Some(due) = last.next_due {
            return Some((due, DueSource::Report));
        }
        return match last.result {
            InspectionResult::Recheck | InspectionResult::Fail => Some((
                add(last.date, Span::new().months(RECHECK_MONTHS))?,
                DueSource::Recheck,
            )),
            InspectionResult::Pass => Some((
                add(
                    validity_start(&sorted)?,
                    Span::new().months(period.then_months),
                )?,
                DueSource::LastInspection,
            )),
        };
    }

    let reg = first_registration?;
    if kind == VehicleKind::Motorcycle && reg.year() < 2022 {
        return Some((moto_transition_due(reg)?, DueSource::FirstRegistration));
    }
    Some((
        add(reg, Span::new().months(period.first_months))?,
        DueSource::FirstRegistration,
    ))
}

/// Contrôles techniques seulement (sans les contrôles pollution), du plus ancien au plus récent.
fn technical(inspections: &[Inspection]) -> Vec<&Inspection> {
    let mut sorted: Vec<&Inspection> = inspections.iter().filter(|i| !i.pollution).collect();
    sorted.sort_by_key(|i| (i.date, i.id));
    sorted
}

/// Début de validité du dernier contrôle de `sorted`, s'il est favorable. Contre-visite
/// favorable : la validité court depuis le contrôle initial, s'il a eu lieu dans les 2 mois qui
/// précèdent.
fn validity_start(sorted: &[&Inspection]) -> Option<Date> {
    let last = sorted
        .last()
        .filter(|i| i.result == InspectionResult::Pass)?;
    let first = sorted
        .iter()
        .rev()
        .skip(1)
        .take_while(|p| {
            p.result != InspectionResult::Pass
                && add(p.date, Span::new().months(RECHECK_MONTHS))
                    .is_some_and(|limit| limit >= last.date)
        })
        .last()
        .unwrap_or(last);
    Some(first.date)
}

/// Dernier jour pour passer le contrôle pollution d'un utilitaire léger : un an après le dernier
/// contrôle technique favorable. `None` s'il n'est pas concerné, s'il est déjà fait, ou si le
/// contrôle technique est lui-même à passer.
pub fn next_pollution_due(
    kind: VehicleKind,
    energy: Option<Energy>,
    first_registration: Option<Date>,
    inspections: &[Inspection],
) -> Option<Date> {
    // Véhicules exemptés : électriques, essence d'avant octobre 1972, diesel d'avant 1980.
    let exempt_before = match energy {
        Some(Energy::Electric) => return None,
        Some(Energy::Diesel) => Date::constant(1980, 1, 1),
        _ => Date::constant(1972, 10, 1),
    };
    if kind != VehicleKind::Van || first_registration.is_some_and(|d| d < exempt_before) {
        return None;
    }
    let sorted = technical(inspections);
    let start = validity_start(&sorted)?;
    let done = inspections
        .iter()
        .any(|i| i.pollution && i.result == InspectionResult::Pass && i.date > start);
    if done {
        return None;
    }
    add(start, Span::new().years(1))
}

/// Deux-roues immatriculés avant 2022 : premier contrôle l'année fixée par le calendrier de
/// transition (2024 avant 2017, 2025 de 2017 à 2019, 2026 pour 2020 et 2021), au plus tard 4 mois
/// après la date anniversaire et au plus tard le 31 décembre.
fn moto_transition_due(reg: Date) -> Option<Date> {
    let year = match reg.year() {
        ..=2016 => 2024,
        2017..=2019 => 2025,
        _ => 2026,
    };
    let anniversary = Date::new(year, reg.month(), reg.day().min(28)).ok()?;
    let limit = add(anniversary, Span::new().months(4))?;
    let end_of_year = Date::new(year, 12, 31).ok()?;
    Some(limit.min(end_of_year))
}

/// `date + span - 1 jour` : la veille de l'anniversaire est le dernier jour valable.
fn add(date: Date, span: Span) -> Option<Date> {
    date.checked_add(span)
        .ok()?
        .checked_sub(Span::new().days(1))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn ct(d: Date, result: InspectionResult) -> Inspection {
        Inspection::new(1, d, result)
    }

    #[test]
    fn first_inspection_of_a_car() {
        // Exemple de service-public.gouv.fr : immatriculée le 1er octobre 2022 → avant le
        // 30 septembre 2026.
        assert_eq!(
            next_inspection_due(VehicleKind::Car, Some(date(2022, 10, 1)), &[]),
            Some((date(2026, 9, 30), DueSource::FirstRegistration))
        );
    }

    #[test]
    fn favorable_inspection_lasts_two_years() {
        // Exemple : favorable le 14 mai 2025 → valable jusqu'au 13 mai 2027.
        let list = [ct(date(2025, 5, 14), InspectionResult::Pass)];
        assert_eq!(
            next_inspection_due(VehicleKind::Car, None, &list),
            Some((date(2027, 5, 13), DueSource::LastInspection))
        );
    }

    #[test]
    fn recheck_within_two_months() {
        // Exemple : contrôle le 14 mai 2026 → contre-visite au plus tard le 13 juillet 2026.
        let list = [ct(date(2026, 5, 14), InspectionResult::Recheck)];
        assert_eq!(
            next_inspection_due(VehicleKind::Car, None, &list),
            Some((date(2026, 7, 13), DueSource::Recheck))
        );
    }

    #[test]
    fn passed_recheck_counts_from_initial_inspection() {
        let list = [
            ct(date(2026, 6, 1), InspectionResult::Pass),
            ct(date(2026, 5, 14), InspectionResult::Recheck),
            ct(date(2024, 5, 2), InspectionResult::Pass),
        ];
        assert_eq!(
            next_inspection_due(VehicleKind::Car, None, &list),
            Some((date(2028, 5, 13), DueSource::LastInspection))
        );
    }

    #[test]
    fn date_on_report_wins() {
        let mut c = ct(date(2025, 5, 14), InspectionResult::Pass);
        c.next_due = Some(date(2027, 4, 30));
        assert_eq!(
            next_inspection_due(VehicleKind::Car, None, &[c]),
            Some((date(2027, 4, 30), DueSource::Report))
        );
    }

    #[test]
    fn motorcycles() {
        assert_eq!(
            next_inspection_due(VehicleKind::Motorcycle, Some(date(2023, 3, 10)), &[]),
            Some((date(2028, 3, 9), DueSource::FirstRegistration))
        );
        let list = [ct(date(2026, 3, 1), InspectionResult::Pass)];
        assert_eq!(
            next_inspection_due(VehicleKind::Motorcycle, None, &list).map(|d| d.0),
            Some(date(2029, 2, 28))
        );
        // Transition : immatriculée en juin 2021 → en 2026, au plus tard 4 mois après le
        // 10 juin.
        assert_eq!(
            next_inspection_due(VehicleKind::Motorcycle, Some(date(2021, 6, 10)), &[]).map(|d| d.0),
            Some(date(2026, 10, 9))
        );
        // Plafond du 31 décembre.
        assert_eq!(
            next_inspection_due(VehicleKind::Motorcycle, Some(date(2020, 11, 20)), &[])
                .map(|d| d.0),
            Some(date(2026, 12, 31))
        );
    }

    #[test]
    fn pollution_check_of_vans() {
        // Exemple de la fiche F33353 : contrôle du 1er octobre 2025 → avant le 30 septembre 2026.
        let mut list = vec![ct(date(2025, 10, 1), InspectionResult::Pass)];
        let due = |kind, energy, list: &[Inspection]| next_pollution_due(kind, energy, None, list);
        let van = VehicleKind::Van;
        assert_eq!(
            due(van, Some(Energy::Diesel), &list),
            Some(date(2026, 9, 30))
        );
        assert_eq!(due(van, None, &list), Some(date(2026, 9, 30)));
        assert_eq!(due(van, Some(Energy::Electric), &list), None);
        assert_eq!(due(VehicleKind::Car, Some(Energy::Diesel), &list), None);
        assert_eq!(due(van, None, &[]), None);
        assert_eq!(
            next_pollution_due(van, Some(Energy::Diesel), Some(date(1979, 5, 1)), &list),
            None
        );

        // Fait : plus d'échéance, et celle du contrôle technique ne bouge pas.
        let mut pollution = ct(date(2026, 9, 2), InspectionResult::Fail);
        pollution.pollution = true;
        list.push(pollution.clone());
        assert_eq!(due(van, None, &list), Some(date(2026, 9, 30)));
        pollution.result = InspectionResult::Pass;
        list.push(pollution);
        assert_eq!(due(van, None, &list), None);
        assert_eq!(
            next_inspection_due(van, None, &list),
            Some((date(2027, 9, 30), DueSource::LastInspection))
        );
        // Contrôle technique suivant : le cycle repart.
        list.push(ct(date(2027, 9, 10), InspectionResult::Pass));
        assert_eq!(due(van, None, &list), Some(date(2028, 9, 9)));
    }

    #[test]
    fn trucks_yearly_and_trailers_none() {
        let list = [ct(date(2026, 2, 1), InspectionResult::Pass)];
        assert_eq!(
            next_inspection_due(VehicleKind::Truck, None, &list).map(|d| d.0),
            Some(date(2027, 1, 31))
        );
        // Bus : tous les 6 mois.
        assert_eq!(
            next_inspection_due(VehicleKind::Bus, None, &list).map(|d| d.0),
            Some(date(2026, 7, 31))
        );
        assert_eq!(next_inspection_due(VehicleKind::Trailer, None, &list), None);
        assert_eq!(next_inspection_due(VehicleKind::Car, None, &[]), None);
    }
}
