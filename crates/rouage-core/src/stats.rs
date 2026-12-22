//! Statistiques de dépenses : par mois, par poste, par année, coût au kilomètre ; courbe du
//! compteur et ses graduations.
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

/// Dépenses déjà faites : rien après `today`. La prime d'assurance, répartie jusqu'à la fin du
/// contrat, ne doit ni gonfler l'année en cours ni faire apparaître l'année suivante.
pub fn until(mut spends: Vec<Spend>, today: Date) -> Vec<Spend> {
    spends.retain(|s| s.date <= today);
    spends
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

/// Dépenses par poste, toutes dates confondues.
pub fn totals_by_category(spends: &[Spend]) -> [Cents; 6] {
    let mut out = [0; 6];
    for s in spends {
        out[s.category.index()] += s.amount;
    }
    out
}

/// Total de chaque année, la plus récente d'abord.
pub fn year_totals(spends: &[Spend]) -> Vec<(i16, Cents)> {
    years(spends)
        .into_iter()
        .map(|y| {
            let t = spends
                .iter()
                .filter(|s| s.date.year() == y)
                .map(|s| s.amount)
                .sum();
            (y, t)
        })
        .collect()
}

/// Plus grosse dépense (la plus récente en cas d'égalité). La prime d'assurance, répartie par
/// mois, n'est pas une dépense unique : elle est écartée.
pub fn largest(spends: &[Spend]) -> Option<Spend> {
    spends
        .iter()
        .filter(|s| s.category != CostCategory::Insurance)
        .max_by_key(|s| (s.amount, s.date))
        .copied()
}

/// Variation en pour cent de `previous` à `current`, arrondie ; `None` sans base de comparaison.
pub fn change_percent(current: Cents, previous: Cents) -> Option<i64> {
    (previous > 0).then(|| {
        let p = (current - previous) as f64 * 100.0 / previous as f64;
        p.round() as i64
    })
}

/// Nombre de mois (au moins 1) entre deux dates, pour une moyenne mensuelle.
pub fn months_between(from: Date, to: Date) -> f64 {
    let days = (to - from).get_days().max(0);
    (f64::from(days + 1) / DAYS_PER_MONTH).max(1.0)
}

const DAYS_PER_YEAR: f64 = 365.2425;
const DAYS_PER_MONTH: f64 = DAYS_PER_YEAR / 12.0;

/// Points de la courbe du compteur : un par jour (le plus grand relevé du jour), dans l'ordre des
/// dates, précédés du kilométrage à l'achat s'il est plus ancien que le premier relevé. Le
/// compteur ne recule jamais : un relevé plus bas qu'un précédent est relevé à ce niveau.
pub fn km_series(readings: &[OdometerReading], purchase: Option<(Date, Km)>) -> Vec<(Date, Km)> {
    let mut sorted: Vec<(Date, Km)> = readings.iter().map(|r| (r.date, r.km)).collect();
    sorted.sort_unstable();
    let mut out: Vec<(Date, Km)> = Vec::with_capacity(sorted.len() + 1);
    if let Some((d, km)) = purchase
        && sorted.first().is_none_or(|(first, _)| d < *first)
    {
        out.push((d, km));
    }
    for (d, km) in sorted {
        let km = out.last().map_or(km, |(_, prev)| km.max(*prev));
        match out.last_mut() {
            Some(last) if last.0 == d => last.1 = km,
            _ => out.push((d, km)),
        }
    }
    out
}

/// Distance moyenne par an sur la courbe du compteur. Il faut au moins 30 jours d'écart entre
/// le premier et le dernier point, sinon la moyenne ne voudrait rien dire.
pub fn km_per_year(series: &[(Date, Km)]) -> Option<f64> {
    let (first, last) = (series.first()?, series.last()?);
    let days = (last.0 - first.0).get_days();
    let dist = last.1.checked_sub(first.1).filter(|d| *d > 0)?;
    (days >= 30).then(|| f64::from(dist) / f64::from(days) * DAYS_PER_YEAR)
}

/// Échelle verticale du graphique du compteur : bornes rondes et pas de 1, 2 ou 5 × 10ⁿ, pour
/// quatre intervalles environ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KmScale {
    pub min: Km,
    pub max: Km,
    pub step: Km,
}

pub fn km_scale(lo: Km, hi: Km) -> KmScale {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    // Écart minimal de 400 : une courbe plate (un seul relevé) reste lisible.
    let span = u64::from(hi - lo).max(400);
    let mut unit = 1u64;
    let step = 'found: loop {
        for m in [1, 2, 5] {
            if unit * m * 4 >= span {
                break 'found unit * m;
            }
        }
        unit *= 10;
    };
    let mut min = u64::from(lo) / step * step;
    let mut max = u64::from(hi).div_ceil(step) * step;
    if max == min {
        // Courbe plate : au milieu de l'échelle.
        min = min.saturating_sub(step);
        max += step;
    }
    let clamp = |v: u64| Km::try_from(v).unwrap_or(Km::MAX);
    KmScale {
        min: clamp(min),
        max: clamp(max),
        step: clamp(step),
    }
}

/// Graduation de l'axe du temps : le 1er janvier d'une année, ou le 1er d'un mois.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeTick {
    Year(Date),
    Month(Date),
}

impl TimeTick {
    pub fn date(self) -> Date {
        match self {
            Self::Year(d) | Self::Month(d) => d,
        }
    }
}

/// Graduations entre `from` et `to` (au plus `max`) : par année à partir de deux ans d'écart,
/// sinon par mois (tous les 1, 2, 3 ou 6 mois).
pub fn time_ticks(from: Date, to: Date, max: usize) -> Vec<TimeTick> {
    let max = max.max(1);
    if to <= from {
        return Vec::new();
    }
    if (to - from).get_days() >= 730 {
        let years: Vec<i16> = (from.year() + 1..=to.year()).collect();
        let every = years.len().div_ceil(max).max(1);
        return years
            .iter()
            .skip(years.len().saturating_sub(1) % every)
            .step_by(every)
            .filter_map(|y| Date::new(*y, 1, 1).ok())
            .map(TimeTick::Year)
            .collect();
    }
    let mut months = Vec::new();
    let mut d = from.first_of_month();
    if d < from {
        d = d.checked_add(1.month()).unwrap_or(d);
    }
    while d <= to {
        months.push(d);
        match d.checked_add(1.month()) {
            Ok(n) => d = n,
            Err(_) => break,
        }
    }
    let every = [1usize, 2, 3, 6, 12]
        .into_iter()
        .find(|e| months.len().div_ceil(*e) <= max)
        .unwrap_or(12);
    months
        .into_iter()
        .filter(|d| (usize::try_from(d.month() - 1).unwrap_or(0)) % every == 0)
        .map(|d| {
            if d.month() == 1 {
                TimeTick::Year(d)
            } else {
                TimeTick::Month(d)
            }
        })
        .collect()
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
    fn premium_of_coming_months_is_left_out() {
        let mut p = InsurancePolicy::new(1, date(2026, 12, 1));
        p.end_date = Some(date(2027, 11, 30));
        p.premium = Some(60_000);
        let spends = until(spread_premium(&p), date(2026, 12, 22));
        assert_eq!(years(&spends), [2026]);
        let spends = until(spread_premium(&p), date(2027, 1, 15));
        // Janvier seulement, pas les onze mois de 2027.
        assert_eq!(year_stats(&spends, 2027).total, 5_096);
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

    #[test]
    fn totals_years_largest_and_change() {
        let sp = |d, category, amount| Spend {
            date: d,
            category,
            amount,
        };
        let spends = [
            sp(date(2025, 4, 1), CostCategory::Maintenance, 30_000),
            sp(date(2026, 1, 1), CostCategory::Insurance, 50_000),
            sp(date(2026, 2, 1), CostCategory::Fuel, 7_000),
            sp(date(2026, 5, 1), CostCategory::Maintenance, 30_000),
        ];
        assert_eq!(year_totals(&spends), vec![(2026, 87_000), (2025, 30_000)]);
        let by = totals_by_category(&spends);
        assert_eq!(by[CostCategory::Maintenance.index()], 60_000);
        // L'assurance est écartée ; à montant égal, la plus récente.
        assert_eq!(largest(&spends).map(|s| s.date), Some(date(2026, 5, 1)));
        assert_eq!(change_percent(87_000, 30_000), Some(190));
        assert_eq!(change_percent(10, 0), None);
        assert!((months_between(date(2026, 1, 1), date(2026, 12, 31)) - 12.0).abs() < 0.01);
        assert_eq!(months_between(date(2026, 1, 1), date(2026, 1, 5)), 1.0);
    }

    #[test]
    fn km_series_merges_days_and_purchase() {
        let r = [
            reading(date(2026, 3, 1), 41_000),
            reading(date(2026, 1, 1), 40_000),
            reading(date(2026, 3, 1), 41_500),
            reading(date(2026, 6, 1), 41_200), // incohérent : ramené à 41 500
        ];
        let s = km_series(&r, Some((date(2025, 1, 1), 30_000)));
        assert_eq!(
            s,
            vec![
                (date(2025, 1, 1), 30_000),
                (date(2026, 1, 1), 40_000),
                (date(2026, 3, 1), 41_500),
                (date(2026, 6, 1), 41_500),
            ]
        );
        // Achat postérieur au premier relevé : ignoré.
        assert_eq!(km_series(&r, Some((date(2026, 2, 1), 1)))[0].1, 40_000);
        let y = km_per_year(&s).unwrap();
        assert!((y - 11_500.0 * 365.2425 / 516.0).abs() < 1.0);
        assert_eq!(km_per_year(&s[1..3]), Some(1_500.0 / 59.0 * 365.2425));
        assert_eq!(
            km_per_year(&[(date(2026, 1, 1), 1), (date(2026, 1, 9), 900)]),
            None
        );
    }

    #[test]
    fn km_scale_is_round() {
        assert_eq!(
            km_scale(41_200, 58_900),
            KmScale {
                min: 40_000,
                max: 60_000,
                step: 5_000
            }
        );
        assert_eq!(
            km_scale(12_000, 12_000),
            KmScale {
                min: 11_900,
                max: 12_100,
                step: 100
            }
        );
        let s = km_scale(0, 830);
        assert_eq!((s.min, s.max, s.step), (0, 1_000, 500));
    }

    #[test]
    fn time_ticks_by_year_or_month() {
        let y = time_ticks(date(2019, 5, 1), date(2026, 11, 1), 8);
        assert_eq!(y.len(), 7);
        assert_eq!(y[0], TimeTick::Year(date(2020, 1, 1)));
        let y = time_ticks(date(2006, 5, 1), date(2026, 11, 1), 6);
        assert!(y.len() <= 6);
        assert_eq!(y.last(), Some(&TimeTick::Year(date(2026, 1, 1))));
        let m = time_ticks(date(2026, 1, 15), date(2026, 12, 1), 12);
        assert_eq!(m.len(), 11);
        assert_eq!(m[0], TimeTick::Month(date(2026, 2, 1)));
        let m = time_ticks(date(2025, 3, 15), date(2026, 12, 1), 8);
        assert!(m.len() <= 8);
        assert!(m.contains(&TimeTick::Year(date(2026, 1, 1))));
        assert!(time_ticks(date(2026, 1, 1), date(2026, 1, 1), 5).is_empty());
    }
}
