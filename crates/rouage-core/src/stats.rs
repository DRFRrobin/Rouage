//! Statistiques de dépenses : par mois, par poste, coût au kilomètre.
//!
//! Chaque dépense datée (entretien, contrôle, plein, amende, autre frais) compte le jour où elle
//! est payée. La prime d'assurance, annuelle, est répartie au prorata des jours couverts sur
//! chaque mois du contrat, pour ne pas faire un pic le mois de l'échéance.

use jiff::ToSpan;
use jiff::civil::Date;

use crate::{Cents, InsurancePolicy, Km, OdometerReading};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CostCategory {
    Maintenance,
    Inspection,
    Fuel,
    Insurance,
    Fines,
    Other,
}

impl CostCategory {
    pub const ALL: [CostCategory; 6] = [
        Self::Maintenance,
        Self::Inspection,
        Self::Fuel,
        Self::Insurance,
        Self::Fines,
        Self::Other,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }
}

/// Une dépense datée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spend {
    pub date: Date,
    pub category: CostCategory,
    pub amount: Cents,
}

/// Répartit la prime d'un contrat sur les mois couverts (au prorata des jours). Sans date de
/// fin, le contrat est compté sur un an.
pub fn spread_premium(p: &InsurancePolicy) -> Vec<Spend> {
    let Some(premium) = p.premium.filter(|v| *v > 0) else {
        return Vec::new();
    };
    let end = p.end_date.unwrap_or_else(|| {
        p.start_date
            .checked_add(1.year())
            .and_then(|d| d.yesterday())
            .unwrap_or(p.start_date)
    });
    if end < p.start_date {
        return vec![Spend {
            date: p.start_date,
            category: CostCategory::Insurance,
            amount: premium,
        }];
    }
    let total_days = i64::from((end - p.start_date).get_days()) + 1;
    let mut out = Vec::new();
    let mut cursor = p.start_date;
    let mut allotted: Cents = 0;
    let mut days_done: i64 = 0;
    while cursor <= end {
        let month_end = cursor.last_of_month();
        let chunk_end = month_end.min(end);
        days_done += i64::from((chunk_end - cursor).get_days()) + 1;
        // Cumul arrondi : la somme des parts égale exactement la prime.
        let cumulative = premium * days_done / total_days;
        out.push(Spend {
            date: cursor,
            category: CostCategory::Insurance,
            amount: cumulative - allotted,
        });
        allotted = cumulative;
        match chunk_end.tomorrow() {
            Ok(d) => cursor = d,
            Err(_) => break,
        }
    }
    out
}

/// Dépenses d'une année : par mois et par poste.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YearStats {
    pub months: [Cents; 12],
    pub by_category: [Cents; 6],
    pub total: Cents,
}

pub fn year_stats(spends: &[Spend], year: i16) -> YearStats {
    let mut s = YearStats::default();
    for sp in spends.iter().filter(|s| s.date.year() == year) {
        s.months[usize::try_from(sp.date.month() - 1).unwrap_or(0)] += sp.amount;
        s.by_category[sp.category.index()] += sp.amount;
        s.total += sp.amount;
    }
    s
}

/// Années où il y a eu des dépenses, la plus récente d'abord.
pub fn years(spends: &[Spend]) -> Vec<i16> {
    let mut y: Vec<i16> = spends.iter().map(|s| s.date.year()).collect();
    y.sort_unstable_by(|a, b| b.cmp(a));
    y.dedup();
    y
}

/// Distance parcourue pendant l'année, d'après les relevés du compteur : du dernier relevé avant
/// le 1er janvier (ou du premier de l'année) au dernier relevé de l'année.
pub fn distance_in_year(readings: &[OdometerReading], year: i16) -> Option<Km> {
    let before = readings
        .iter()
        .filter(|r| r.date.year() < year)
        .max_by_key(|r| (r.date, r.km))
        .map(|r| r.km);
    let in_year: Vec<&OdometerReading> =
        readings.iter().filter(|r| r.date.year() == year).collect();
    let last = in_year.iter().max_by_key(|r| (r.date, r.km))?.km;
    let first = before.or_else(|| in_year.iter().min_by_key(|r| (r.date, r.km)).map(|r| r.km))?;
    last.checked_sub(first).filter(|d| *d > 0)
}

/// Coût au kilomètre, en centimes (arrondi).
pub fn cost_per_km(total: Cents, distance: Km) -> Option<Cents> {
    (distance > 0).then(|| (total + i64::from(distance) / 2) / i64::from(distance))
}

/// Coût aux 100 km, en centimes.
pub fn cost_per_100km(total: Cents, distance: Km) -> Option<Cents> {
    (distance > 0).then(|| (total * 100 + i64::from(distance) / 2) / i64::from(distance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OdometerSource;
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
    fn premium_is_spread_by_days() {
        let mut p = InsurancePolicy::new(1, date(2026, 7, 1));
        p.end_date = Some(date(2027, 6, 30));
        p.premium = Some(36_500);
        let parts = spread_premium(&p);
        assert_eq!(parts.len(), 12);
        assert_eq!(parts.iter().map(|s| s.amount).sum::<Cents>(), 36_500);
        // Juillet : 31 jours sur 365.
        assert_eq!(parts[0].amount, 3_100);
        let s = year_stats(&parts, 2026);
        assert_eq!(s.total, 36_500 * 184 / 365);
    }

    #[test]
    fn months_categories_and_years() {
        let spends = [
            Spend {
                date: date(2026, 1, 10),
                category: CostCategory::Fuel,
                amount: 6_000,
            },
            Spend {
                date: date(2026, 1, 25),
                category: CostCategory::Fuel,
                amount: 5_000,
            },
            Spend {
                date: date(2026, 3, 2),
                category: CostCategory::Maintenance,
                amount: 20_000,
            },
            Spend {
                date: date(2025, 12, 2),
                category: CostCategory::Fines,
                amount: 3_500,
            },
        ];
        let s = year_stats(&spends, 2026);
        assert_eq!(s.months[0], 11_000);
        assert_eq!(s.months[2], 20_000);
        assert_eq!(s.by_category[CostCategory::Fuel.index()], 11_000);
        assert_eq!(s.total, 31_000);
        assert_eq!(years(&spends), vec![2026, 2025]);
    }

    #[test]
    fn distance_and_cost_per_km() {
        let r = [
            reading(date(2025, 11, 2), 40_000),
            reading(date(2026, 2, 1), 41_000),
            reading(date(2026, 11, 30), 52_000),
        ];
        assert_eq!(distance_in_year(&r, 2026), Some(12_000));
        assert_eq!(distance_in_year(&r, 2025), None);
        assert_eq!(cost_per_km(240_000, 12_000), Some(20));
        assert_eq!(cost_per_100km(240_000, 12_000), Some(2_000));
    }
}
