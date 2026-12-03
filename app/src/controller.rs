//! Branche les écrans Slint sur le fichier `.rouage` : véhicules, photos, entretiens, kilométrage.

use std::cell::RefCell;
use std::rc::Rc;

use jiff::civil::Date;
use rouage_core::input::{
    InvalidInput, amount_for_input, format_amount, format_date, format_km, non_empty, parse_amount,
    parse_date, parse_km,
};
use rouage_core::validate::{is_siv_plate, is_valid_vin, normalize_plate};
use rouage_core::{
    DistanceUnit, Energy, ItemCategory, Km, Maintenance, MaintenanceItem, MaintenanceKind,
    OdometerConflict, OdometerSource, Vehicle, VehicleKind,
};
use rouage_storage::{NewAttachment, StorageError, Store};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

use crate::files;
use crate::{
    AppWindow, ItemRow, MaintenanceForm, MaintenanceRow, PhotoRow, ReadingRow, VehicleForm,
    VehicleRow,
};

/// Messages de la barre d'état ; le texte (traduit) est dans `status-message()` de app.slint.
#[derive(Clone, Copy)]
#[repr(i32)]
enum Msg {
    VehicleSaved = 1,
    VehicleArchived = 2,
    VehicleRestored = 3,
    VehicleDeleted = 4,
    MaintenanceSaved = 5,
    MaintenanceDeleted = 6,
    ReadingAdded = 7,
    Error = 8,
    BadDate = 9,
    BadAmount = 10,
    BadKm = 11,
    KmLowerThanEarlier = 12,
    KmHigherThanLater = 13,
    PhotosAdded = 14,
    Unreadable = 15,
    Exported = 16,
    PhotoRemoved = 17,
    OpenFailed = 18,
    NotAnImage = 19,
}

/// Un message à afficher (succès ou erreur) et ses deux arguments.
struct Notice(Msg, String, String);

impl Notice {
    fn new(msg: Msg, a: impl Into<String>) -> Self {
        Self(msg, a.into(), String::new())
    }
}

impl From<StorageError> for Notice {
    fn from(e: StorageError) -> Self {
        match e {
            StorageError::Odometer(OdometerConflict::LowerThanEarlier { date, km }) => {
                Self(Msg::KmLowerThanEarlier, format_km(km), format_date(date))
            }
            StorageError::Odometer(OdometerConflict::HigherThanLater { date, km }) => {
                Self(Msg::KmHigherThanLater, format_km(km), format_date(date))
            }
            e => Self::new(Msg::Error, e.to_string()),
        }
    }
}

/// `Ok(None)` : rien à signaler ; `Err` : l'action a échoué.
type Outcome = Result<Option<Notice>, Notice>;

fn done(msg: Msg) -> Outcome {
    Ok(Some(Notice::new(msg, "")))
}

struct State {
    store: Store,
    /// -1 : aucun véhicule, 0 : nouveau véhicule, sinon l'id affiché.
    selected: i64,
    show_archived: bool,
    search: String,
    vehicles: Rc<VecModel<VehicleRow>>,
    photos: Rc<VecModel<PhotoRow>>,
    maintenance: Rc<VecModel<MaintenanceRow>>,
    items: Rc<VecModel<ItemRow>>,
    readings: Rc<VecModel<ReadingRow>>,
}

#[derive(Clone)]
struct Ctx {
    state: Rc<RefCell<State>>,
    ui: Weak<AppWindow>,
}

impl Ctx {
    /// Exécute une action et affiche son résultat dans la barre d'état.
    fn run(&self, action: impl FnOnce(&mut State, &AppWindow) -> Outcome) {
        let Some(ui) = self.ui.upgrade() else { return };
        let outcome = {
            let mut st = self.state.borrow_mut();
            action(&mut st, &ui)
        };
        match outcome {
            Ok(None) => {}
            Ok(Some(Notice(msg, a, b))) | Err(Notice(msg, a, b)) => set_status(&ui, msg, &a, &b),
        }
    }
}

fn set_status(ui: &AppWindow, msg: Msg, a: &str, b: &str) {
    ui.set_status_code(msg as i32);
    ui.set_status_a(a.into());
    ui.set_status_b(b.into());
}

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

pub fn install(ui: &AppWindow, store: Store) {
    // Pièces jointes laissées par une saisie abandonnée lors d'un lancement précédent.
    let _ = store.purge_orphan_attachments();

    let state = State {
        store,
        selected: -1,
        show_archived: false,
        search: String::new(),
        vehicles: Rc::new(VecModel::default()),
        photos: Rc::new(VecModel::default()),
        maintenance: Rc::new(VecModel::default()),
        items: Rc::new(VecModel::default()),
        readings: Rc::new(VecModel::default()),
    };
    ui.set_vehicles(ModelRc::from(state.vehicles.clone()));
    ui.set_photos(ModelRc::from(state.photos.clone()));
    ui.set_maintenance(ModelRc::from(state.maintenance.clone()));
    ui.set_maintenance_items(ModelRc::from(state.items.clone()));
    ui.set_readings(ModelRc::from(state.readings.clone()));
    ui.set_today(format_date(today()).into());
    refresh_vehicles(&state);

    let ctx = Ctx {
        state: Rc::new(RefCell::new(state)),
        ui: ui.as_weak(),
    };

    ui.on_plate_ok(|p| p.trim().is_empty() || is_siv_plate(&normalize_plate(&p)));
    ui.on_vin_ok(|v| v.trim().is_empty() || is_valid_vin(&v.trim().to_ascii_uppercase()));

    install_vehicles(ui, &ctx);
    install_photos(ui, &ctx);
    install_maintenance(ui, &ctx);
    install_odometer(ui, &ctx);
}

// ---------------------------------------------------------------------------------------------
// Véhicules

fn install_vehicles(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_select_vehicle(move |id| {
        c.run(|st, ui| {
            select(st, ui, i64::from(id))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_new_vehicle(move || {
        c.run(|st, ui| {
            st.selected = 0;
            ui.set_selected_id(0);
            ui.set_vehicle_form(form_from_vehicle(&Vehicle::new(VehicleKind::Car, "")));
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_show_archived_changed(move |show| {
        c.run(|st, _| {
            st.show_archived = show;
            refresh_vehicles(st);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_vehicle(move || {
        c.run(|st, ui| {
            let form = ui.get_vehicle_form();
            let mut v = if form.id > 0 {
                st.store.get_vehicle(i64::from(form.id))?
            } else {
                Vehicle::new(VehicleKind::Car, "")
            };
            apply_form(&mut v, &form)?;
            let id = match v.id {
                Some(id) => {
                    st.store.update_vehicle(&v)?;
                    id
                }
                None => st.store.insert_vehicle(&v)?,
            };
            refresh_vehicles(st);
            select(st, ui, id)?;
            done(Msg::VehicleSaved)
        })
    });

    let c = ctx.clone();
    ui.on_archive_vehicle(move |archived| {
        c.run(|st, ui| {
            st.store.set_vehicle_archived(st.selected, archived)?;
            refresh_vehicles(st);
            if archived && !st.show_archived {
                select(st, ui, -1)?;
            } else {
                select(st, ui, st.selected)?;
            }
            done(if archived {
                Msg::VehicleArchived
            } else {
                Msg::VehicleRestored
            })
        })
    });

    let c = ctx.clone();
    ui.on_delete_vehicle(move || {
        c.run(|st, ui| {
            st.store.delete_vehicle(st.selected)?;
            refresh_vehicles(st);
            select(st, ui, -1)?;
            done(Msg::VehicleDeleted)
        })
    });
}

fn refresh_vehicles(st: &State) {
    let list = if st.show_archived {
        st.store.list_all_vehicles()
    } else {
        st.store.list_vehicles()
    }
    .unwrap_or_default();
    let rows: Vec<VehicleRow> = list
        .into_iter()
        .map(|v| {
            let photo = v
                .main_photo_id
                .and_then(|id| st.store.attachment_thumbnail(id).ok().flatten())
                .and_then(|t| files::to_slint_image(&t));
            VehicleRow {
                id: v.id.unwrap_or_default() as i32,
                name: v.name.into(),
                kind: v.kind.index() as i32,
                plate: v.plate.unwrap_or_default().into(),
                has_photo: photo.is_some(),
                photo: photo.unwrap_or_default(),
                archived: v.archived,
            }
        })
        .collect();
    st.vehicles.set_vec(rows);
}

/// Affiche le véhicule `id` dans tous les onglets (-1 : aucun).
fn select(st: &mut State, ui: &AppWindow, id: i64) -> Result<(), Notice> {
    st.selected = id;
    st.search.clear();
    ui.set_maintenance_editing(false);
    if id <= 0 {
        ui.set_selected_id(-1);
        return Ok(());
    }
    let v = st.store.get_vehicle(id)?;
    ui.set_vehicle_form(form_from_vehicle(&v));
    let subtitle: String = [v.make.as_deref(), v.model.as_deref(), v.plate.as_deref()]
        .into_iter()
        .flatten()
        .map(|s| format!(" · {s}"))
        .collect();
    ui.set_header_subtitle(subtitle.into());
    refresh_photos(st)?;
    refresh_maintenance(st, ui)?;
    refresh_readings(st, ui)?;
    ui.set_selected_id(id as i32);
    Ok(())
}

fn form_from_vehicle(v: &Vehicle) -> VehicleForm {
    VehicleForm {
        id: v.id.unwrap_or_default() as i32,
        kind: v.kind.index() as i32,
        name: v.name.as_str().into(),
        make: v.make.clone().unwrap_or_default().into(),
        model: v.model.clone().unwrap_or_default().into(),
        plate: v.plate.clone().unwrap_or_default().into(),
        vin: v.vin.clone().unwrap_or_default().into(),
        energy: v
            .energy
            .and_then(|e| Energy::ALL.iter().position(|x| *x == e))
            .map_or(0, |i| i as i32 + 1),
        unit: match v.distance_unit {
            DistanceUnit::Km => 0,
            DistanceUnit::Miles => 1,
        },
        purchase_date: v.purchase_date.map(format_date).unwrap_or_default().into(),
        purchase_price: v
            .purchase_price
            .map(amount_for_input)
            .unwrap_or_default()
            .into(),
        purchase_km: v
            .purchase_km
            .map(|k| k.to_string())
            .unwrap_or_default()
            .into(),
        archived: v.archived,
    }
}

/// Recopie le formulaire dans `v` ; refuse les saisies invalides.
fn apply_form(v: &mut Vehicle, f: &VehicleForm) -> Result<(), Notice> {
    v.kind = VehicleKind::from_index(f.kind.max(0) as usize);
    v.name = f.name.trim().to_string();
    v.make = non_empty(&f.make);
    v.model = non_empty(&f.model);
    v.plate = non_empty(&f.plate).map(|p| normalize_plate(&p));
    v.vin = non_empty(&f.vin).map(|s| s.to_ascii_uppercase());
    v.energy = usize::try_from(f.energy - 1)
        .ok()
        .and_then(|i| Energy::ALL.get(i).copied());
    v.distance_unit = if f.unit == 1 {
        DistanceUnit::Miles
    } else {
        DistanceUnit::Km
    };
    v.purchase_date = date_field(&f.purchase_date)?;
    v.purchase_price = amount_field(&f.purchase_price)?;
    v.purchase_km = km_field(&f.purchase_km)?;
    // L'interface bloque déjà ces cas ; garde-fou si le formulaire évolue.
    if v.issues().iter().any(|i| i.is_blocking()) {
        return Err(Notice::new(Msg::Error, "fiche incomplète"));
    }
    Ok(())
}

fn date_field(s: &str) -> Result<Option<Date>, Notice> {
    parse_date(s).map_err(|InvalidInput| Notice::new(Msg::BadDate, s))
}

fn amount_field(s: &str) -> Result<Option<i64>, Notice> {
    parse_amount(s).map_err(|InvalidInput| Notice::new(Msg::BadAmount, s))
}

fn km_field(s: &str) -> Result<Option<Km>, Notice> {
    parse_km(s).map_err(|InvalidInput| Notice::new(Msg::BadKm, s))
}

fn unit_label(st: &State) -> &'static str {
    match st.store.get_vehicle(st.selected).map(|v| v.distance_unit) {
        Ok(DistanceUnit::Miles) => "mi",
        _ => "km",
    }
}

// ---------------------------------------------------------------------------------------------
// Photos et pièces jointes

fn install_photos(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_add_photos(move || {
        c.run(|st, _| {
            let paths = files::pick_images();
            if paths.is_empty() {
                return Ok(None);
            }
            let mut added = 0;
            for path in &paths {
                let name = files::file_name(path);
                let bytes = std::fs::read(path).map_err(|_| Notice::new(Msg::Unreadable, &name))?;
                let Some(thumb) = files::make_thumbnail(&bytes) else {
                    return Err(Notice::new(Msg::NotAnImage, name));
                };
                let att = st.store.add_attachment(&NewAttachment {
                    file_name: &name,
                    mime_type: files::mime_for(path),
                    data: &bytes,
                    thumbnail: Some(&thumb),
                })?;
                st.store.add_vehicle_photo(st.selected, att, None)?;
                added += 1;
                // Affiche au fur et à mesure en cas d'erreur sur un fichier suivant.
                refresh_photos(st)?;
            }
            refresh_vehicles(st);
            Ok(Some(Notice::new(Msg::PhotosAdded, added.to_string())))
        })
    });

    let c = ctx.clone();
    ui.on_move_photo(move |id, delta| {
        c.run(|st, _| {
            st.store.move_vehicle_photo(i64::from(id), delta)?;
            refresh_photos(st)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_set_main_photo(move |att| {
        c.run(|st, _| {
            st.store.set_main_photo(st.selected, Some(i64::from(att)))?;
            refresh_photos(st)?;
            refresh_vehicles(st);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_photo_caption_edited(move |id, text| {
        // Pas de rafraîchissement : la saisie en cours ne doit pas être réinitialisée.
        c.run(|st, _| {
            st.store
                .set_photo_caption(i64::from(id), non_empty(&text).as_deref())?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_delete_photo(move |id| {
        c.run(|st, _| {
            st.store.delete_vehicle_photo(i64::from(id))?;
            refresh_photos(st)?;
            refresh_vehicles(st);
            done(Msg::PhotoRemoved)
        })
    });

    let c = ctx.clone();
    ui.on_open_attachment(move |id| {
        c.run(|st, _| {
            let info = st.store.attachment_info(i64::from(id))?;
            let data = st.store.attachment_data(info.id)?;
            files::open_with_default_app(&info.file_name, &data)
                .map_err(|e| Notice::new(Msg::OpenFailed, e.to_string()))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_export_attachment(move |id| {
        c.run(|st, _| {
            let info = st.store.attachment_info(i64::from(id))?;
            let Some(dest) = files::pick_export_path(&info.file_name) else {
                return Ok(None);
            };
            let data = st.store.attachment_data(info.id)?;
            std::fs::write(&dest, data).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
            Ok(Some(Notice::new(Msg::Exported, dest.display().to_string())))
        })
    });
}

fn refresh_photos(st: &State) -> Result<(), Notice> {
    let main = st.store.get_vehicle(st.selected)?.main_photo_id;
    let rows: Vec<PhotoRow> = st
        .store
        .list_vehicle_photos(st.selected)?
        .into_iter()
        .map(|p| PhotoRow {
            id: p.id as i32,
            attachment_id: p.attachment_id as i32,
            image: st
                .store
                .attachment_thumbnail(p.attachment_id)
                .ok()
                .flatten()
                .and_then(|t| files::to_slint_image(&t))
                .unwrap_or_default(),
            caption: p.caption.unwrap_or_default().into(),
            is_main: main == Some(p.attachment_id),
        })
        .collect();
    st.photos.set_vec(rows);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Entretiens

fn install_maintenance(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_search_maintenance(move |q| {
        c.run(|st, ui| {
            st.search = q.to_string();
            refresh_maintenance(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_new_maintenance(move || {
        c.run(|st, ui| {
            ui.set_maintenance_form(MaintenanceForm {
                date: format_date(today()).into(),
                ..Default::default()
            });
            st.items.set_vec(vec![blank_item()]);
            ui.set_maintenance_editing(true);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_maintenance(move |id| {
        c.run(|st, ui| {
            let m = st.store.get_maintenance(i64::from(id))?;
            let garage = m
                .provider_id
                .and_then(|p| st.store.provider_name(p).ok())
                .unwrap_or_default();
            let invoice_name = m
                .invoice_id
                .and_then(|i| st.store.attachment_info(i).ok())
                .map(|i| i.file_name)
                .unwrap_or_default();
            ui.set_maintenance_form(MaintenanceForm {
                id,
                date: format_date(m.date).into(),
                km: m.km.map(|k| k.to_string()).unwrap_or_default().into(),
                kind: m.kind.index() as i32,
                garage: garage.into(),
                total: m
                    .total_price
                    .map(amount_for_input)
                    .unwrap_or_default()
                    .into(),
                notes: m.notes.clone().unwrap_or_default().into(),
                invoice_id: m.invoice_id.unwrap_or_default() as i32,
                invoice_name: invoice_name.into(),
            });
            st.items.set_vec(
                m.items
                    .iter()
                    .map(|it| ItemRow {
                        category: it.category.index() as i32,
                        part: it.part.clone().unwrap_or_default().into(),
                        price: it.price.map(amount_for_input).unwrap_or_default().into(),
                    })
                    .collect::<Vec<_>>(),
            );
            ui.set_maintenance_editing(true);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_add_item(move || {
        c.run(|st, _| {
            st.items.push(blank_item());
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_remove_item(move |i| {
        c.run(|st, _| {
            if (0..st.items.row_count() as i32).contains(&i) {
                st.items.remove(i as usize);
            }
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_attach_invoice(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            let name = files::file_name(&path);
            let bytes = std::fs::read(&path).map_err(|_| Notice::new(Msg::Unreadable, &name))?;
            let mime = files::mime_for(&path);
            let thumb = files::is_image_mime(mime)
                .then(|| files::make_thumbnail(&bytes))
                .flatten();
            let id = st.store.add_attachment(&NewAttachment {
                file_name: &name,
                mime_type: mime,
                data: &bytes,
                thumbnail: thumb.as_deref(),
            })?;
            let mut form = ui.get_maintenance_form();
            form.invoice_id = id as i32;
            form.invoice_name = name.into();
            ui.set_maintenance_form(form);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_detach_invoice(move || {
        c.run(|_, ui| {
            let mut form = ui.get_maintenance_form();
            form.invoice_id = 0;
            form.invoice_name = SharedString::default();
            ui.set_maintenance_form(form);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_maintenance(move || {
        c.run(|st, ui| {
            let m = maintenance_from_form(st, &ui.get_maintenance_form())?;
            match m.id {
                Some(_) => st.store.update_maintenance(&m)?,
                None => {
                    st.store.insert_maintenance(&m)?;
                }
            }
            ui.set_maintenance_editing(false);
            refresh_maintenance(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::MaintenanceSaved)
        })
    });

    let c = ctx.clone();
    ui.on_cancel_maintenance(move || {
        c.run(|st, ui| {
            ui.set_maintenance_editing(false);
            // Une facture jointe puis abandonnée ne doit pas rester dans le fichier.
            st.store.purge_orphan_attachments()?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_delete_maintenance(move || {
        c.run(|st, ui| {
            let id = ui.get_maintenance_form().id;
            if id > 0 {
                st.store.delete_maintenance(i64::from(id))?;
            }
            ui.set_maintenance_editing(false);
            refresh_maintenance(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::MaintenanceDeleted)
        })
    });
}

/// Nouvelle ligne de détail : catégorie « Autre », ignorée si laissée vide.
fn blank_item() -> ItemRow {
    ItemRow {
        category: ItemCategory::Other.index() as i32,
        ..Default::default()
    }
}

fn maintenance_from_form(st: &State, f: &MaintenanceForm) -> Result<Maintenance, Notice> {
    let date = date_field(&f.date)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let mut m = Maintenance::new(
        st.selected,
        date,
        MaintenanceKind::from_index(f.kind.max(0) as usize),
    );
    m.id = (f.id > 0).then_some(i64::from(f.id));
    m.km = km_field(&f.km)?;
    m.total_price = amount_field(&f.total)?;
    m.notes = non_empty(&f.notes);
    m.invoice_id = (f.invoice_id > 0).then_some(i64::from(f.invoice_id));
    m.provider_id = match non_empty(&f.garage) {
        Some(name) => Some(st.store.find_or_create_garage(&name)?),
        None => None,
    };
    for row in st.items.iter() {
        let part = non_empty(&row.part);
        let price = amount_field(&row.price)?;
        let category = ItemCategory::from_index(row.category.max(0) as usize);
        // Ligne laissée vide : ignorée.
        if category == ItemCategory::Other && part.is_none() && price.is_none() {
            continue;
        }
        m.items.push(MaintenanceItem {
            category,
            part,
            quantity: None,
            price,
        });
    }
    Ok(m)
}

fn refresh_maintenance(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let unit = unit_label(st);
    let mut total = 0;
    let rows: Vec<MaintenanceRow> = st
        .store
        .list_maintenance(st.selected)?
        .into_iter()
        .filter_map(|m| {
            let garage = m.provider_id.and_then(|p| st.store.provider_name(p).ok());
            if !m.matches(&st.search, garage.as_deref()) {
                return None;
            }
            let amount = m.effective_total();
            total += amount.unwrap_or(0);
            let mut cats: Vec<i32> = Vec::new();
            for it in &m.items {
                let c = it.category.index() as i32;
                if !cats.contains(&c) {
                    cats.push(c);
                }
            }
            Some(MaintenanceRow {
                id: m.id.unwrap_or_default() as i32,
                date: format_date(m.date).into(),
                km: m
                    .km
                    .map(|k| format!("{} {unit}", format_km(k)))
                    .unwrap_or_default()
                    .into(),
                kind: m.kind.index() as i32,
                garage: garage.unwrap_or_default().into(),
                total: amount.map(format_amount).unwrap_or_default().into(),
                categories: ModelRc::new(VecModel::from(cats)),
                notes: m
                    .notes
                    .as_deref()
                    .map(|n| n.lines().next().unwrap_or_default())
                    .unwrap_or_default()
                    .into(),
                invoice_id: m.invoice_id.unwrap_or_default() as i32,
            })
        })
        .collect();
    st.maintenance.set_vec(rows);
    ui.set_maintenance_total(format_amount(total).into());
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Kilométrage

fn install_odometer(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_add_reading(move |date, km| {
        c.run(|st, ui| {
            let date = date_field(&date)?.unwrap_or_else(today);
            let km = km_field(&km)?.ok_or_else(|| Notice::new(Msg::BadKm, ""))?;
            st.store.add_manual_reading(st.selected, date, km)?;
            refresh_readings(st, ui)?;
            done(Msg::ReadingAdded)
        })
    });

    let c = ctx.clone();
    ui.on_delete_reading(move |id| {
        c.run(|st, ui| {
            st.store.delete_manual_reading(i64::from(id))?;
            refresh_readings(st, ui)?;
            Ok(None)
        })
    });
}

fn refresh_readings(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let unit = unit_label(st);
    let mut rows: Vec<ReadingRow> = st
        .store
        .list_odometer_readings(st.selected)?
        .into_iter()
        .map(|r| ReadingRow {
            id: r.id.unwrap_or_default() as i32,
            date: format_date(r.date).into(),
            km: format!("{} {unit}", format_km(r.km)).into(),
            source: match r.source {
                OdometerSource::Maintenance => 0,
                OdometerSource::Fuel => 1,
                OdometerSource::Inspection => 2,
                OdometerSource::Manual => 3,
            },
        })
        .collect();
    rows.reverse(); // le plus récent en haut
    st.readings.set_vec(rows);
    let current = st.store.current_km(st.selected)?;
    ui.set_current_km(
        current
            .map(|k| format!("{} {unit}", format_km(k)))
            .unwrap_or_default()
            .into(),
    );
    ui.set_today(format_date(today()).into());
    Ok(())
}
