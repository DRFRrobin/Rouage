//! Relevés de compteur : le kilométrage d'un véhicule ne recule jamais.

use jiff::civil::Date;

use crate::Km;

/// Origine d'un relevé. La valeur texte est celle stockée dans le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OdometerSource {
    Maintenance,
    Fuel,
    Inspection,
    Manual,
}

impl OdometerSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Maintenance => "maintenance",
            Self::Fuel => "fuel",
            Self::Inspection => "inspection",
            Self::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Maintenance,
            Self::Fuel,
            Self::Inspection,
            Self::Manual,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdometerReading {
    pub id: Option<i64>,
    pub date: Date,
    pub km: Km,
    pub source: OdometerSource,
}

/// Un nouveau relevé contredit l'historique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdometerConflict {
    /// Un relevé antérieur (ou du même jour) indique déjà plus.
    LowerThanEarlier { date: Date, km: Km },
    /// Un relevé postérieur indique moins.
    HigherThanLater { date: Date, km: Km },
}

/// Vérifie que `km` au `date` reste cohérent avec les relevés existants.
/// Le relevé `ignore_id` (celui qu'on modifie) n'est pas pris en compte.
pub fn check_reading(
    readings: &[OdometerReading],
    date: Date,
    km: Km,
    ignore_id: Option<i64>,
) -> Result<(), OdometerConflict> {
    let others = || {
        readings
            .iter()
            .filter(move |r| ignore_id.is_none() || r.id != ignore_id)
    };
    if let Some(r) = others()
        .filter(|r| r.date <= date && r.km > km)
        .max_by_key(|r| r.km)
    {
        return Err(OdometerConflict::LowerThanEarlier {
            date: r.date,
            km: r.km,
        });
    }
    if let Some(r) = others()
        .filter(|r| r.date > date && r.km < km)
        .min_by_key(|r| r.km)
    {
        return Err(OdometerConflict::HigherThanLater {
            date: r.date,
            km: r.km,
        });
    }
    Ok(())
}

/// Kilométrage actuel : le plus grand relevé connu (ou le km à l'achat à défaut).
pub fn current_km(readings: &[OdometerReading], purchase_km: Option<Km>) -> Option<Km> {
    readings.iter().map(|r| r.km).chain(purchase_km).max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn r(id: i64, d: Date, km: Km) -> OdometerReading {
        OdometerReading {
            id: Some(id),
            date: d,
            km,
            source: OdometerSource::Manual,
        }
    }

    #[test]
    fn km_cannot_go_backwards() {
        let h = [
            r(1, date(2025, 1, 10), 50_000),
            r(2, date(2025, 6, 1), 58_000),
        ];
        assert_eq!(check_reading(&h, date(2025, 3, 1), 53_000, None), Ok(()));
        assert_eq!(check_reading(&h, date(2025, 7, 1), 58_000, None), Ok(()));
        assert_eq!(
            check_reading(&h, date(2025, 7, 1), 57_000, None),
            Err(OdometerConflict::LowerThanEarlier {
                date: date(2025, 6, 1),
                km: 58_000
            })
        );
        assert_eq!(
            check_reading(&h, date(2025, 3, 1), 60_000, None),
            Err(OdometerConflict::HigherThanLater {
                date: date(2025, 6, 1),
                km: 58_000
            })
        );
        // Corriger le relevé 2 vers le bas ne se compare pas à lui-même.
        assert_eq!(check_reading(&h, date(2025, 6, 1), 56_000, Some(2)), Ok(()));
    }

    #[test]
    fn current_km_uses_highest_reading() {
        assert_eq!(current_km(&[], None), None);
        assert_eq!(current_km(&[], Some(12)), Some(12));
        let h = [
            r(1, date(2025, 1, 10), 50_000),
            r(2, date(2025, 6, 1), 58_000),
        ];
        assert_eq!(current_km(&h, Some(10_000)), Some(58_000));
    }

    #[test]
    fn source_round_trips() {
        for s in [
            OdometerSource::Maintenance,
            OdometerSource::Fuel,
            OdometerSource::Inspection,
            OdometerSource::Manual,
        ] {
            assert_eq!(OdometerSource::parse(s.as_str()), Some(s));
        }
    }
}
