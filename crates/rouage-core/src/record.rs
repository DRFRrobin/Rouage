//! Fiches simples, toutes construites sur le même modèle : une liste de champs, un document joint.
//! Travaux à prévoir, documents, trajets, états des lieux, sinistres, conducteurs et pièces.
//!
//! La description des champs ([`RecordKind::fields`]) sert à la fois au stockage (une colonne par
//! champ) et au formulaire ; les libellés, eux, sont dans l'interface.

use std::collections::BTreeMap;

use jiff::civil::Date;

use crate::{Cents, Km};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RecordKind {
    /// Travaux à prévoir, avec leur devis.
    Work,
    /// Documents et garanties.
    Document,
    Trip,
    /// États des lieux au départ et au retour d'un conducteur.
    Handover,
    /// Sinistres.
    Claim,
    Driver,
    /// Stock de pièces.
    Part,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Text,
    /// Texte sur plusieurs lignes.
    Long,
    /// Nom d'un conducteur.
    Person,
    Date,
    Amount,
    /// Nombre entier positif (jours, quantité, distance).
    Number,
    /// Kilométrage du compteur.
    Odometer,
    /// Une valeur parmi une liste de codes ; la première est celle proposée.
    Choice(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Colonne de la table.
    pub key: &'static str,
    pub kind: FieldType,
    pub required: bool,
}

const fn field(key: &'static str, kind: FieldType) -> Field {
    Field {
        key,
        kind,
        required: false,
    }
}

const fn required(key: &'static str, kind: FieldType) -> Field {
    Field {
        key,
        kind,
        required: true,
    }
}

use FieldType::{Amount, Choice, Long, Number, Odometer, Person, Text};

const WORK: &[Field] = &[
    required("title", Text),
    field("status", Choice(&["todo", "planned", "done"])),
    field("priority", Choice(&["normal", "urgent", "low"])),
    field("date", FieldType::Date),
    field("km", Odometer),
    field("garage", Text),
    field("estimate", Amount),
    field("notes", Long),
];

const DOCUMENT: &[Field] = &[
    required("title", Text),
    field(
        "kind",
        Choice(&[
            "warranty",
            "contract",
            "finance",
            "certificate",
            "manual",
            "other",
        ]),
    ),
    field("date", FieldType::Date),
    field("end_date", FieldType::Date),
    field("warn_days", Number),
    field("reference", Text),
    field("amount", Amount),
    field("notes", Long),
];

const TRIP: &[Field] = &[
    required("date", FieldType::Date),
    field("kind", Choice(&["business", "commute", "private"])),
    field("driver", Person),
    field("purpose", Text),
    field("departure", Text),
    field("arrival", Text),
    field("start_km", Number),
    field("end_km", Odometer),
    field("distance", Number),
    field("notes", Long),
];

const HANDOVER: &[Field] = &[
    required("date", FieldType::Date),
    field("direction", Choice(&["out", "back"])),
    required("driver", Person),
    field("km", Odometer),
    field(
        "fuel",
        Choice(&["unknown", "full", "3/4", "1/2", "1/4", "empty"]),
    ),
    field("condition", Choice(&["good", "minor", "damaged"])),
    field("notes", Long),
];

const CLAIM: &[Field] = &[
    required("date", FieldType::Date),
    field(
        "kind",
        Choice(&[
            "accident",
            "glass",
            "theft",
            "vandalism",
            "weather",
            "other",
        ]),
    ),
    field("status", Choice(&["open", "expert", "repair", "closed"])),
    field("driver", Person),
    field("place", Text),
    field("third_party", Text),
    field("reference", Text),
    field("cost", Amount),
    field("refund", Amount),
    field("notes", Long),
];

const DRIVER: &[Field] = &[
    required("name", Text),
    field("phone", Text),
    field("email", Text),
    field("licence_number", Text),
    field("licence_end", FieldType::Date),
    field("notes", Long),
];

const PART: &[Field] = &[
    required("name", Text),
    field("reference", Text),
    field("brand", Text),
    field("quantity", Number),
    field("min_quantity", Number),
    field("price", Amount),
    field("location", Text),
    field("fits", Text),
    field("notes", Long),
];

impl RecordKind {
    pub const ALL: [RecordKind; 7] = [
        Self::Work,
        Self::Document,
        Self::Trip,
        Self::Handover,
        Self::Claim,
        Self::Driver,
        Self::Part,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    /// Table du fichier.
    pub fn table(self) -> &'static str {
        match self {
            Self::Work => "planned_work",
            Self::Document => "document",
            Self::Trip => "trip",
            Self::Handover => "handover",
            Self::Claim => "claim",
            Self::Driver => "driver",
            Self::Part => "part",
        }
    }

    pub fn fields(self) -> &'static [Field] {
        match self {
            Self::Work => WORK,
            Self::Document => DOCUMENT,
            Self::Trip => TRIP,
            Self::Handover => HANDOVER,
            Self::Claim => CLAIM,
            Self::Driver => DRIVER,
            Self::Part => PART,
        }
    }

    /// Rattachée à un véhicule, ou commune à tout le fichier.
    pub fn per_vehicle(self) -> bool {
        !matches!(self, Self::Driver | Self::Part)
    }

    /// Colonne de `odometer_reading` qui relie un relevé à cette fiche, si elle en crée un.
    pub fn reading_link(self) -> Option<&'static str> {
        match self {
            Self::Trip => Some("trip_id"),
            Self::Handover => Some("handover_id"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    Int(i64),
    Date(Date),
}

/// Une fiche ; un champ vide est absent de `values`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub id: Option<i64>,
    pub kind: RecordKind,
    /// Aucun pour un conducteur ou une pièce.
    pub vehicle_id: Option<i64>,
    pub values: BTreeMap<&'static str, FieldValue>,
    /// Document joint : devis, constat, permis…
    pub file_id: Option<i64>,
}

impl Record {
    pub fn new(kind: RecordKind, vehicle_id: Option<i64>) -> Self {
        Self {
            id: None,
            kind,
            vehicle_id: vehicle_id.filter(|_| kind.per_vehicle()),
            values: BTreeMap::new(),
            file_id: None,
        }
    }

    pub fn text(&self, key: &str) -> &str {
        match self.values.get(key) {
            Some(FieldValue::Text(s)) => s,
            _ => "",
        }
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        match self.values.get(key) {
            Some(FieldValue::Int(i)) => Some(*i),
            _ => None,
        }
    }

    pub fn date(&self, key: &str) -> Option<Date> {
        match self.values.get(key) {
            Some(FieldValue::Date(d)) => Some(*d),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &'static str, value: Option<FieldValue>) {
        match value {
            Some(v) => self.values.insert(key, v),
            None => self.values.remove(key),
        };
    }

    /// Relevé du compteur porté par la fiche.
    pub fn odometer(&self) -> Option<Km> {
        self.kind.reading_link()?;
        self.kind
            .fields()
            .iter()
            .find(|f| f.kind == Odometer)
            .and_then(|f| self.int(f.key))
            .and_then(|k| Km::try_from(k).ok())
    }

    /// Distance d'un trajet : celle saisie, sinon la différence des compteurs.
    pub fn distance(&self) -> Option<i64> {
        self.int("distance").or_else(|| {
            let d = self.int("end_km")? - self.int("start_km")?;
            (d >= 0).then_some(d)
        })
    }

    /// Montant resté à charge après un sinistre.
    pub fn net_cost(&self) -> Option<Cents> {
        self.int("cost")
            .map(|c| (c - self.int("refund").unwrap_or(0)).max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_title_and_unique_columns() {
        for k in RecordKind::ALL {
            assert_eq!(RecordKind::from_index(k.index()), Some(k));
            let mut keys: Vec<_> = k.fields().iter().map(|f| f.key).collect();
            assert!(k.fields().iter().any(|f| f.required), "{k:?}");
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), k.fields().len(), "{k:?}");
        }
    }

    #[test]
    fn trip_distance_comes_from_the_odometer_when_not_typed() {
        let mut t = Record::new(RecordKind::Trip, Some(1));
        assert_eq!(t.distance(), None);
        t.set("start_km", Some(FieldValue::Int(1_000)));
        t.set("end_km", Some(FieldValue::Int(1_120)));
        assert_eq!(t.distance(), Some(120));
        assert_eq!(t.odometer(), Some(1_120));
        t.set("distance", Some(FieldValue::Int(118)));
        assert_eq!(t.distance(), Some(118));
        t.set("distance", None);
        t.set("end_km", Some(FieldValue::Int(900)));
        assert_eq!(t.distance(), None);
    }

    #[test]
    fn claim_net_cost_is_never_negative() {
        let mut c = Record::new(RecordKind::Claim, Some(1));
        c.set("cost", Some(FieldValue::Int(80_000)));
        assert_eq!(c.net_cost(), Some(80_000));
        c.set("refund", Some(FieldValue::Int(65_000)));
        assert_eq!(c.net_cost(), Some(15_000));
        c.set("refund", Some(FieldValue::Int(90_000)));
        assert_eq!(c.net_cost(), Some(0));
    }
}
