use jiff::civil::Date;

use crate::validate::{is_siv_plate, is_valid_vin};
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

    /// Position dans [`Self::ALL`] (l'interface s'en sert comme index de liste).
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Other)
    }
}

/// Énergie (rubrique P.3 de la carte grise, simplifiée).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Energy {
    Petrol,
    Diesel,
    Electric,
    Hybrid,
    PlugInHybrid,
    Lpg,
    Other,
}

impl Energy {
    pub const ALL: [Energy; 7] = [
        Self::Petrol,
        Self::Diesel,
        Self::Electric,
        Self::Hybrid,
        Self::PlugInHybrid,
        Self::Lpg,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Petrol => "petrol",
            Self::Diesel => "diesel",
            Self::Electric => "electric",
            Self::Hybrid => "hybrid",
            Self::PlugInHybrid => "plug_in_hybrid",
            Self::Lpg => "lpg",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Unité des compteurs du véhicule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DistanceUnit {
    #[default]
    Km,
    Miles,
}

impl DistanceUnit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Km => "km",
            Self::Miles => "mi",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "km" => Some(Self::Km),
            "mi" => Some(Self::Miles),
            _ => None,
        }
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
    pub energy: Option<Energy>,
    pub distance_unit: DistanceUnit,
    pub purchase_date: Option<Date>,
    pub purchase_price: Option<Cents>,
    pub purchase_km: Option<Km>,
    /// Loyer mensuel (LOA, LLD), à partir de la date d'achat.
    pub monthly_payment: Option<Cents>,
    /// Valeur actuelle estimée, tant que le véhicule n'est pas vendu.
    pub estimated_value: Option<Cents>,
    pub sale_date: Option<Date>,
    pub sale_price: Option<Cents>,
    /// Budget annuel que l'utilisateur ne veut pas dépasser.
    pub yearly_budget: Option<Cents>,
    /// Première mise en circulation (rubrique B de la carte grise).
    pub first_registration: Option<Date>,
    /// Pièce jointe affichée dans la liste des véhicules.
    pub main_photo_id: Option<i64>,
    pub archived: bool,
}

/// Problème relevé sur une fiche véhicule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleIssue {
    /// Bloquant : le nom est obligatoire.
    EmptyName,
    /// Bloquant : un VIN saisi doit faire 17 caractères sans I, O ni Q.
    InvalidVin,
    /// Simple avertissement : les anciennes plaques (FNI) et étrangères restent acceptées.
    PlateNotSiv,
}

impl VehicleIssue {
    pub fn is_blocking(self) -> bool {
        !matches!(self, Self::PlateNotSiv)
    }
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
            energy: None,
            distance_unit: DistanceUnit::Km,
            purchase_date: None,
            purchase_price: None,
            purchase_km: None,
            monthly_payment: None,
            estimated_value: None,
            sale_date: None,
            sale_price: None,
            yearly_budget: None,
            first_registration: None,
            main_photo_id: None,
            archived: false,
        }
    }

    /// Contrôles de la fiche, du plus grave au moins grave.
    pub fn issues(&self) -> Vec<VehicleIssue> {
        let mut out = Vec::new();
        if self.name.trim().is_empty() {
            out.push(VehicleIssue::EmptyName);
        }
        if self.vin.as_deref().is_some_and(|v| !is_valid_vin(v)) {
            out.push(VehicleIssue::InvalidVin);
        }
        if self.plate.as_deref().is_some_and(|p| !is_siv_plate(p)) {
            out.push(VehicleIssue::PlateNotSiv);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_round_trips_through_text() {
        for k in VehicleKind::ALL {
            assert_eq!(VehicleKind::parse(k.as_str()), Some(k));
            assert_eq!(VehicleKind::from_index(k.index()), k);
        }
        assert_eq!(VehicleKind::parse("tank"), None);
        for e in Energy::ALL {
            assert_eq!(Energy::parse(e.as_str()), Some(e));
        }
        for u in [DistanceUnit::Km, DistanceUnit::Miles] {
            assert_eq!(DistanceUnit::parse(u.as_str()), Some(u));
        }
    }

    #[test]
    fn issues_separate_blocking_from_warnings() {
        let mut v = Vehicle::new(VehicleKind::Car, "  ");
        v.vin = Some("TROPCOURT".into());
        v.plate = Some("1234 AB 75".into());
        let issues = v.issues();
        assert_eq!(
            issues,
            [
                VehicleIssue::EmptyName,
                VehicleIssue::InvalidVin,
                VehicleIssue::PlateNotSiv
            ]
        );
        assert!(!VehicleIssue::PlateNotSiv.is_blocking());

        let mut ok = Vehicle::new(VehicleKind::Car, "Clio");
        ok.plate = Some("AB-123-CD".into());
        ok.vin = Some("VF1RFB00X61234567".into());
        assert!(ok.issues().is_empty());
    }
}
