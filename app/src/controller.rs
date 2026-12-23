//! Branche les écrans Slint sur le fichier Rouage (`.rge`) : fichier, véhicules, photos,
//! entretiens, kilométrage.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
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
use rouage_storage::{NewAttachment, StorageError, Store, Trash};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};

mod alerts;
mod calendar;
mod costs;
mod dashboard;
mod dates;
mod drop;
mod export;
mod fleet;
mod fuel;
mod import;
mod inspections;
mod insurance;
mod invoice;
mod password;
mod providers;
mod recap;
mod records;
mod registration;
mod safety;
mod sale;
mod search;
mod stats;
mod tires;

use crate::files;
use crate::lock::{FileLock, Locked};
use crate::settings::{self, Settings};
use crate::{
    AlertRow, AppWindow, ExpenseRow, FineRow, FleetRow, FuelRow, InspectionRow, InsuranceRow,
    ItemRow, MaintenanceForm, MaintenanceRow, PhotoRow, ProviderRow, ReadingRow, RecentFile,
    RecordField, RecordRow, RegSection, SearchRow, TireRow, VehicleForm, VehicleRow,
    VehicleSummary,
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
    FileOpened = 21,
    FileCreated = 22,
    SavedAs = 23,
    FileMissing = 24,
    FileOpenFailed = 25,
    AlreadyOpen = 26,
    ProviderSaved = 27,
    ProviderDeleted = 28,
    InvoiceAttached = 29,
    DropNeedsVehicle = 30,
    DropUnsupported = 31,
    IntegrityOk = 32,
    Compacted = 33,
    BackupRestored = 34,
    InspectionSaved = 35,
    InspectionDeleted = 36,
    RuleSaved = 37,
    RuleDeleted = 38,
    RulesAdded = 39,
    RegistrationSaved = 40,
    VehicleUpdatedFromCard = 41,
    VehicleAlreadyMatchesCard = 42,
    ScanAttached = 43,
    RegistrationDeleted = 44,
    RegistrationInvalid = 45,
    OcrNeedsImage = 46,
    OcrDone = 47,
    OcrFailed = 48,
    OcrNothing = 49,
    OcrDownloadFailed = 50,
    FuelSaved = 51,
    FuelDeleted = 52,
    BadQuantity = 53,
    InsuranceSaved = 54,
    InsuranceDeleted = 55,
    FineSaved = 56,
    FineDeleted = 57,
    ExpenseSaved = 58,
    ExpenseDeleted = 59,
    BadPoints = 60,
    TiresSaved = 61,
    TiresDeleted = 62,
    BadTread = 63,
    BadDot = 64,
    PasswordAsked = 65,
    PasswordSet = 66,
    PasswordChanged = 67,
    PasswordRemoved = 68,
    AutostartOn = 69,
    AutostartOff = 70,
    AutostartFailed = 71,
    ReadingDeleted = 72,
    DeletionUndone = 73,
    UndoFailed = 74,
    OpenElsewhere = 75,
    MaybeOpenElsewhere = 76,
    ExportedNotOpened = 77,
    StillMissing = 78,
    FutureReading = 79,
    BackupFailed = 80,
    BackupDirSet = 81,
    BackupDirCleared = 82,
    JournalEmpty = 83,
    RecordSaved = 84,
    RecordDeleted = 85,
    FieldRequired = 86,
    PartUsed = 87,
    CalendarExported = 88,
    NotATable = 89,
    ImportUndone = 90,
    SaleFilePartial = 91,
    InvoiceRead = 92,
    InvoiceNothing = 93,
    InvoiceNoNews = 94,
}

/// Formulaire de saisie affiché en pleine page (même valeurs que la propriété `editor` d'app.slint).
struct Editor;

impl Editor {
    const NONE: i32 = 0;
    const MAINTENANCE: i32 = 1;
    const INSPECTION: i32 = 2;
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
            StorageError::FutureReading(date) => Self::new(Msg::FutureReading, format_date(date)),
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
    /// Fichier ouvert.
    path: PathBuf,
    settings: Settings,
    /// Recherche dans la liste des véhicules.
    vehicle_filter: String,
    /// -1 : aucun véhicule, 0 : nouveau véhicule, sinon l'id affiché.
    selected: i64,
    show_archived: bool,
    search: String,
    vehicles: Rc<VecModel<VehicleRow>>,
    photos: Rc<VecModel<PhotoRow>>,
    maintenance: Rc<VecModel<MaintenanceRow>>,
    items: Rc<VecModel<ItemRow>>,
    readings: Rc<VecModel<ReadingRow>>,
    providers: Rc<VecModel<ProviderRow>>,
    inspections: Rc<VecModel<InspectionRow>>,
    alerts: Rc<VecModel<AlertRow>>,
    upcoming: Rc<VecModel<AlertRow>>,
    /// Toutes les échéances des véhicules actifs, au dernier calcul (dashboard::refresh).
    all_alerts: RefCell<Vec<AlertRow>>,
    fleet_rows: Rc<VecModel<FleetRow>>,
    /// Résultats de la recherche générale, et l'écran que chacun ouvre.
    search_rows: Rc<VecModel<SearchRow>>,
    search_index: search::Index,
    search_hits: Vec<usize>,
    /// Import en cours de vérification, puis ce que le dernier import a ajouté.
    import: Option<import::Import>,
    imported: Option<import::Imported>,
    provider_search: String,
    /// Catégorie affichée dans le carnet d'adresses (`None` : toutes).
    provider_kind: Option<rouage_core::ProviderKind>,
    /// Carte grise du véhicule affiché, avec les saisies pas encore enregistrées.
    registration: rouage_core::RegistrationCard,
    registration_dirty: bool,
    registration_sections: Rc<VecModel<RegSection>>,
    fuel: Rc<VecModel<FuelRow>>,
    insurance: Rc<VecModel<InsuranceRow>>,
    fines: Rc<VecModel<FineRow>>,
    expenses: Rc<VecModel<ExpenseRow>>,
    tires: Rc<VecModel<TireRow>>,
    /// Fiches simples : type affiché, liste et champs du formulaire ouvert.
    record_kind: Option<rouage_core::RecordKind>,
    records: Rc<VecModel<RecordRow>>,
    record_fields: Rc<VecModel<RecordField>>,
    /// Travaux à prévoir dont l'entretien est en cours de saisie (bouton « Fait »).
    finishing_work: Option<i64>,
    /// Statistiques : véhicule affiché (aucun : tous), année, véhicules de la liste.
    stats_vehicle: Option<i64>,
    stats_year: Option<i16>,
    stats_vehicle_ids: Vec<i64>,
    /// Dernière date limite proposée pour l'amende en cours de saisie.
    fine_deadline_proposed: String,
    /// Fichier protégé dont on attend le mot de passe.
    unlock_path: Option<PathBuf>,
    /// Au lancement, le fichier à ouvrir était protégé : `store` n'est qu'une base vide en
    /// mémoire en attendant le mot de passe.
    placeholder: bool,
    /// Empêche une autre fenêtre d'ouvrir le même fichier.
    lock: Option<FileLock>,
    /// Pourquoi la copie de sécurité de l'ouverture n'a pas pu être faite.
    backup_error: Option<String>,
    /// Fichier abîmé dont on propose de restaurer la copie (aucun : le fichier ouvert).
    restore_from: Option<PathBuf>,
    /// Dernière suppression, annulable tant que son message est affiché.
    undo: Option<Undo>,
    /// L'action en cours vient de supprimer quelque chose : son message propose « Annuler ».
    undo_offered: bool,
    /// Valeurs du formulaire en pleine page à son ouverture : « Annuler » demande confirmation
    /// si elles ont changé.
    editor_initial: EditorValues,
}

/// Contenu d'un formulaire en pleine page.
#[derive(PartialEq, Default)]
enum EditorValues {
    #[default]
    None,
    Maintenance(MaintenanceForm, Vec<ItemRow>),
    Inspection(crate::InspectionForm),
}

fn editor_values(st: &State, ui: &AppWindow, editor: i32) -> EditorValues {
    match editor {
        Editor::MAINTENANCE => {
            EditorValues::Maintenance(ui.get_maintenance_form(), st.items.iter().collect())
        }
        Editor::INSPECTION => EditorValues::Inspection(ui.get_inspection_form()),
        _ => EditorValues::None,
    }
}

/// Affiche un formulaire en pleine page et retient ses valeurs de départ.
fn open_editor(st: &mut State, ui: &AppWindow, editor: i32) {
    st.editor_initial = editor_values(st, ui, editor);
    ui.set_editor(editor);
}

/// Ce qu'il faut pour annuler la dernière suppression.
struct Undo {
    trash: Trash,
    /// Véhicule affiché au moment de la suppression (ou véhicule supprimé), à réafficher.
    vehicle: i64,
}

/// Relève ce que la suppression de la ligne `id` de `table` va effacer, pour pouvoir l'annuler.
fn keep_for_undo(st: &mut State, table: &str, id: i64) -> Result<(), Notice> {
    let trash = st.store.snapshot(table, id)?;
    st.undo = Some(Undo {
        trash,
        vehicle: st.selected,
    });
    st.undo_offered = true;
    Ok(())
}

impl State {
    fn new(store: Store, path: PathBuf, settings: Settings, placeholder: bool) -> Self {
        State {
            store,
            path,
            settings,
            vehicle_filter: String::new(),
            selected: -1,
            show_archived: false,
            search: String::new(),
            vehicles: Rc::new(VecModel::default()),
            photos: Rc::new(VecModel::default()),
            maintenance: Rc::new(VecModel::default()),
            items: Rc::new(VecModel::default()),
            readings: Rc::new(VecModel::default()),
            providers: Rc::new(VecModel::default()),
            inspections: Rc::new(VecModel::default()),
            alerts: Rc::new(VecModel::default()),
            upcoming: Rc::new(VecModel::default()),
            all_alerts: RefCell::default(),
            fleet_rows: Rc::new(VecModel::default()),
            search_rows: Rc::new(VecModel::default()),
            search_index: search::Index::default(),
            search_hits: Vec::new(),
            import: None,
            imported: None,
            provider_search: String::new(),
            provider_kind: None,
            registration: rouage_core::RegistrationCard::default(),
            registration_dirty: false,
            registration_sections: Rc::new(VecModel::default()),
            fuel: Rc::new(VecModel::default()),
            insurance: Rc::new(VecModel::default()),
            fines: Rc::new(VecModel::default()),
            expenses: Rc::new(VecModel::default()),
            tires: Rc::new(VecModel::default()),
            record_kind: None,
            records: Rc::new(VecModel::default()),
            record_fields: Rc::new(VecModel::default()),
            finishing_work: None,
            stats_vehicle: None,
            stats_year: None,
            stats_vehicle_ids: Vec::new(),
            fine_deadline_proposed: String::new(),
            unlock_path: None,
            placeholder,
            lock: None,
            backup_error: None,
            restore_from: None,
            undo: None,
            undo_offered: false,
            editor_initial: EditorValues::None,
        }
    }
}

/// Lancement au démarrage de l'ordinateur : notification des échéances des fichiers suivis, sans
/// fenêtre. D'un fichier protégé, on ne peut que rappeler qu'il faut l'ouvrir.
pub fn notify_only(settings: &Settings) {
    // Un fichier absent (disque débranché) est sauté : `Store::open` en créerait un vide.
    for path in settings.watched.iter().filter(|p| p.is_file()) {
        match Store::open(path) {
            Ok(store) => {
                let st = State::new(store, path.clone(), settings.clone(), false);
                dashboard::notify_due_blocking(&st);
            }
            Err(StorageError::PasswordRequired) => crate::notify::show_blocking(
                "Rouage",
                &crate::i18n::trf(
                    "« {} » est protégé : ouvrez-le pour voir ses échéances.",
                    &[&file_label(path)],
                ),
            ),
            Err(e) => {
                crate::journal::note(&format!("échéances de {} illisibles : {e}", path.display()))
            }
        }
    }
}

/// À appeler à la fermeture de la fenêtre.
pub struct Closing(Rc<RefCell<State>>);

impl Closing {
    pub fn run(self) {
        safety::closing_copy(&self.0.borrow());
    }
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
        let (outcome, offered) = {
            let mut st = self.state.borrow_mut();
            st.undo_offered = false;
            let outcome = action(&mut st, &ui);
            (outcome, st.undo_offered)
        };
        match outcome {
            Ok(None) => {}
            Ok(Some(Notice(msg, a, b))) => {
                set_status(&ui, msg, &a, &b);
                // « Annuler » n'est proposé que sur le message de la suppression elle-même.
                if offered {
                    ui.set_undo_tick(ui.get_status_tick());
                }
            }
            Err(Notice(msg, a, b)) => {
                // Erreurs techniques seulement : une date mal saisie n'a rien à faire au journal.
                if matches!(
                    msg,
                    Msg::Error | Msg::FileOpenFailed | Msg::OpenFailed | Msg::OcrFailed
                ) {
                    crate::journal::note(&format!("{a} {b}"));
                }
                set_status(&ui, msg, &a, &b)
            }
        }
    }
}

fn set_status(ui: &AppWindow, msg: Msg, a: &str, b: &str) {
    ui.set_status_code(msg as i32);
    ui.set_status_tick(ui.get_status_tick().wrapping_add(1));
    ui.set_status_a(a.into());
    ui.set_status_b(b.into());
}

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// Fichier du lancement.
pub struct Start {
    pub store: Store,
    pub path: PathBuf,
    pub state: StartState,
}

/// Dans les deux derniers cas, `Start::store` n'est qu'une base vide en mémoire, remplacée dès
/// qu'un fichier est ouvert.
pub enum StartState {
    Ready(FileLock),
    /// Protégé : le mot de passe sera demandé dans la fenêtre.
    Protected,
    /// Pas ouvert, avec la raison à afficher : un autre fichier n'est jamais ouvert à la place.
    Failed(String),
}

pub fn install(ui: &AppWindow, start: Start, mut settings: Settings) -> Closing {
    let Start {
        store,
        path,
        state: start,
    } = start;
    // Pièces jointes laissées par une saisie abandonnée lors d'un lancement précédent.
    let _ = store.purge_orphan_attachments();
    let _ = files::fix_thumbnails(&store);
    settings.push_recent(&path);
    settings.save();
    ui.set_theme_mode(settings.theme);

    let placeholder = !matches!(start, StartState::Ready(_));
    let mut state = State::new(store, path, settings, placeholder);
    ui.set_vehicles(ModelRc::from(state.vehicles.clone()));
    ui.set_photos(ModelRc::from(state.photos.clone()));
    ui.set_maintenance(ModelRc::from(state.maintenance.clone()));
    ui.set_maintenance_items(ModelRc::from(state.items.clone()));
    ui.set_readings(ModelRc::from(state.readings.clone()));
    ui.set_providers(ModelRc::from(state.providers.clone()));
    ui.set_inspections(ModelRc::from(state.inspections.clone()));
    ui.set_alerts(ModelRc::from(state.alerts.clone()));
    ui.set_upcoming(ModelRc::from(state.upcoming.clone()));
    ui.set_fleet_rows(ModelRc::from(state.fleet_rows.clone()));
    ui.set_search_rows(ModelRc::from(state.search_rows.clone()));
    ui.set_registration_sections(ModelRc::from(state.registration_sections.clone()));
    ui.set_fuel_rows(ModelRc::from(state.fuel.clone()));
    ui.set_insurance_rows(ModelRc::from(state.insurance.clone()));
    ui.set_fines(ModelRc::from(state.fines.clone()));
    ui.set_expenses(ModelRc::from(state.expenses.clone()));
    ui.set_tires(ModelRc::from(state.tires.clone()));
    ui.set_records(ModelRc::from(state.records.clone()));
    ui.set_record_fields(ModelRc::from(state.record_fields.clone()));
    providers::refresh(&state, ui);
    ui.set_today(format_date(today()).into());
    show_file(&state, ui);
    refresh_vehicles(&state);
    let _ = select_first(&mut state, ui);
    show_home(&state, ui);

    let ctx = Ctx {
        state: Rc::new(RefCell::new(state)),
        ui: ui.as_weak(),
    };

    ui.on_plate_ok(|p| p.trim().is_empty() || is_siv_plate(&normalize_plate(&p)));
    ui.on_vin_ok(|v| v.trim().is_empty() || is_valid_vin(&v.trim().to_ascii_uppercase()));

    install_file(ui, &ctx);
    install_vehicles(ui, &ctx);
    install_photos(ui, &ctx);
    install_maintenance(ui, &ctx);
    install_odometer(ui, &ctx);
    providers::install(ui, &ctx);
    inspections::install(ui, &ctx);
    registration::install(ui, &ctx);
    fuel::install(ui, &ctx);
    insurance::install(ui, &ctx);
    costs::install(ui, &ctx);
    tires::install(ui, &ctx);
    dates::install(ui);
    records::install(ui, &ctx);
    stats::install(ui, &ctx);
    recap::install(ui, &ctx);
    export::install(ui, &ctx);
    alerts::install(ui, &ctx);
    dashboard::install(ui, &ctx);
    calendar::install(ui, &ctx);
    fleet::install(ui, &ctx);
    search::install(ui, &ctx);
    import::install(ui, &ctx);
    sale::install(ui, &ctx);
    invoice::install(ui, &ctx);
    drop::install(ui, &ctx);
    safety::install(ui, &ctx);
    password::install(ui, &ctx);
    {
        let mut st = ctx.state.borrow_mut();
        ui.set_notifications_enabled(st.settings.notifications);
        ui.set_animations_enabled(st.settings.animations);
        ui.set_language(lang_code().into());
        match start {
            StartState::Ready(lock) => {
                let other = lock.other.clone();
                st.lock = Some(lock);
                safety::check(&mut st, ui);
                on_file_ready(&st, ui);
                if let Some(other) = other {
                    set_status(ui, Msg::MaybeOpenElsewhere, &other, "");
                } else if let Some(e) = &st.backup_error {
                    set_status(ui, Msg::BackupFailed, e, "");
                }
            }
            StartState::Protected => {
                let path = st.path.clone();
                password::ask(&mut st, ui, &path);
            }
            StartState::Failed(problem) => {
                let path = st.path.clone();
                safety::show_problem(&mut st, ui, &path, &problem);
            }
        }
    }
    ui.set_backup_dir(
        ctx.state
            .borrow()
            .settings
            .backup_dir
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default()
            .into(),
    );
    let c = ctx.clone();
    ui.on_autostart_changed(move |on| {
        c.run(|st, ui| {
            // Rouage n'était plus lancé au démarrage : les fichiers suivis avant ne le sont plus.
            if !crate::autostart::is_enabled() {
                st.settings.watched.clear();
            }
            let path = st.path.clone();
            st.settings.set_watched(&path, on);
            st.settings.save();
            crate::autostart::set_enabled(!st.settings.watched.is_empty())
                .map_err(|e| Notice::new(Msg::AutostartFailed, e.to_string()))?;
            ui.set_autostart_enabled(on);
            Ok(Some(if on {
                Notice::new(Msg::AutostartOn, file_label(&st.path))
            } else {
                Notice::new(Msg::AutostartOff, file_label(&st.path))
            }))
        })
    });

    let c = ctx.clone();
    ui.on_notifications_changed(move |on| {
        c.run(|st, _| {
            st.settings.notifications = on;
            st.settings.save();
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_animations_changed(move |on| {
        c.run(|st, _| {
            st.settings.animations = on;
            st.settings.save();
            Ok(None)
        })
    });

    Closing(ctx.state)
}

// ---------------------------------------------------------------------------------------------
// Fichier : nouveau, ouvrir, récents, enregistrer sous

fn install_file(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_new_file(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_new_rouage_file(st.path.parent(), "mes-vehicules.rge")
            else {
                return Ok(None);
            };
            if same_file(&path, &st.path) {
                return Err(Notice::new(Msg::AlreadyOpen, ""));
            }
            // La boîte de dialogue a déjà fait confirmer le remplacement d'un fichier existant.
            let lock = lock(&path)?;
            Store::create(&path)?;
            drop(lock);
            switch_to(st, ui, &path)?;
            Ok(Some(Notice::new(Msg::FileCreated, file_label(&path))))
        })
    });

    let c = ctx.clone();
    ui.on_open_file(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_rouage_file(st.path.parent()) else {
                return Ok(None);
            };
            open_path(st, ui, &path)
        })
    });

    let c = ctx.clone();
    ui.on_open_recent(move |path| {
        c.run(|st, ui| {
            let path = PathBuf::from(path.as_str());
            if !path.is_file() {
                st.settings.remove_recent(&path);
                st.settings.save();
                show_file(st, ui);
                return Err(Notice::new(Msg::FileMissing, file_label(&path)));
            }
            open_path(st, ui, &path)
        })
    });

    let c = ctx.clone();
    ui.on_clear_recent(move || {
        c.run(|st, ui| {
            st.settings.recent.clear();
            // Le fichier ouvert reste dans la liste.
            let current = st.path.clone();
            st.settings.push_recent(&current);
            st.settings.save();
            show_file(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_as(move || {
        c.run(|st, ui| {
            let name = st
                .path
                .file_stem()
                .map(|s| format!("{} (copie).rge", s.to_string_lossy()))
                .unwrap_or_else(|| "mes-vehicules.rge".into());
            let Some(path) = files::pick_new_rouage_file(st.path.parent(), &name) else {
                return Ok(None);
            };
            if same_file(&path, &st.path) {
                return Err(Notice::new(Msg::AlreadyOpen, ""));
            }
            ui.set_editor(Editor::NONE);
            // Copie cohérente de tout le fichier, puis on continue de travailler sur la copie.
            let lock = lock(&path)?;
            st.store.backup_to(&path)?;
            drop(lock);
            switch_to(st, ui, &path)?;
            Ok(Some(Notice::new(Msg::SavedAs, file_label(&path))))
        })
    });

    let c = ctx.clone();
    ui.on_show_in_folder(move || {
        c.run(|st, _| {
            files::show_in_folder(&st.path)
                .map_err(|e| Notice::new(Msg::OpenFailed, e.to_string()))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_open_url(move |url| {
        c.run(|_, _| {
            open::that_detached(url.as_str())
                .map_err(|e| Notice::new(Msg::OpenFailed, e.to_string()))?;
            Ok(None)
        })
    });

    ui.on_quit(|| {
        let _ = slint::quit_event_loop();
    });

    let c = ctx.clone();
    ui.on_language_changed(move |lang| {
        c.run(|st, ui| {
            if lang == lang_code() {
                return Ok(None);
            }
            st.settings.language = lang.to_string();
            st.settings.save();
            crate::i18n::set_language(&lang);
            ui.set_language(lang);
            // Les textes produits en Rust (listes, montants, échéances) suivent la langue.
            refresh_vehicles(st);
            providers::refresh(st, ui);
            let editor = ui.get_editor();
            select(st, ui, st.selected)?;
            ui.set_editor(editor);
            records::refresh(st, ui)?;
            dashboard::refresh(st, ui);
            stats::refresh(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_set_fleet(move |on| {
        c.run(|st, ui| {
            // Change seulement ce qui est affiché : aucune donnée n'est effacée.
            st.store
                .set_setting(LEVEL_KEY, if on { "fleet" } else { "personal" })?;
            ui.set_fleet(on);
            alerts::refresh(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_theme_changed(move |mode| {
        c.run(|st, _| {
            st.settings.theme = mode;
            st.settings.save();
            Ok(None)
        })
    });
}

/// Au lancement, une fois le fichier ouvert : échéances et notification.
fn on_file_ready(st: &State, ui: &AppWindow) {
    dashboard::purge_snoozes(st);
    alerts::refresh(st, ui).ok();
    if st.settings.notifications {
        dashboard::notify_due(st);
    }
}

/// Langue en cours : `"en"` ou `"fr"`.
fn lang_code() -> &'static str {
    if crate::i18n::is_english() {
        "en"
    } else {
        "fr"
    }
}

/// Ouvre un fichier existant à la place du fichier courant.
fn open_path(st: &mut State, ui: &AppWindow, path: &Path) -> Outcome {
    if !st.placeholder && same_file(path, &st.path) {
        return Err(Notice::new(Msg::AlreadyOpen, ""));
    }
    switch_to(st, ui, path)?;
    Ok(Some(opened(st, path)))
}

/// Message d'un fichier qui vient d'être ouvert.
fn opened(st: &State, path: &Path) -> Notice {
    match st.lock.as_ref().and_then(|l| l.other.clone()) {
        Some(other) => Notice::new(Msg::MaybeOpenElsewhere, other),
        None => match &st.backup_error {
            Some(e) => Notice::new(Msg::BackupFailed, e),
            None => Notice::new(Msg::FileOpened, file_label(path)),
        },
    }
}

/// Réserve le fichier à cette fenêtre.
fn lock(path: &Path) -> Result<FileLock, Notice> {
    FileLock::acquire(path).map_err(|Locked| Notice::new(Msg::OpenElsewhere, file_label(path)))
}

/// Remplace le fichier ouvert ; en cas d'échec, le fichier courant reste ouvert.
/// Un fichier protégé par mot de passe ouvre la demande de mot de passe (sauf s'il a le même
/// mot de passe que le fichier courant, comme une copie « Enregistrer sous »).
fn switch_to(st: &mut State, ui: &AppWindow, path: &Path) -> Result<(), Notice> {
    let store = match Store::open(path) {
        Err(StorageError::PasswordRequired) => {
            match st
                .store
                .password()
                .and_then(|p| Store::open_with_password(path, p).ok())
            {
                Some(store) => store,
                None => {
                    password::ask(st, ui, path);
                    return Err(Notice::new(Msg::PasswordAsked, file_label(path)));
                }
            }
        }
        Err(e) => {
            if matches!(e, StorageError::Damaged) {
                let text = crate::i18n::trf(
                    "Impossible d'ouvrir « {} » : {}",
                    &[&file_label(path), &e.to_string()],
                );
                safety::show_problem(st, ui, path, &text);
            }
            return Err(Notice(Msg::FileOpenFailed, file_label(path), e.to_string()));
        }
        Ok(store) => store,
    };
    use_store(st, ui, store, path)
}

/// Fait de `store` (ouvert depuis `path`) le fichier courant.
fn use_store(st: &mut State, ui: &AppWindow, store: Store, path: &Path) -> Result<(), Notice> {
    let lock = lock(path)?;
    safety::closing_copy(st);
    st.lock = Some(lock);
    st.restore_from = None;
    let _ = files::fix_thumbnails(&store);
    ui.set_start_problem(SharedString::default());
    // Facture jointe à une saisie abandonnée dans l'ancien fichier.
    let _ = st.store.purge_orphan_attachments();
    let _ = store.purge_orphan_attachments();
    st.store = store;
    let was_placeholder = std::mem::replace(&mut st.placeholder, false);
    st.unlock_path = None;
    ui.set_password_mode(0);
    st.path = settings::absolute(path);
    ui.set_file_protected(st.store.is_protected());
    st.settings.push_recent(path);
    st.settings.save();
    st.vehicle_filter.clear();
    ui.set_vehicle_filter(SharedString::default());
    ui.set_editor(Editor::NONE);
    ui.set_section(0);
    providers::reset(st, ui);
    show_file(st, ui);
    refresh_vehicles(st);
    safety::check(st, ui);
    select_first(st, ui)?;
    show_home(st, ui);
    if was_placeholder {
        on_file_ready(st, ui);
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => settings::absolute(a) == settings::absolute(b),
    }
}

fn file_label(path: &Path) -> String {
    files::file_name(path)
}

/// Titre de la fenêtre, chemin du fichier et fichiers récents.
fn show_file(st: &State, ui: &AppWindow) {
    ui.set_file_path(st.path.display().to_string().into());
    ui.set_file_name(file_label(&st.path).into());
    ui.set_autostart_enabled(crate::autostart::is_enabled() && st.settings.is_watched(&st.path));
    let recent: Vec<RecentFile> = st
        .settings
        .recent
        .iter()
        .map(|p| RecentFile {
            path: p.display().to_string().into(),
            name: file_label(p).into(),
            folder: p
                .parent()
                .map(|d| d.display().to_string())
                .unwrap_or_default()
                .into(),
        })
        .collect();
    ui.set_recent_files(ModelRc::new(VecModel::from(recent)));
    ui.set_fleet(is_fleet(st));
}

/// Section « Tous les véhicules » d'app.slint.
const FLEET_SECTION: i32 = 7;

/// Réglage du fichier : niveau d'options « Petit parc ».
const LEVEL_KEY: &str = "level";

fn is_fleet(st: &State) -> bool {
    st.store.setting(LEVEL_KEY).ok().flatten().as_deref() == Some("fleet")
}

/// Affiche le premier véhicule de la liste, ou l'accueil si elle est vide.
/// Page d'accueil d'un fichier : le tableau de bord s'il contient des véhicules.
fn show_home(st: &State, ui: &AppWindow) {
    if st.vehicles.row_count() > 0 {
        ui.set_section(2);
    }
}

fn select_first(st: &mut State, ui: &AppWindow) -> Result<(), Notice> {
    let first = st.vehicles.iter().next().map_or(-1, |v| i64::from(v.id));
    select(st, ui, first)
}

// ---------------------------------------------------------------------------------------------
// Véhicules

fn install_vehicles(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_editor_changed(move || {
        let (Some(ui), Ok(st)) = (c.ui.upgrade(), c.state.try_borrow()) else {
            return false;
        };
        editor_values(&st, &ui, ui.get_editor()) != st.editor_initial
    });

    let c = ctx.clone();
    ui.on_undo_delete(move || {
        c.run(|st, ui| {
            let Some(undo) = st.undo.take() else {
                return Ok(None);
            };
            st.store
                .restore(&undo.trash)
                .map_err(|e| Notice::new(Msg::UndoFailed, e.to_string()))?;
            refresh_vehicles(st);
            providers::refresh(st, ui);
            providers::refresh_names(st, ui);
            let (editor, shown) = (ui.get_editor(), st.selected);
            if undo.vehicle > 0 {
                select(st, ui, undo.vehicle)?;
            } else {
                records::refresh(st, ui)?;
                dashboard::refresh(st, ui);
            }
            // Un formulaire ouvert entre-temps sur le même véhicule reste ouvert.
            if undo.vehicle == shown {
                ui.set_editor(editor);
            }
            done(Msg::DeletionUndone)
        })
    });

    let c = ctx.clone();
    ui.on_select_vehicle(move |id| {
        c.run(|st, ui| {
            ui.set_section(0);
            show(st, ui, i64::from(id))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_new_vehicle(move || {
        c.run(|st, ui| {
            ui.set_section(0);
            st.selected = 0;
            ui.set_selected_id(0);
            ui.set_vehicle_form(form_from_vehicle(&Vehicle::new(VehicleKind::Car, "")));
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_filter_vehicles(move |text| {
        c.run(|st, _| {
            st.vehicle_filter = text.to_string();
            refresh_vehicles(st);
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
            keep_for_undo(st, "vehicle", st.selected)?;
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
    let filter = st.vehicle_filter.trim().to_lowercase();
    let rows: Vec<VehicleRow> = list
        .into_iter()
        .filter(|v| {
            filter.is_empty()
                || [
                    Some(&v.name),
                    v.plate.as_ref(),
                    v.make.as_ref(),
                    v.model.as_ref(),
                ]
                .into_iter()
                .flatten()
                .any(|s| s.to_lowercase().contains(&filter))
        })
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
                alert: dashboard::vehicle_level(st, v.id.unwrap_or_default()),
            }
        })
        .collect();
    st.vehicles.set_vec(rows);
}

/// Affiche le véhicule `id` et recalcule toutes les échéances : après une modification.
fn select(st: &mut State, ui: &AppWindow, id: i64) -> Result<(), Notice> {
    show(st, ui, id)?;
    alerts::refresh(st, ui)
}

/// Affiche le véhicule `id` dans tous les onglets (-1 : aucun).
fn show(st: &mut State, ui: &AppWindow, id: i64) -> Result<(), Notice> {
    st.selected = id;
    st.search.clear();
    ui.set_maintenance_search(SharedString::default());
    ui.set_editor(Editor::NONE);
    if id <= 0 {
        st.selected = -1;
        ui.set_selected_id(-1);
        return Ok(());
    }
    let v = st.store.get_vehicle(id)?;
    ui.set_vehicle_form(form_from_vehicle(&v));
    ui.set_distance_unit(unit_label(st).into());
    refresh_photos(st)?;
    refresh_main_photo(st, ui);
    refresh_maintenance(st, ui)?;
    show_readings(st, ui)?;
    registration::refresh(st, ui)?;
    fuel::refresh(st, ui)?;
    insurance::refresh(st, ui)?;
    costs::refresh(st, ui)?;
    tires::refresh(st, ui)?;
    inspections::refresh(st, ui)?;
    alerts::show(st)?;
    recap::refresh(st, ui)?;
    records::refresh(st, ui)?;
    ui.set_selected_id(id as i32);
    Ok(())
}

fn form_from_vehicle(v: &Vehicle) -> VehicleForm {
    let amount = |a: Option<i64>| a.map(amount_for_input).unwrap_or_default().into();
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
        purchase_price: amount(v.purchase_price),
        purchase_km: v
            .purchase_km
            .map(|k| k.to_string())
            .unwrap_or_default()
            .into(),
        first_registration: v
            .first_registration
            .map(format_date)
            .unwrap_or_default()
            .into(),
        archived: v.archived,
        monthly_payment: amount(v.monthly_payment),
        estimated_value: amount(v.estimated_value),
        sale_date: v.sale_date.map(format_date).unwrap_or_default().into(),
        sale_price: amount(v.sale_price),
        yearly_budget: amount(v.yearly_budget),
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
    v.first_registration = date_field(&f.first_registration)?;
    v.monthly_payment = amount_field(&f.monthly_payment)?;
    v.estimated_value = amount_field(&f.estimated_value)?;
    v.sale_date = date_field(&f.sale_date)?;
    v.sale_price = amount_field(&f.sale_price)?;
    v.yearly_budget = amount_field(&f.yearly_budget)?;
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

/// Photo principale affichée en tête de la page du véhicule.
fn refresh_main_photo(st: &State, ui: &AppWindow) {
    let photo = st
        .store
        .get_vehicle(st.selected)
        .ok()
        .and_then(|v| v.main_photo_id)
        .and_then(|id| st.store.attachment_thumbnail(id).ok().flatten())
        .and_then(|t| files::to_slint_image(&t));
    ui.set_selected_has_photo(photo.is_some());
    ui.set_selected_photo(photo.unwrap_or_default());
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
        c.run(|st, ui| {
            let paths = files::pick_images();
            if paths.is_empty() {
                return Ok(None);
            }
            add_photo_files(st, ui, &paths)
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
        c.run(|st, ui| {
            st.store.set_main_photo(st.selected, Some(i64::from(att)))?;
            refresh_photos(st)?;
            refresh_vehicles(st);
            refresh_main_photo(st, ui);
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
        c.run(|st, ui| {
            keep_for_undo(st, "vehicle_photo", i64::from(id))?;
            if let Some(u) = st.undo.as_mut() {
                st.store
                    .remember_column(&mut u.trash, "vehicle", st.selected, "main_photo_id")?;
            }
            st.store.delete_vehicle_photo(i64::from(id))?;
            refresh_photos(st)?;
            refresh_vehicles(st);
            refresh_main_photo(st, ui);
            done(Msg::PhotoRemoved)
        })
    });

    let c = ctx.clone();
    ui.on_open_attachment(move |id| {
        c.run(|st, _| {
            let info = st.store.attachment_info(i64::from(id))?;
            if !files::can_open(&info.file_name) {
                return export_attachment(st, info.id, Msg::ExportedNotOpened);
            }
            let data = st.store.attachment_data(info.id)?;
            files::open_with_default_app(&info.file_name, &data)
                .map_err(|e| Notice::new(Msg::OpenFailed, e.to_string()))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_export_attachment(move |id| {
        c.run(|st, _| export_attachment(st, i64::from(id), Msg::Exported))
    });
}

/// Copie une pièce jointe à l'endroit choisi par l'utilisateur.
fn export_attachment(st: &State, id: i64, success: Msg) -> Outcome {
    let info = st.store.attachment_info(id)?;
    let Some(dest) = files::pick_export_path(&info.file_name) else {
        return Ok(None);
    };
    let data = st.store.attachment_data(info.id)?;
    std::fs::write(&dest, data).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
    Ok(Some(Notice::new(success, dest.display().to_string())))
}

/// Ajoute des images à la galerie du véhicule affiché.
fn add_photo_files(st: &mut State, ui: &AppWindow, paths: &[PathBuf]) -> Outcome {
    let mut added = 0;
    for path in paths {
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
    refresh_main_photo(st, ui);
    Ok(Some(Notice::new(Msg::PhotosAdded, added.to_string())))
}

/// Enregistre un document (PDF ou image) dans le fichier et renvoie son id et son nom.
fn import_document(st: &State, path: &Path) -> Result<(i64, String), Notice> {
    let name = files::file_name(path);
    let bytes = std::fs::read(path).map_err(|_| Notice::new(Msg::Unreadable, &name))?;
    let mime = files::mime_for(path);
    let thumb = files::is_image_mime(mime)
        .then(|| files::make_thumbnail(&bytes))
        .flatten();
    let id = st.store.add_attachment(&NewAttachment {
        file_name: &name,
        mime_type: mime,
        data: &bytes,
        thumbnail: thumb.as_deref(),
    })?;
    Ok((id, name))
}

/// Document que la lecture automatique peut essayer de lire.
fn is_readable(mime: &str) -> bool {
    mime == "application/pdf" || files::is_image_mime(mime)
}

/// Joint un document comme facture de l'entretien en cours de saisie.
fn attach_invoice_file(st: &State, ui: &AppWindow, path: &Path) -> Outcome {
    let (id, name) = import_document(st, path)?;
    let mut form = ui.get_maintenance_form();
    form.invoice_id = id as i32;
    form.invoice_name = name.into();
    form.invoice_readable = is_readable(files::mime_for(path));
    ui.set_maintenance_form(form);
    invoice::attached(st, ui)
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
    ui.on_sort_maintenance(move || {
        c.run(|st, ui| {
            refresh_maintenance(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_new_maintenance(move || {
        c.run(|st, ui| {
            start_new_maintenance(st, ui);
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
            let (invoice_name, invoice_readable) = m
                .invoice_id
                .and_then(|i| st.store.attachment_info(i).ok())
                .map(|i| (i.file_name, is_readable(&i.mime_type)))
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
                invoice_readable,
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
            open_editor(st, ui, Editor::MAINTENANCE);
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
            attach_invoice_file(st, ui, &path)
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
                    records::work_finished(st)?;
                }
            }
            records::refresh(st, ui)?;
            ui.set_editor(Editor::NONE);
            refresh_maintenance(st, ui)?;
            refresh_readings(st, ui)?;
            providers::refresh_names(st, ui);
            done(Msg::MaintenanceSaved)
        })
    });

    let c = ctx.clone();
    ui.on_cancel_maintenance(move || {
        c.run(|st, ui| {
            ui.set_editor(Editor::NONE);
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
                keep_for_undo(st, "maintenance", i64::from(id))?;
                st.store.delete_maintenance(i64::from(id))?;
            }
            ui.set_editor(Editor::NONE);
            refresh_maintenance(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::MaintenanceDeleted)
        })
    });
}

/// Résumé en tête de page : dernier entretien et dépenses, sans tenir compte de la recherche.
fn summary(st: &State, all: &[Maintenance]) -> VehicleSummary {
    let spent: i64 = all.iter().filter_map(|m| m.effective_total()).sum();
    let last = all.iter().max_by_key(|m| (m.date, m.id));
    VehicleSummary {
        last_date: last.map(|m| format_date(m.date)).unwrap_or_default().into(),
        last_kind: last.map_or(0, |m| m.kind.index() as i32),
        last_garage: last
            .and_then(|m| m.provider_id)
            .and_then(|p| st.store.provider_name(p).ok())
            .unwrap_or_default()
            .into(),
        spent: format_amount(spent).into(),
        count: all.len() as i32,
    }
}

/// Ouvre le formulaire d'un nouvel entretien, daté du jour.
fn start_new_maintenance(st: &mut State, ui: &AppWindow) {
    ui.set_maintenance_form(MaintenanceForm {
        date: format_date(today()).into(),
        ..Default::default()
    });
    st.finishing_work = None;
    st.items.set_vec(vec![blank_item()]);
    open_editor(st, ui, Editor::MAINTENANCE);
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
    let mut all = st.store.list_maintenance(st.selected)?;
    ui.set_summary(summary(st, &all));
    // Déjà triés par date, du plus récent au plus ancien ; à valeur égale, cet ordre reste.
    match ui.get_maintenance_sort() {
        1 => all.sort_by_key(|m| std::cmp::Reverse(m.km)),
        2 => all.sort_by_key(|m| std::cmp::Reverse(m.effective_total())),
        _ => {}
    }
    if !ui.get_maintenance_descending() {
        all.reverse();
    }
    let mut total = 0;
    let rows: Vec<MaintenanceRow> = all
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
            keep_for_undo(st, "odometer_reading", i64::from(id))?;
            st.store.delete_manual_reading(i64::from(id))?;
            refresh_readings(st, ui)?;
            done(Msg::ReadingDeleted)
        })
    });
}

/// Relevés du compteur, et les échéances qui en dépendent.
fn refresh_readings(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    show_readings(st, ui)?;
    alerts::refresh(st, ui)
}

fn show_readings(st: &State, ui: &AppWindow) -> Result<(), Notice> {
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
