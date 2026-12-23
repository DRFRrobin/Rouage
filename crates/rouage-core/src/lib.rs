//! Cœur métier de Rouage : types, règles d'alerte, validation.
//!
//! Ce crate ne dépend ni de l'interface ni du stockage, pour rester testable seul.

pub mod alert;
pub mod expense;
pub mod fine;
pub mod fuel;
pub mod import;
pub mod input;
pub mod inspection;
pub mod insurance;
pub mod maintenance;
pub mod mileage;
pub mod odometer;
pub mod ownership;
pub mod provider;
pub mod record;
pub mod registration;
pub mod reminders;
pub mod stats;
pub mod tire;
pub mod validate;
pub mod vehicle;

pub use alert::{AlertStatus, Due, LastEvent, ReminderRule};
pub use expense::{Expense, ExpenseCategory};
pub use fine::{Fine, FineStatus};
pub use fuel::{FuelEntry, FuelUnit};
pub use inspection::{Inspection, InspectionResult};
pub use insurance::InsurancePolicy;
pub use maintenance::{ItemCategory, Maintenance, MaintenanceItem, MaintenanceKind, fold};
pub use odometer::{OdometerConflict, OdometerReading, OdometerSource};
pub use provider::{Provider, ProviderKind};
pub use record::{FieldType, FieldValue, Record, RecordKind};
pub use registration::RegistrationCard;
pub use tire::{TireSeason, TireSet, TireState};
pub use vehicle::{DistanceUnit, Energy, Vehicle, VehicleIssue, VehicleKind};

/// Montant en centimes, pour éviter les erreurs d'arrondi.
pub type Cents = i64;

/// Kilométrage (ou miles selon les préférences du véhicule).
pub type Km = u32;
