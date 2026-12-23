//! Coût total de possession : ce qu'un véhicule coûte vraiment, une fois comptés l'argent perdu
//! entre l'achat et la revente, et les loyers.

use jiff::civil::Date;

use crate::stats::{Spend, months_between};
use crate::{Cents, Vehicle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ownership {
    /// Dépenses courantes : entretien, carburant, assurance, frais…
    pub running: Cents,
    /// Prix d'achat moins prix de revente (ou valeur estimée) ; négatif si le véhicule a pris de
    /// la valeur. `None` tant que l'un des deux manque.
    pub depreciation: Option<Cents>,
    /// Loyers versés (LOA, LLD).
    pub rent: Cents,
    pub total: Cents,
    pub per_month: Cents,
}

/// Nombre de loyers versés du `from` au `to` compris : un le premier jour, puis un par mois.
fn payments(from: Date, to: Date) -> i64 {
    if to < from {
        return 0;
    }
    let months = (i64::from(to.year()) - i64::from(from.year())) * 12 + i64::from(to.month())
        - i64::from(from.month());
    // Un contrat du 31 est payé le dernier jour d'un mois plus court.
    let due = from.day().min(to.days_in_month());
    if to.day() >= due { months + 1 } else { months }
}

/// Bilan au jour de la vente, sinon à `today`. `None` si rien n'est connu.
pub fn ownership(v: &Vehicle, spends: &[Spend], today: Date) -> Option<Ownership> {
    let end = v.sale_date.filter(|d| *d <= today).unwrap_or(today);
    let running = spends
        .iter()
        .filter(|s| s.date <= end)
        .map(|s| s.amount)
        .sum();
    let value = v.sale_price.or(v.estimated_value);
    let depreciation = v
        .purchase_price
        .zip(value)
        .map(|(bought, now)| bought - now);
    let first_spend = spends.iter().map(|s| s.date).min();
    let start = v.purchase_date.or(first_spend);
    let rent = v
        .monthly_payment
        .zip(v.purchase_date)
        .map_or(0, |(p, from)| p * payments(from, end));
    if running == 0 && depreciation.is_none() && rent == 0 {
        return None;
    }
    let total = running + depreciation.unwrap_or(0) + rent;
    let months = start.map_or(1.0, |s| months_between(s, end));
    Some(Ownership {
        running,
        depreciation,
        rent,
        total,
        per_month: (total as f64 / months).round() as Cents,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::VehicleKind;
    use crate::stats::CostCategory;

    fn spend(d: Date, amount: Cents) -> Spend {
        Spend {
            date: d,
            category: CostCategory::Fuel,
            amount,
        }
    }

    #[test]
    fn sold_vehicle() {
        let mut v = Vehicle::new(VehicleKind::Car, "Clio");
        v.purchase_date = Some(date(2024, 1, 1));
        v.purchase_price = Some(1_000_000);
        v.estimated_value = Some(900_000);
        v.sale_date = Some(date(2025, 12, 31));
        v.sale_price = Some(700_000);
        let spends = [
            spend(date(2024, 6, 1), 100_000),
            // Après la vente : pas compté.
            spend(date(2026, 2, 1), 5_000),
        ];
        let o = ownership(&v, &spends, date(2026, 12, 22)).unwrap();
        assert_eq!(o.depreciation, Some(300_000));
        assert_eq!((o.running, o.total), (100_000, 400_000));
        // Deux ans.
        assert!((o.per_month - 400_000 / 24).abs() < 50, "{}", o.per_month);
    }

    #[test]
    fn leased_vehicle() {
        let mut v = Vehicle::new(VehicleKind::Car, "Zoé");
        v.purchase_date = Some(date(2026, 1, 31));
        v.monthly_payment = Some(25_000);
        // 31 janvier, 28 février, 31 mars.
        assert_eq!(payments(date(2026, 1, 31), date(2026, 3, 31)), 3);
        assert_eq!(payments(date(2026, 1, 31), date(2026, 2, 28)), 2);
        assert_eq!(payments(date(2026, 1, 31), date(2026, 3, 30)), 2);
        assert_eq!(payments(date(2026, 1, 31), date(2026, 1, 1)), 0);
        let o = ownership(&v, &[], date(2026, 3, 31)).unwrap();
        assert_eq!((o.rent, o.total, o.depreciation), (75_000, 75_000, None));
    }

    #[test]
    fn nothing_known() {
        let v = Vehicle::new(VehicleKind::Car, "Clio");
        assert_eq!(ownership(&v, &[], date(2026, 1, 1)), None);
    }
}
