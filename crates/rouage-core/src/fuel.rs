//! Pleins de carburant et recharges : saisie et consommation.
//!
//! La consommation se calcule entre deux pleins complets : quantité ajoutée depuis le précédent
//! plein complet (pleins partiels compris), divisée par la distance parcourue. Un plein partiel
//! seul ne donne pas de consommation.

use jiff::civil::Date;

use crate::{Cents, Km};

/// Unité de la quantité : litres de carburant ou kWh de recharge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FuelUnit {
    #[default]
    Litre,
    Kwh,
}

impl FuelUnit {
    pub const ALL: [FuelUnit; 2] = [Self::Litre, Self::Kwh];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Litre => "l",
            Self::Kwh => "kwh",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.as_str() == s)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|u| *u == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FuelEntry {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    pub date: Date,
    pub km: Km,
    /// Litres ou kWh.
    pub quantity: f64,
    pub unit: FuelUnit,
    /// Montant payé.
    pub price: Option<Cents>,
    /// Réservoir rempli (ou batterie chargée) jusqu'au bout.
    pub full_tank: bool,
    pub station: Option<String>,
}

impl FuelEntry {
    pub fn new(vehicle_id: i64, date: Date, km: Km, quantity: f64) -> Self {
        Self {
            id: None,
            vehicle_id,
            date,
            km,
            quantity,
            unit: FuelUnit::Litre,
            price: None,
            full_tank: true,
            station: None,
        }
    }

    /// Prix au litre (ou au kWh), en centimes.
    pub fn unit_price(&self) -> Option<f64> {
        let p = self.price?;
        (self.quantity > 0.0).then(|| p as f64 / self.quantity)
    }
}

/// Consommation et coûts d'un ensemble de pleins.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FuelSummary {
    /// Consommation (par 100 km) arrivée à chaque plein, dans l'ordre des pleins donnés ; `None`
    /// pour un plein partiel ou sans plein complet précédent.
    pub consumption: Vec<Option<f64>>,
    /// Consommation moyenne sur toutes les périodes mesurables.
    pub average: Option<f64>,
    /// Total payé.
    pub total_cost: Cents,
    /// Quantité totale.
    pub total_quantity: f64,
    /// Coût moyen aux 100 km, sur les périodes mesurables qui ont un prix.
    pub cost_per_100km: Option<f64>,
    /// Distance couverte par les pleins (du premier au dernier relevé).
    pub distance: Km,
}

/// Calcule la consommation de pleins d'une même unité. L'ordre de `entries` est conservé dans
/// `consumption` ; le calcul suit l'ordre du compteur.
pub fn summarize(entries: &[FuelEntry]) -> FuelSummary {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|&i| (entries[i].km, entries[i].date, entries[i].id));

    let mut consumption = vec![None; entries.len()];
    let mut last_full: Option<Km> = None;
    let (mut acc_qty, mut acc_cost, mut acc_priced) = (0.0, 0i64, true);
    let (mut seg_qty, mut seg_dist) = (0.0, 0u64);
    let (mut cost_sum, mut cost_dist) = (0i64, 0u64);

    for &i in &order {
        let e = &entries[i];
        if let Some(start) = last_full {
            acc_qty += e.quantity;
            match e.price {
                Some(p) => acc_cost += p,
                None => acc_priced = false,
            }
            if e.full_tank {
                let dist = e.km.saturating_sub(start);
                if dist > 0 {
                    consumption[i] = Some(acc_qty / f64::from(dist) * 100.0);
                    seg_qty += acc_qty;
                    seg_dist += u64::from(dist);
                    if acc_priced {
                        cost_sum += acc_cost;
                        cost_dist += u64::from(dist);
                    }
                }
                last_full = Some(e.km);
                (acc_qty, acc_cost, acc_priced) = (0.0, 0, true);
            }
        } else if e.full_tank {
            last_full = Some(e.km);
        }
    }

    let first = order.first().map(|&i| entries[i].km);
    let last = order.last().map(|&i| entries[i].km);
    FuelSummary {
        consumption,
        average: (seg_dist > 0).then(|| seg_qty / seg_dist as f64 * 100.0),
        total_cost: entries.iter().filter_map(|e| e.price).sum(),
        total_quantity: entries.iter().map(|e| e.quantity).sum(),
        cost_per_100km: (cost_dist > 0).then(|| cost_sum as f64 / cost_dist as f64 * 100.0),
        distance: match (first, last) {
            (Some(a), Some(b)) => b.saturating_sub(a),
            _ => 0,
        },
    }
}

/// Lit une quantité saisie (« 42,5 », « 42.50 ») ; vide : `Ok(None)`.
pub fn parse_quantity(raw: &str) -> Result<Option<f64>, crate::input::InvalidInput> {
    let s = raw.trim().replace(',', ".").replace(' ', "");
    if s.is_empty() {
        return Ok(None);
    }
    match s.parse::<f64>() {
        Ok(q) if q > 0.0 && q < 100_000.0 && q.is_finite() => Ok(Some(q)),
        _ => Err(crate::input::InvalidInput),
    }
}

/// « 42,5 » ; deux décimales au plus, sans zéros inutiles.
pub fn format_quantity(q: f64) -> String {
    let s = format!("{q:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    crate::input::decimal(s.to_string())
}

/// « 6,4 » (une décimale), pour une consommation.
pub fn format_consumption(c: f64) -> String {
    crate::input::decimal(format!("{c:.1}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn e(day: i8, km: Km, qty: f64, price: Option<Cents>, full: bool) -> FuelEntry {
        let mut f = FuelEntry::new(1, date(2026, 1, day), km, qty);
        f.price = price;
        f.full_tank = full;
        f
    }

    #[test]
    fn full_to_full() {
        let list = vec![
            e(1, 10_000, 40.0, Some(7_000), true),
            e(8, 10_300, 15.0, Some(2_700), false),
            e(15, 10_800, 33.0, Some(5_900), true),
            e(22, 11_400, 36.0, Some(6_300), true),
        ];
        let s = summarize(&list);
        assert_eq!(s.consumption[0], None);
        assert_eq!(s.consumption[1], None);
        assert!((s.consumption[2].unwrap() - 6.0).abs() < 1e-9); // 48 l / 800 km
        assert!((s.consumption[3].unwrap() - 6.0).abs() < 1e-9); // 36 l / 600 km
        assert!((s.average.unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(s.total_cost, 21_900);
        assert_eq!(s.distance, 1_400);
        // (2700 + 5900 + 6300) centimes / 1400 km × 100
        assert!((s.cost_per_100km.unwrap() - 14_900.0 / 1_400.0 * 100.0).abs() < 1e-6);
    }

    #[test]
    fn order_of_input_is_kept() {
        let list = vec![
            e(22, 11_000, 50.0, None, true),
            e(1, 10_000, 40.0, None, true),
        ];
        let s = summarize(&list);
        assert!((s.consumption[0].unwrap() - 5.0).abs() < 1e-9);
        assert_eq!(s.consumption[1], None);
        assert_eq!(s.cost_per_100km, None);
    }

    #[test]
    fn nothing_measurable() {
        let s = summarize(&[e(1, 10_000, 20.0, None, false)]);
        assert_eq!(s.average, None);
        assert_eq!(summarize(&[]).distance, 0);
    }

    #[test]
    fn quantities() {
        assert_eq!(parse_quantity("42,5"), Ok(Some(42.5)));
        assert_eq!(parse_quantity(" "), Ok(None));
        assert!(parse_quantity("-3").is_err());
        assert!(parse_quantity("abc").is_err());
        assert_eq!(format_quantity(42.5), "42,5");
        assert_eq!(format_quantity(40.0), "40");
        assert_eq!(format_quantity(12.345), "12,35");
        assert_eq!(format_consumption(6.04), "6,0");
    }
}
