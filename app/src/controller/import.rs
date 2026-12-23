//! Import d'un historique CSV (Fuelio, Drivvo, Simply Auto ou tableau simple) : aperçu, choix des
//! véhicules et des colonnes, enregistrement, puis annulation possible en un clic.

use std::path::Path;

use rouage_core::import::{Data, Plan, Role, Row, Skip, Source};
use rouage_core::input::{format_amount, format_date, format_km};
use rouage_core::{
    DistanceUnit, Expense, FuelEntry, Km, Maintenance, MaintenanceItem, OdometerConflict, Vehicle,
    VehicleKind, fold, fuel::format_quantity,
};
use rouage_storage::StorageError;
use slint::{ModelRc, SharedString, VecModel};

use super::{Ctx, Editor, Msg, Notice, Outcome, State, alerts, providers, select};
use crate::i18n::{tr, trf};
use crate::{AppWindow, ImportColumn, ImportPreview, ImportVehicle, ImportView, files};

const KM_PER_MILE: f64 = 1.609_344;
/// Lignes montrées dans l'aperçu.
const PREVIEW: usize = 60;
/// Refus détaillés après l'import.
const DETAILS: usize = 8;

/// Étapes de la fenêtre.
const CLOSED: i32 = 0;
const CHOICES: i32 = 1;
const RESULT: i32 = 2;

/// Où ranger les lignes d'un véhicule du fichier : rang dans la liste proposée.
const NEW_VEHICLE: i32 = 0;
const LEAVE_OUT: i32 = 1;
const FIRST_EXISTING: i32 = 2;

pub(super) struct Import {
    file: String,
    source: Source,
    month_first: bool,
    plan: Plan,
    /// Un choix par véhicule du fichier.
    targets: Vec<i32>,
    vehicles: Vec<Vehicle>,
}

/// Ce qu'un import a créé, pour pouvoir l'annuler.
#[derive(Default)]
pub(super) struct Imported {
    fuel: Vec<i64>,
    maintenance: Vec<i64>,
    expenses: Vec<i64>,
    vehicles: Vec<i64>,
    providers: Vec<i64>,
    duplicates: usize,
    without_km: usize,
    refused: Vec<String>,
}

/// Compteur du fichier dans l'unité du véhicule.
fn convert(km: Km, file_in_miles: Option<bool>, vehicle: DistanceUnit) -> Km {
    match (file_in_miles, vehicle) {
        (Some(true), DistanceUnit::Km) => (f64::from(km) * KM_PER_MILE).round() as Km,
        (Some(false), DistanceUnit::Miles) => (f64::from(km) / KM_PER_MILE).round() as Km,
        _ => km,
    }
}

/// Véhicule existant qui porte ce nom ou cette plaque ; sans nom, le véhicule affiché.
fn default_target(name: &str, vehicles: &[Vehicle], selected: i64) -> i32 {
    let name = fold(name);
    vehicles
        .iter()
        .position(|v| {
            if name.is_empty() {
                v.id == Some(selected)
            } else {
                fold(&v.name) == name || v.plate.as_deref().is_some_and(|p| fold(p) == name)
            }
        })
        .map_or(NEW_VEHICLE, |i| i as i32 + FIRST_EXISTING)
}

impl Import {
    /// Relit les lignes après un changement de colonnes ou d'ordre des dates.
    fn read(&mut self, selected: i64) {
        self.plan = self.source.read(self.month_first);
        self.targets = self
            .plan
            .vehicles
            .iter()
            .map(|n| default_target(n, &self.vehicles, selected))
            .collect();
    }

    fn new_vehicle_name(&self, name: &str) -> String {
        if !name.is_empty() {
            return name.to_string();
        }
        Path::new(&self.file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.file.clone())
    }

    fn kept(&self) -> impl Iterator<Item = &Row> {
        self.plan
            .rows
            .iter()
            .filter(|r| self.targets.get(r.vehicle) != Some(&LEAVE_OUT))
    }
}

fn skip_text(s: Skip) -> String {
    match s {
        Skip::BadDate => tr("date absente ou illisible"),
        Skip::NoKm => tr("plein sans compteur"),
        Skip::NoQuantity => tr("plein sans quantité"),
        Skip::Nothing => tr("ni montant, ni libellé utile"),
    }
}

/// Pourquoi un plein est refusé.
fn refusal(e: &StorageError) -> String {
    match e {
        StorageError::Odometer(OdometerConflict::LowerThanEarlier { date, km }) => trf(
            "le compteur recule, {} déjà relevé le {}",
            &[&format_km(*km), &format_date(*date)],
        ),
        StorageError::Odometer(OdometerConflict::HigherThanLater { date, km }) => trf(
            "le compteur dépasse {}, relevé plus tard, le {}",
            &[&format_km(*km), &format_date(*date)],
        ),
        StorageError::FutureReading(_) => tr("date dans le futur"),
        e => e.to_string(),
    }
}

fn counts(fuel: usize, maintenance: usize, expenses: usize) -> String {
    trf(
        "{} plein(s), {} entretien(s), {} dépense(s)",
        &[
            &fuel.to_string(),
            &maintenance.to_string(),
            &expenses.to_string(),
        ],
    )
}

/// Refus ou lignes ignorées, les premières en détail.
fn details(lines: impl ExactSizeIterator<Item = String>) -> String {
    let total = lines.len();
    let mut out: Vec<String> = lines.take(DETAILS).collect();
    if total > DETAILS {
        out.push(trf("… et {} autre(s)", &[&(total - DETAILS).to_string()]));
    }
    out.join("\n")
}

fn preview(import: &Import, r: &Row) -> ImportPreview {
    let (kind, label, amount) = match &r.data {
        Data::Fuel {
            quantity,
            unit,
            price,
            station,
            ..
        } => {
            let unit = match unit {
                rouage_core::FuelUnit::Litre => "l",
                rouage_core::FuelUnit::Kwh => "kWh",
            };
            let mut label = format!("{} {unit}", format_quantity(*quantity));
            if let Some(s) = station {
                label = format!("{label} · {s}");
            }
            (tr("Carburant"), label, *price)
        }
        Data::Maintenance { title, price, .. } => (tr("Entretien"), title.clone(), *price),
        Data::Expense {
            category,
            amount,
            notes,
        } => (
            super::export::expense_name(*category),
            notes.clone(),
            Some(*amount),
        ),
    };
    ImportPreview {
        date: format_date(r.date).into(),
        vehicle: import.plan.vehicles[r.vehicle].as_str().into(),
        kind: kind.into(),
        km: r.km.map(format_km).unwrap_or_default().into(),
        label: label.into(),
        amount: amount.map(format_amount).unwrap_or_default().into(),
    }
}

fn strings(list: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        list.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

/// Affiche l'aperçu.
fn show(import: &Import, ui: &AppWindow) {
    let of = |f: fn(&Data) -> bool| import.kept().filter(|r| f(&r.data)).count();
    let kept = import.kept().count();
    let app = match import.source.app {
        Some(rouage_core::import::App::Fuelio) => "Fuelio",
        Some(rouage_core::import::App::Drivvo) => "Drivvo",
        Some(rouage_core::import::App::SimplyAuto) => "Simply Auto",
        None => "",
    };
    let mut choices = vec![tr("Nouveau véhicule"), tr("Ne pas importer")];
    choices.extend(import.vehicles.iter().map(|v| v.name.clone()));
    ui.set_import_choices(strings(choices));
    ui.set_import_vehicles(ModelRc::new(VecModel::from(
        import
            .plan
            .vehicles
            .iter()
            .zip(&import.targets)
            .map(|(n, t)| ImportVehicle {
                name: import.new_vehicle_name(n).into(),
                target: *t,
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_import_columns(ModelRc::new(VecModel::from(
        import
            .source
            .columns()
            .into_iter()
            .map(|c| ImportColumn {
                header: c.header.into(),
                sample: c.sample.into(),
                role: c.role.index() as i32,
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_import_rows(ModelRc::new(VecModel::from(
        import
            .kept()
            .take(PREVIEW)
            .map(|r| preview(import, r))
            .collect::<Vec<_>>(),
    )));
    let skipped = import
        .plan
        .skipped
        .iter()
        .map(|(line, s)| trf("Ligne {} : {}", &[&line.to_string(), &skip_text(*s)]));
    ui.set_import_view(ImportView {
        step: CHOICES,
        file: import.file.as_str().into(),
        app: app.into(),
        count: kept as i32,
        summary: counts(
            of(|d| matches!(d, Data::Fuel { .. })),
            of(|d| matches!(d, Data::Maintenance { .. })),
            of(|d| matches!(d, Data::Expense { .. })),
        )
        .into(),
        period: match (import.kept().next(), import.kept().last()) {
            (Some(a), Some(b)) => trf("du {} au {}", &[&format_date(a.date), &format_date(b.date)]),
            _ => String::new(),
        }
        .into(),
        skipped_count: import.plan.skipped.len() as i32,
        details: details(skipped).into(),
        ask_order: import.source.month_first().is_none() && !import.plan.rows.is_empty(),
        month_first: import.month_first,
        can_undo: false,
    });
}

/// Lit un fichier et ouvre l'aperçu.
pub(super) fn open(st: &mut State, ui: &AppWindow, path: &Path) -> Outcome {
    let file = files::file_name(path);
    let bytes = std::fs::read(path).map_err(|_| Notice::new(Msg::Unreadable, &file))?;
    let source = Source::parse(&bytes).map_err(|_| Notice::new(Msg::NotATable, &file))?;
    let mut import = Import {
        file,
        month_first: source.month_first().unwrap_or(false),
        source,
        plan: Plan::default(),
        targets: Vec::new(),
        vehicles: st.store.list_all_vehicles()?,
    };
    import.read(st.selected);
    show(&import, ui);
    st.import = Some(import);
    Ok(None)
}

/// Enregistre les lignes retenues.
fn save(st: &State, import: &Import) -> Result<Imported, Notice> {
    let mut out = Imported::default();
    let known: Vec<i64> = st
        .store
        .list_providers(None)?
        .iter()
        .filter_map(|p| p.id)
        .collect();
    // Véhicule et unité de chaque nom du fichier.
    let mut targets: Vec<Option<(i64, DistanceUnit)>> = Vec::new();
    for (i, name) in import.plan.vehicles.iter().enumerate() {
        targets.push(match import.targets[i] {
            LEAVE_OUT => None,
            NEW_VEHICLE => {
                let mut v = Vehicle::new(VehicleKind::Car, &import.new_vehicle_name(name));
                if import.source.miles == Some(true) {
                    v.distance_unit = DistanceUnit::Miles;
                }
                let id = st.store.insert_vehicle(&v)?;
                out.vehicles.push(id);
                Some((id, v.distance_unit))
            }
            n => import
                .vehicles
                .get((n - FIRST_EXISTING) as usize)
                .and_then(|v| Some((v.id?, v.distance_unit))),
        });
    }
    // Déjà dans le carnet avant l'import : le même fichier peut être importé à nouveau plus tard,
    // seules les nouveautés sont ajoutées.
    let mut fuel = Vec::new();
    let mut maintenance = Vec::new();
    let mut expenses = Vec::new();
    for (id, _) in targets.iter().flatten() {
        fuel.extend(st.store.list_fuel(*id)?);
        maintenance.extend(st.store.list_maintenance(*id)?);
        expenses.extend(st.store.list_expenses(*id)?);
    }

    for r in &import.plan.rows {
        let Some((vehicle, distance)) = targets[r.vehicle] else {
            continue;
        };
        let km = r.km.map(|k| convert(k, import.source.miles, distance));
        match &r.data {
            Data::Fuel {
                quantity,
                unit,
                price,
                full,
                station,
            } => {
                let Some(km) = km else { continue };
                if fuel
                    .iter()
                    .any(|f| (f.vehicle_id, f.date, f.km) == (vehicle, r.date, km))
                {
                    out.duplicates += 1;
                    continue;
                }
                let mut f = FuelEntry::new(vehicle, r.date, km, *quantity);
                f.unit = *unit;
                f.price = *price;
                f.full_tank = *full;
                f.station.clone_from(station);
                match st.store.insert_fuel(&f) {
                    Ok(id) => out.fuel.push(id),
                    Err(e) => out
                        .refused
                        .push(trf("Ligne {} : {}", &[&r.line.to_string(), &refusal(&e)])),
                }
            }
            Data::Maintenance {
                kind,
                category,
                title,
                price,
                garage,
                notes,
            } => {
                let same = |m: &Maintenance| {
                    (m.vehicle_id, m.date) == (vehicle, r.date)
                        && m.effective_total() == *price
                        && m.items
                            .iter()
                            .any(|i| i.part.as_deref().unwrap_or_default() == title)
                };
                if maintenance.iter().any(same) {
                    out.duplicates += 1;
                    continue;
                }
                let mut m = Maintenance::new(vehicle, r.date, *kind);
                m.km = km;
                m.total_price = *price;
                m.notes.clone_from(notes);
                m.items.push(MaintenanceItem {
                    category: *category,
                    part: rouage_core::input::non_empty(title),
                    quantity: None,
                    price: None,
                });
                if let Some(g) = garage {
                    m.provider_id = Some(st.store.find_or_create_garage(g)?);
                }
                // Un compteur incohérent ne doit pas faire perdre l'entretien.
                let id = st.store.insert_maintenance(&m).or_else(|e| {
                    if m.km.take().is_none() {
                        return Err(e);
                    }
                    out.without_km += 1;
                    st.store.insert_maintenance(&m)
                })?;
                out.maintenance.push(id);
            }
            Data::Expense {
                category,
                amount,
                notes,
            } => {
                let same = |e: &Expense| {
                    (e.vehicle_id, e.date, e.amount) == (vehicle, r.date, *amount)
                        && e.notes.as_deref().unwrap_or_default() == notes
                };
                if expenses.iter().any(same) {
                    out.duplicates += 1;
                    continue;
                }
                let mut e = Expense::new(vehicle, r.date, *category, *amount);
                e.notes = rouage_core::input::non_empty(notes);
                out.expenses.push(st.store.insert_expense(&e)?);
            }
        }
    }
    out.providers = st
        .store
        .list_providers(None)?
        .iter()
        .filter_map(|p| p.id)
        .filter(|id| !known.contains(id))
        .collect();
    Ok(out)
}

fn undo(st: &State, done: &Imported) -> Result<(), Notice> {
    for id in &done.fuel {
        st.store.delete_fuel(*id)?;
    }
    for id in &done.maintenance {
        st.store.delete_maintenance(*id)?;
    }
    for id in &done.expenses {
        st.store.delete_expense(*id)?;
    }
    for id in &done.vehicles {
        st.store.delete_vehicle(*id)?;
    }
    for id in &done.providers {
        st.store.delete_provider(*id)?;
    }
    Ok(())
}

/// Affiche ce que l'import a changé.
fn reload(st: &mut State, ui: &AppWindow, vehicle: Option<i64>) -> Result<(), Notice> {
    let shown = vehicle.unwrap_or(st.selected);
    ui.set_editor(Editor::NONE);
    if shown > 0 && st.store.get_vehicle(shown).is_ok() {
        select(st, ui, shown)?;
    } else {
        select(st, ui, -1)?;
    }
    providers::refresh(st, ui);
    providers::refresh_names(st, ui);
    alerts::refresh(st, ui)
}

fn close(st: &mut State, ui: &AppWindow) {
    st.import = None;
    st.imported = None;
    ui.set_import_view(ImportView {
        step: CLOSED,
        ..Default::default()
    });
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_import_history(move || {
        c.run(|st, ui| match files::pick_table() {
            Some(path) => open(st, ui, &path),
            None => Ok(None),
        })
    });

    let c = ctx.clone();
    ui.on_import_role(move |column, role| {
        c.run(|st, ui| {
            let selected = st.selected;
            if let Some(i) = st.import.as_mut() {
                i.source.set_role(
                    column.max(0) as usize,
                    Role::from_index(role.max(0) as usize),
                );
                i.month_first = i.source.month_first().unwrap_or(i.month_first);
                i.read(selected);
                show(i, ui);
            }
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_import_order(move |month_first| {
        c.run(|st, ui| {
            let selected = st.selected;
            if let Some(i) = st.import.as_mut() {
                i.month_first = month_first;
                i.read(selected);
                show(i, ui);
            }
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_import_target(move |vehicle, target| {
        c.run(|st, ui| {
            if let Some(i) = st.import.as_mut() {
                if let Some(t) = i.targets.get_mut(vehicle.max(0) as usize) {
                    *t = target;
                }
                show(i, ui);
            }
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_import_save(move || {
        c.run(|st, ui| {
            let Some(import) = st.import.take() else {
                return Ok(None);
            };
            let result = st.store.all_or_nothing(|| save(st, &import));
            let done = match result {
                Ok(done) => done,
                Err(e) => {
                    st.import = Some(import);
                    return Err(e);
                }
            };
            let target = done.vehicles.first().copied().or_else(|| {
                let n = import.targets.iter().find(|t| **t >= FIRST_EXISTING)?;
                import.vehicles.get((n - FIRST_EXISTING) as usize)?.id
            });
            reload(st, ui, target)?;
            let mut notes = Vec::new();
            if done.duplicates > 0 {
                notes.push(trf(
                    "Déjà dans le carnet, laissés de côté : {}.",
                    &[&done.duplicates.to_string()],
                ));
            }
            if done.without_km > 0 {
                notes.push(trf(
                    "Entretiens gardés sans leur compteur, incohérent avec les autres relevés : {}.",
                    &[&done.without_km.to_string()],
                ));
            }
            if !done.refused.is_empty() {
                notes.push(trf(
                    "Pleins refusés : {}.",
                    &[&done.refused.len().to_string()],
                ));
                notes.push(details(done.refused.iter().cloned()));
            }
            let added = done.fuel.len() + done.maintenance.len() + done.expenses.len();
            ui.set_import_view(ImportView {
                step: RESULT,
                file: import.file.as_str().into(),
                count: added as i32,
                summary: counts(done.fuel.len(), done.maintenance.len(), done.expenses.len())
                    .into(),
                details: notes.join("\n").into(),
                can_undo: added > 0 || !done.vehicles.is_empty(),
                ..Default::default()
            });
            st.imported = Some(done);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_import_undo(move || {
        c.run(|st, ui| {
            if let Some(done) = st.imported.take() {
                st.store.all_or_nothing(|| undo(st, &done))?;
                reload(st, ui, None)?;
            }
            close(st, ui);
            Ok(Some(Notice::new(Msg::ImportUndone, "")))
        })
    });

    let c = ctx.clone();
    ui.on_import_close(move || {
        c.run(|st, ui| {
            close(st, ui);
            Ok(None)
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use rouage_storage::Store;

    const CSV: &str = "Véhicule;Date;Compteur;Litres;Montant;Libellé;Garage\n\
        Clio;13/01/2026;1000;40;70;;\n\
        Clio;20/01/2026;1500;;90;Vidange;Garage du Port\n\
        Clio;25/01/2026;1400;;30;Plaquettes;\n\
        Clio;28/01/2026;900;35;60;;\n\
        Golf;28/01/2026;;;12;Parking;\n";

    fn import(st: &State) -> Import {
        let source = Source::parse(CSV.as_bytes()).unwrap();
        let mut i = Import {
            file: "historique.csv".into(),
            month_first: false,
            source,
            plan: Plan::default(),
            targets: Vec::new(),
            vehicles: st.store.list_all_vehicles().unwrap(),
        };
        i.read(-1);
        i
    }

    #[test]
    fn import_twice_then_undo() {
        let store = Store::open_in_memory().unwrap();
        store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "CLIO"))
            .unwrap();
        let st = State::new(store, "t.rge".into(), Settings::default(), false);
        let i = import(&st);
        assert_eq!(i.targets, [FIRST_EXISTING, NEW_VEHICLE]);

        let Ok(done) = save(&st, &i) else {
            panic!("import refusé")
        };
        assert_eq!((done.fuel.len(), done.maintenance.len()), (1, 2));
        assert_eq!((done.expenses.len(), done.vehicles.len()), (1, 1));
        // Le compteur recule : le plein est refusé, l'entretien gardé sans compteur.
        assert_eq!((done.refused.len(), done.without_km), (1, 1));
        assert_eq!(done.providers.len(), 1);

        let again = import(&st);
        assert_eq!(again.targets, [FIRST_EXISTING, FIRST_EXISTING + 1]);
        let Ok(second) = save(&st, &again) else {
            panic!("import refusé")
        };
        assert_eq!(second.duplicates, 4);
        assert!(second.fuel.is_empty() && second.maintenance.is_empty());

        assert!(undo(&st, &done).is_ok());
        assert_eq!(st.store.list_all_vehicles().unwrap().len(), 1);
        assert!(st.store.list_providers(None).unwrap().is_empty());
        let clio = st.store.list_vehicles().unwrap()[0].id.unwrap();
        assert!(st.store.list_maintenance(clio).unwrap().is_empty());
        assert!(st.store.list_odometer_readings(clio).unwrap().is_empty());
    }

    #[test]
    fn miles_are_converted() {
        assert_eq!(convert(100, Some(true), DistanceUnit::Km), 161);
        assert_eq!(convert(161, Some(false), DistanceUnit::Miles), 100);
        assert_eq!(convert(100, None, DistanceUnit::Km), 100);
    }
}
