use jiff::civil::Date;

use crate::{Cents, Km};

/// Type de véhicule. La valeur texte est celle stockée dans le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleKind {
    Car,
    Motorcycle,
    Van,
    Truck,
    Bus,
    Trailer,
    Other,
}

impl VehicleKind {
    pub const ALL: [VehicleKind; 7] = [
        Self::Car,
        Self::Motorcycle,
        Self::Van,
        Self::Truck,
        Self::Bus,
        Self::Trailer,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Car => "car",
            Self::Motorcycle => "motorcycle",
            Self::Van => "van",
            Self::Truck => "truck",
            Self::Bus => "bus",
            Self::Trailer => "trailer",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Vehicle {
    pub id: Option<i64>,
    pub kind: VehicleKind,
    /// Nom choisi par l'utilisateur (« La Clio de Julie »).
    pub name: String,
    pub make: Option<String>,
    pub model: Option<String>,
    pub plate: Option<String>,
    pub vin: Option<String>,
    pub purchase_date: Option<Date>,
    pub purchase_price: Option<Cents>,
    pub purchase_km: Option<Km>,
    pub archived: bool,
}

impl Vehicle {
    pub fn new(kind: VehicleKind, name: impl Into<String>) -> Self {
        Self {
            id: None,
            kind,
            name: name.into(),
            make: None,
            model: None,
            plate: None,
            vin: None,
            purchase_date: None,
            purchase_price: None,
            purchase_km: None,
            archived: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_round_trips_through_text() {
        for k in VehicleKind::ALL {
            assert_eq!(VehicleKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(VehicleKind::parse("tank"), None);
    }
}
