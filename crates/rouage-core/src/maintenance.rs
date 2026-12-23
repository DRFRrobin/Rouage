//! Entretiens : une intervention datée (révision, réparation…) et ses lignes de détail.

use jiff::civil::Date;

use crate::{Cents, Km};

/// Nature de l'intervention. La valeur texte est celle stockée dans le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaintenanceKind {
    /// Révision constructeur ou entretien périodique.
    Service,
    Repair,
    Tires,
    Bodywork,
    Other,
}

impl MaintenanceKind {
    pub const ALL: [MaintenanceKind; 5] = [
        Self::Service,
        Self::Repair,
        Self::Tires,
        Self::Bodywork,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Service => "service",
            Self::Repair => "repair",
            Self::Tires => "tires",
            Self::Bodywork => "bodywork",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Other)
    }
}

/// Catégorie d'une ligne d'entretien ; c'est elle que les alertes suivront (« dernière vidange »).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemCategory {
    OilChange,
    OilFilter,
    AirFilter,
    CabinFilter,
    FuelFilter,
    SparkPlugs,
    Brakes,
    BrakeFluid,
    Coolant,
    TimingBelt,
    Tires,
    Battery,
    Other,
}

impl ItemCategory {
    pub const ALL: [ItemCategory; 13] = [
        Self::OilChange,
        Self::OilFilter,
        Self::AirFilter,
        Self::CabinFilter,
        Self::FuelFilter,
        Self::SparkPlugs,
        Self::Brakes,
        Self::BrakeFluid,
        Self::Coolant,
        Self::TimingBelt,
        Self::Tires,
        Self::Battery,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OilChange => "oil_change",
            Self::OilFilter => "oil_filter",
            Self::AirFilter => "air_filter",
            Self::CabinFilter => "cabin_filter",
            Self::FuelFilter => "fuel_filter",
            Self::SparkPlugs => "spark_plugs",
            Self::Brakes => "brakes",
            Self::BrakeFluid => "brake_fluid",
            Self::Coolant => "coolant",
            Self::TimingBelt => "timing_belt",
            Self::Tires => "tires",
            Self::Battery => "battery",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Other)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaintenanceItem {
    pub category: ItemCategory,
    /// Référence ou description de la pièce (« Huile 5W30 »).
    pub part: Option<String>,
    pub quantity: Option<f64>,
    pub price: Option<Cents>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Maintenance {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    pub date: Date,
    pub km: Option<Km>,
    /// Garage (table `provider`).
    pub provider_id: Option<i64>,
    pub kind: MaintenanceKind,
    /// Prix total TTC ; à défaut, la somme des lignes.
    pub total_price: Option<Cents>,
    /// Facture jointe (table `attachment`).
    pub invoice_id: Option<i64>,
    pub notes: Option<String>,
    pub items: Vec<MaintenanceItem>,
}

impl Maintenance {
    pub fn new(vehicle_id: i64, date: Date, kind: MaintenanceKind) -> Self {
        Self {
            id: None,
            vehicle_id,
            date,
            km: None,
            provider_id: None,
            kind,
            total_price: None,
            invoice_id: None,
            notes: None,
            items: Vec::new(),
        }
    }

    /// Prix affiché : le total saisi, sinon la somme des lignes chiffrées.
    pub fn effective_total(&self) -> Option<Cents> {
        self.total_price.or_else(|| {
            let prices: Vec<Cents> = self.items.iter().filter_map(|i| i.price).collect();
            (!prices.is_empty()).then(|| prices.iter().sum())
        })
    }

    /// Recherche plein texte simple (sans accents ni casse) dans les notes, les pièces
    /// et le nom du garage fourni par l'appelant.
    pub fn matches(&self, query: &str, provider_name: Option<&str>) -> bool {
        let q = fold(query);
        if q.is_empty() {
            return true;
        }
        let mut haystack = String::new();
        for s in [self.notes.as_deref(), provider_name].into_iter().flatten() {
            haystack.push_str(&fold(s));
            haystack.push(' ');
        }
        for it in &self.items {
            if let Some(p) = &it.part {
                haystack.push_str(&fold(p));
                haystack.push(' ');
            }
        }
        q.split_whitespace().all(|w| haystack.contains(w))
    }
}

/// Minuscules sans accents, pour comparer « Vidange » et « vidange », « frein » et « Freïn ».
/// L'espace insécable des nombres devient un espace simple.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ÿ' => 'y',
            '\u{a0}' | '\u{202f}' => ' ',
            'œ' => {
                out.push('o');
                'e'
            }
            'æ' => {
                out.push('a');
                'e'
            }
            c => c,
        };
        out.push(plain);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn item(category: ItemCategory, part: &str, price: Option<Cents>) -> MaintenanceItem {
        MaintenanceItem {
            category,
            part: Some(part.into()),
            quantity: None,
            price,
        }
    }

    #[test]
    fn enums_round_trip() {
        for k in MaintenanceKind::ALL {
            assert_eq!(MaintenanceKind::parse(k.as_str()), Some(k));
            assert_eq!(MaintenanceKind::from_index(k.index()), k);
        }
        for c in ItemCategory::ALL {
            assert_eq!(ItemCategory::parse(c.as_str()), Some(c));
            assert_eq!(ItemCategory::from_index(c.index()), c);
        }
    }

    #[test]
    fn total_falls_back_to_items() {
        let mut m = Maintenance::new(1, date(2026, 3, 1), MaintenanceKind::Service);
        assert_eq!(m.effective_total(), None);
        m.items
            .push(item(ItemCategory::OilChange, "Huile 5W30", Some(4500)));
        m.items
            .push(item(ItemCategory::OilFilter, "Filtre", Some(1200)));
        m.items
            .push(item(ItemCategory::Other, "Main d'œuvre", None));
        assert_eq!(m.effective_total(), Some(5700));
        m.total_price = Some(9900);
        assert_eq!(m.effective_total(), Some(9900));
    }

    #[test]
    fn search_ignores_case_and_accents() {
        let mut m = Maintenance::new(1, date(2026, 3, 1), MaintenanceKind::Repair);
        m.notes = Some("Plaquettes avant usées".into());
        m.items
            .push(item(ItemCategory::Brakes, "Disques Brembo", None));
        assert!(m.matches("", None));
        assert!(m.matches("USEES brembo", None));
        assert!(m.matches("garage martin", Some("Garage Martin")));
        assert!(!m.matches("vidange", None));
    }
}
