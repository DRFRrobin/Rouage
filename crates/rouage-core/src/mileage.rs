//! Barème kilométrique fiscal français, pour estimer les frais des trajets professionnels.
//!
//! Barème 2026 (revenus 2025), identique à celui de 2025 :
//! <https://www.legifiscal.fr/reperes-fiscaux/bareme-kilometrique-fiscal.html>.
//! Un véhicule électrique bénéficie d'une majoration de 20 %.

use crate::{Cents, VehicleKind};

/// Année du dernier barème connu.
pub const SCALE_YEAR: i16 = 2026;

/// Une ligne du barème : trois tranches de distance annuelle. Taux en millièmes d'euro par
/// kilomètre, part fixe en euros.
struct Rate {
    /// Fins des deux premières tranches.
    limits: (i64, i64),
    low: i64,
    middle: (i64, i64),
    high: i64,
}

const fn car(low: i64, middle: (i64, i64), high: i64) -> Rate {
    Rate {
        limits: (5_000, 20_000),
        low,
        middle,
        high,
    }
}

const fn bike(low: i64, middle: (i64, i64), high: i64) -> Rate {
    Rate {
        limits: (3_000, 6_000),
        low,
        middle,
        high,
    }
}

/// Voitures : 3 CV et moins, 4, 5, 6, 7 CV et plus.
const CARS: [Rate; 5] = [
    car(529, (316, 1_065), 370),
    car(606, (340, 1_330), 407),
    car(636, (357, 1_395), 427),
    car(665, (374, 1_457), 447),
    car(697, (394, 1_515), 470),
];

/// Motos : 1 ou 2 CV, 3 à 5 CV, plus de 5 CV.
const BIKES: [Rate; 3] = [
    bike(395, (99, 891), 248),
    bike(468, (82, 1_158), 275),
    bike(606, (79, 1_583), 343),
];

/// Le barème couvre-t-il ce type de véhicule ? (Pas les camions, bus ni remorques.)
pub fn is_covered(kind: VehicleKind) -> bool {
    matches!(
        kind,
        VehicleKind::Car | VehicleKind::Van | VehicleKind::Motorcycle
    )
}

/// Montant pour `distance` kilomètres parcourus dans l'année avec un véhicule de `power` chevaux
/// fiscaux.
pub fn allowance(kind: VehicleKind, power: u32, electric: bool, distance: i64) -> Option<Cents> {
    if !is_covered(kind) || power == 0 || distance < 0 {
        return None;
    }
    let rate = if kind == VehicleKind::Motorcycle {
        &BIKES[match power {
            1 | 2 => 0,
            3..=5 => 1,
            _ => 2,
        }]
    } else {
        &CARS[(power.clamp(3, 7) - 3) as usize]
    };
    // En millièmes d'euro.
    let amount = if distance <= rate.limits.0 {
        distance * rate.low
    } else if distance <= rate.limits.1 {
        distance * rate.middle.0 + rate.middle.1 * 1_000
    } else {
        distance * rate.high
    };
    let amount = if electric { amount * 12 / 10 } else { amount };
    Some((amount + 5) / 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn car_brackets() {
        let car = |cv, km| allowance(VehicleKind::Car, cv, false, km).unwrap();
        // 4 000 km en 6 CV : 4 000 × 0,665.
        assert_eq!(car(6, 4_000), 266_000);
        // 6 000 km en 5 CV : 6 000 × 0,357 + 1 395.
        assert_eq!(car(5, 6_000), 353_700);
        // 22 000 km en 7 CV : 22 000 × 0,470.
        assert_eq!(car(7, 22_000), 1_034_000);
        assert_eq!(car(1, 1_000), car(3, 1_000));
        assert_eq!(car(12, 1_000), car(7, 1_000));
    }

    #[test]
    fn bikes_electric_and_uncovered() {
        assert_eq!(
            allowance(VehicleKind::Motorcycle, 2, false, 5_000),
            Some(138_600)
        );
        assert_eq!(allowance(VehicleKind::Car, 4, true, 1_000), Some(72_720));
        assert_eq!(allowance(VehicleKind::Truck, 20, false, 1_000), None);
        assert_eq!(allowance(VehicleKind::Car, 0, false, 1_000), None);
        assert_eq!(allowance(VehicleKind::Car, 5, false, 0), Some(0));
    }
}
