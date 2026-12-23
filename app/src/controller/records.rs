//! Fiches simples (voir `rouage_core::record`) : textes, liste, formulaire, chiffres et rappels de
//! chaque type. L'écran est commun (pages/records.slint).

use jiff::civil::Date;
use rouage_core::input::{amount_for_input, format_amount, format_date, format_km, non_empty};
use rouage_core::record::{FieldType, FieldValue, Record, RecordKind};
use rouage_core::{Energy, Vehicle, mileage};
use slint::{Model, ModelRc, SharedString, VecModel};

use super::{
    Ctx, Msg, Notice, Outcome, State, amount_field, date_field, done, import_document, km_field,
    today,
};
use crate::i18n::{tr, trf};
use crate::pdf::{Align, Column, Report, Table};
use crate::{
    AlertRow, AppWindow, MaintenanceForm, RecordField, RecordForm, RecordLine, RecordRow,
    RecordStat, RecordsView, files,
};

/// Identifiant d'une ligne d'alerte : -(BASE + id de la fiche).
pub(super) const WORK_BASE: i32 = 300_000;
pub(super) const DOCUMENT_BASE: i32 = 400_000;
const DRIVER_BASE: i32 = 500_000;

/// Préavis par défaut, en jours.
const WARN_DAYS: i64 = 30;
/// Renouveler un permis demande plusieurs semaines.
const LICENCE_WARN_DAYS: i64 = 90;
/// Préavis des travaux prévus à un kilométrage.
const WARN_KM: i64 = 1_000;

// ---------------------------------------------------------------------------------------------
// Textes

/// Intitulé d'un champ.
fn label(kind: RecordKind, key: &str) -> String {
    use RecordKind::{Claim, Document, Driver, Handover, Part, Trip, Work};
    match (kind, key) {
        (Work, "title") => tr("Travaux"),
        (Document, "title") => tr("Nom du document"),
        (Driver | Part, "name") => tr("Nom"),
        (Work | Claim, "status") => tr("État"),
        (_, "priority") => tr("Priorité"),
        (Work, "date") => tr("Prévu le"),
        (Document, "date") => tr("Date du document"),
        (_, "date") => tr("Date"),
        (Work, "km") => tr("Prévu à (compteur)"),
        (_, "km") => tr("Compteur"),
        (_, "garage") => tr("Garage"),
        (_, "estimate") => tr("Montant du devis"),
        (_, "notes") => tr("Notes"),
        (Trip | Document | Claim, "kind") => tr("Type"),
        (_, "end_date") => tr("Valable jusqu'au"),
        (_, "warn_days") => tr("Prévenir (jours avant)"),
        (Document, "reference") => tr("Numéro ou référence"),
        (Claim, "reference") => tr("Numéro de dossier"),
        (_, "reference") => tr("Référence"),
        (_, "amount") => tr("Montant"),
        (_, "driver") => tr("Conducteur"),
        (_, "purpose") => tr("Motif du déplacement"),
        (_, "departure") => tr("Départ"),
        (_, "arrival") => tr("Arrivée"),
        (_, "start_km") => tr("Compteur au départ"),
        (_, "end_km") => tr("Compteur à l'arrivée"),
        (_, "distance") => tr("Distance"),
        (Handover, "direction") => tr("Sens"),
        (_, "fuel") => tr("Niveau de carburant ou de charge"),
        (_, "condition") => tr("État du véhicule"),
        (_, "place") => tr("Lieu"),
        (_, "third_party") => tr("Tiers en cause"),
        (_, "cost") => tr("Coût des dégâts"),
        (_, "refund") => tr("Remboursé par l'assurance"),
        (_, "phone") => tr("Téléphone"),
        (_, "email") => tr("E-mail"),
        (_, "licence_number") => tr("Numéro de permis"),
        (_, "licence_end") => tr("Permis valable jusqu'au"),
        (_, "brand") => tr("Marque"),
        (_, "quantity") => tr("Quantité en stock"),
        (_, "min_quantity") => tr("Prévenir à partir de"),
        (_, "price") => tr("Prix unitaire"),
        (_, "location") => tr("Emplacement"),
        (_, "fits") => tr("Véhicules compatibles"),
        _ => String::new(),
    }
}

fn hint(kind: RecordKind, key: &str) -> String {
    match (kind, key) {
        (RecordKind::Trip, "distance") => tr("Vide : calculée avec les compteurs."),
        (RecordKind::Claim, "cost") => {
            tr("Pour mémoire : notez aussi la réparation dans les entretiens.")
        }
        _ => String::new(),
    }
}

/// Texte d'un choix.
pub(super) fn choice(kind: RecordKind, key: &str, code: &str) -> String {
    use RecordKind::{Claim, Document, Handover, Trip, Work};
    match (kind, key, code) {
        (Work, "status", "todo") => tr("À faire"),
        (Work, "status", "planned") => tr("Rendez-vous pris"),
        (Work, "status", "done") => tr("Terminé"),
        (_, "priority", "normal") => tr("Normale"),
        (_, "priority", "urgent") => tr("Urgente"),
        (_, "priority", "low") => tr("Peut attendre"),
        (Document, _, "warranty") => tr("Garantie"),
        (Document, _, "contract") => tr("Contrat d'entretien"),
        (Document, _, "finance") => tr("Crédit ou location"),
        (Document, _, "certificate") => tr("Certificat ou attestation"),
        (Document, _, "manual") => tr("Notice"),
        (Trip, _, "business") => tr("Professionnel"),
        (Trip, _, "commute") => tr("Domicile-travail"),
        (Trip, _, "private") => tr("Privé"),
        (Handover, "direction", "out") => tr("Remis au conducteur"),
        (Handover, "direction", "back") => tr("Rendu"),
        (_, "fuel", "unknown") => tr("Non noté"),
        (_, "fuel", "full") => tr("Plein"),
        (_, "fuel", "empty") => tr("Vide ou presque"),
        (_, "fuel", level) => level.to_string(),
        (_, "condition", "good") => tr("Rien à signaler"),
        (_, "condition", "minor") => tr("Petits défauts"),
        (_, "condition", "damaged") => tr("Dégâts"),
        (Claim, "kind", "accident") => tr("Accident"),
        (Claim, "kind", "glass") => tr("Bris de glace"),
        (Claim, "kind", "theft") => tr("Vol"),
        (Claim, "kind", "vandalism") => tr("Vandalisme"),
        (Claim, "kind", "weather") => tr("Intempéries"),
        (Claim, "status", "open") => tr("Déclaré"),
        (Claim, "status", "expert") => tr("Expertise"),
        (Claim, "status", "repair") => tr("En réparation"),
        (Claim, "status", "closed") => tr("Clos"),
        (_, _, "other") => tr("Autre"),
        _ => String::new(),
    }
}

fn choice_of(r: &Record, key: &str) -> String {
    choice(r.kind, key, r.text(key))
}

/// Titre du formulaire d'une nouvelle fiche (aussi le texte du bouton d'ajout), puis d'une fiche
/// existante.
pub(super) fn titles(kind: RecordKind) -> (String, String) {
    match kind {
        RecordKind::Work => (tr("Nouveaux travaux"), tr("Travaux à prévoir")),
        RecordKind::Document => (tr("Nouveau document"), tr("Document")),
        RecordKind::Trip => (tr("Nouveau trajet"), tr("Trajet")),
        RecordKind::Handover => (tr("Nouvel état des lieux"), tr("État des lieux")),
        RecordKind::Claim => (tr("Nouveau sinistre"), tr("Sinistre")),
        RecordKind::Driver => (tr("Nouveau conducteur"), tr("Conducteur")),
        RecordKind::Part => (tr("Nouvelle pièce"), tr("Pièce")),
    }
}

fn file_label(kind: RecordKind) -> String {
    match kind {
        RecordKind::Work => tr("Devis"),
        RecordKind::Trip => tr("Justificatif"),
        RecordKind::Handover => tr("Photo ou fiche signée"),
        RecordKind::Claim => tr("Constat ou déclaration"),
        RecordKind::Driver => tr("Copie du permis"),
        RecordKind::Part => tr("Facture ou photo"),
        RecordKind::Document => tr("Fichier"),
    }
}

/// Titre et texte d'une liste vide.
fn empty(kind: RecordKind) -> (String, String) {
    match kind {
        RecordKind::Work => (
            tr("Rien à prévoir"),
            tr(
                "Notez les travaux à faire, joignez le devis : une date ou un kilométrage suffit pour être prévenu.",
            ),
        ),
        RecordKind::Document => (
            tr("Aucun document"),
            tr(
                "Garanties, contrats, certificats, notices : Rouage garde le fichier et prévient avant la fin de validité.",
            ),
        ),
        RecordKind::Trip => (
            tr("Aucun trajet"),
            tr(
                "Notez les déplacements professionnels pour suivre les distances et estimer les frais kilométriques.",
            ),
        ),
        RecordKind::Handover => (
            tr("Aucun état des lieux"),
            tr(
                "Notez à qui le véhicule est remis et dans quel état, puis son retour : vous saurez toujours qui l'a.",
            ),
        ),
        RecordKind::Claim => (
            tr("Aucun sinistre"),
            tr(
                "Accident, bris de glace, vol : suivez le dossier, de la déclaration au remboursement.",
            ),
        ),
        RecordKind::Driver => (
            tr("Aucun conducteur"),
            tr(
                "Ajoutez les conducteurs du parc : Rouage prévient avant la fin de validité des permis.",
            ),
        ),
        RecordKind::Part => (
            tr("Aucune pièce en stock"),
            tr(
                "Filtres, huile, ampoules, pneus : suivez ce qu'il reste et ce qu'il faut racheter.",
            ),
        ),
    }
}

fn join(parts: impl IntoIterator<Item = String>) -> String {
    parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn date_text(d: Option<Date>) -> SharedString {
    d.map(format_date).unwrap_or_default().into()
}

fn days_until(d: Date) -> i64 {
    i64::from((d - today()).get_days())
}

// ---------------------------------------------------------------------------------------------
// Liste

fn row(r: &Record, unit: &str) -> RecordRow {
    let km = |key: &str| {
        r.int(key)
            .and_then(|k| u32::try_from(k).ok())
            .map(|k| format!("{} {unit}", format_km(k)))
            .unwrap_or_default()
    };
    let amount =
        |v: Option<i64>| -> SharedString { v.map(format_amount).unwrap_or_default().into() };
    let mut out = RecordRow {
        id: r.id.unwrap_or_default() as i32,
        file_id: r.file_id.unwrap_or_default() as i32,
        lead: date_text(r.date("date")),
        ..Default::default()
    };
    match r.kind {
        RecordKind::Work => {
            out.title = r.text("title").into();
            out.detail = join([r.text("garage").into(), km("km"), first_line(r)]).into();
            out.amount = amount(r.int("estimate"));
            out.badge = if r.text("priority") == "urgent" && r.text("status") == "todo" {
                choice_of(r, "priority").into()
            } else {
                choice_of(r, "status").into()
            };
            out.level = match (r.text("status"), r.text("priority")) {
                ("done", _) => 1,
                (_, "urgent") => 3,
                ("planned", _) => 2,
                _ => 0,
            };
            if r.text("status") != "done" {
                out.action = tr("Fait").into();
            }
        }
        RecordKind::Document => {
            out.lead = SharedString::default();
            out.title = r.text("title").into();
            out.detail = join([
                choice_of(r, "kind"),
                r.text("reference").into(),
                r.date("date").map(format_date).unwrap_or_default(),
            ])
            .into();
            out.amount = amount(r.int("amount"));
            if let Some(end) = r.date("end_date") {
                let left = days_until(end);
                (out.badge, out.level) = if left < 0 {
                    (tr("Expiré").into(), 3)
                } else {
                    (
                        trf("Jusqu'au {}", &[&format_date(end)]).into(),
                        if left <= warn_days(r) { 2 } else { 1 },
                    )
                };
            }
        }
        RecordKind::Trip => {
            let route = [r.text("departure"), r.text("arrival")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" → ");
            out.title = if route.is_empty() {
                r.text("purpose").into()
            } else {
                route.clone().into()
            };
            if out.title.is_empty() {
                out.title = tr("Trajet").into();
            }
            out.detail = join([
                if route.is_empty() {
                    String::new()
                } else {
                    r.text("purpose").into()
                },
                r.text("driver").into(),
            ])
            .into();
            out.amount = r
                .distance()
                .and_then(|d| u32::try_from(d).ok())
                .map(|d| format!("{} {unit}", format_km(d)))
                .unwrap_or_default()
                .into();
            out.badge = choice_of(r, "kind").into();
        }
        RecordKind::Handover => {
            out.title = r.text("driver").into();
            let fuel = match r.text("fuel") {
                "" | "unknown" => String::new(),
                _ => choice_of(r, "fuel"),
            };
            out.detail = join([
                choice_of(r, "direction"),
                km("km"),
                fuel,
                choice_of(r, "condition"),
                first_line(r),
            ])
            .into();
            out.level = match r.text("condition") {
                "damaged" => 3,
                "minor" => 2,
                _ => 0,
            };
            out.badge = choice_of(r, "direction").into();
        }
        RecordKind::Claim => {
            out.title = choice_of(r, "kind").into();
            out.detail = join([
                r.text("place").into(),
                r.text("driver").into(),
                r.text("third_party").into(),
                r.text("reference").into(),
            ])
            .into();
            out.amount = amount(r.int("cost"));
            out.badge = choice_of(r, "status").into();
            out.level = if r.text("status") == "closed" { 1 } else { 2 };
        }
        RecordKind::Driver => {
            out.title = r.text("name").into();
            out.detail = join([r.text("phone").into(), r.text("email").into()]).into();
            if let Some(end) = r.date("licence_end") {
                let left = days_until(end);
                (out.badge, out.level) = if left < 0 {
                    (tr("Permis expiré").into(), 3)
                } else {
                    (
                        trf("Permis jusqu'au {}", &[&format_date(end)]).into(),
                        if left <= LICENCE_WARN_DAYS { 2 } else { 1 },
                    )
                };
            }
        }
        RecordKind::Part => {
            out.title = r.text("name").into();
            out.detail = join([
                r.text("brand").into(),
                r.text("reference").into(),
                r.text("location").into(),
                r.text("fits").into(),
            ])
            .into();
            out.amount = amount(r.int("price"));
            let quantity = r.int("quantity").unwrap_or(0);
            out.badge = trf("En stock : {}", &[&quantity.to_string()]).into();
            out.level = if quantity == 0 {
                3
            } else if is_low(r) {
                2
            } else {
                1
            };
            if quantity > 0 {
                out.action = tr("Utiliser").into();
            }
        }
    }
    out
}

fn first_line(r: &Record) -> String {
    r.text("notes").lines().next().unwrap_or_default().into()
}

fn warn_days(r: &Record) -> i64 {
    r.int("warn_days").unwrap_or(WARN_DAYS)
}

/// Pièce à racheter : épuisée, ou au seuil choisi.
fn is_low(r: &Record) -> bool {
    let quantity = r.int("quantity").unwrap_or(0);
    quantity == 0 || r.int("min_quantity").is_some_and(|m| quantity <= m)
}

// ---------------------------------------------------------------------------------------------
// Chiffres en tête de liste

fn stat(label: String, value: String, detail: String) -> RecordStat {
    RecordStat {
        label: label.into(),
        value: value.into(),
        detail: detail.into(),
        warning: false,
    }
}

fn warn(mut s: RecordStat, on: bool) -> RecordStat {
    s.warning = on;
    s
}

/// Chevaux fiscaux du véhicule, lus sur sa carte grise.
fn fiscal_power(st: &State, vehicle_id: i64) -> Option<u32> {
    st.store
        .get_registration(vehicle_id)
        .ok()
        .flatten()
        .and_then(|c| u32::try_from(c.get("P.6")?.trim().parse::<i64>().ok()?).ok())
}

/// Distance de l'année pour un type de trajet.
fn year_distance(trips: &[Record], year: i16, kind: &str) -> i64 {
    trips
        .iter()
        .filter(|t| t.text("kind") == kind && t.date("date").is_some_and(|d| d.year() == year))
        .filter_map(Record::distance)
        .sum()
}

fn km_text(d: i64, unit: &str) -> String {
    format!("{} {unit}", format_km(u32::try_from(d).unwrap_or(0)))
}

fn allowance(v: &Vehicle, power: Option<u32>, distance: i64) -> Option<i64> {
    if v.distance_unit != rouage_core::DistanceUnit::Km {
        return None;
    }
    mileage::allowance(v.kind, power?, v.energy == Some(Energy::Electric), distance)
}

fn stats(st: &State, kind: RecordKind, all: &[Record], unit: &str) -> Vec<RecordStat> {
    let sum = |key: &str, rows: &[&Record]| -> i64 { rows.iter().filter_map(|r| r.int(key)).sum() };
    match kind {
        RecordKind::Work => {
            let open: Vec<&Record> = all.iter().filter(|r| r.text("status") != "done").collect();
            let urgent = open
                .iter()
                .filter(|r| r.text("priority") == "urgent")
                .count();
            vec![
                stat(tr("À faire"), open.len().to_string(), String::new()),
                warn(
                    stat(tr("Urgents"), urgent.to_string(), String::new()),
                    urgent > 0,
                ),
                stat(
                    tr("Montant prévu"),
                    format_amount(sum("estimate", &open)),
                    tr("Total des devis non réalisés"),
                ),
            ]
        }
        RecordKind::Document => {
            let ends = |f: &dyn Fn(i64, &Record) -> bool| {
                all.iter()
                    .filter(|r| r.date("end_date").is_some_and(|d| f(days_until(d), r)))
                    .count()
            };
            let soon = ends(&|d, r| d >= 0 && d <= warn_days(r));
            let expired = ends(&|d, _| d < 0);
            vec![
                stat(tr("Documents"), all.len().to_string(), String::new()),
                warn(
                    stat(tr("Bientôt expirés"), soon.to_string(), String::new()),
                    soon > 0,
                ),
                warn(
                    stat(tr("Expirés"), expired.to_string(), String::new()),
                    expired > 0,
                ),
            ]
        }
        RecordKind::Trip => {
            let year = today().year();
            let business = year_distance(all, year, "business");
            let commute = year_distance(all, year, "commute");
            let vehicle = st.store.get_vehicle(st.selected).ok();
            let power = fiscal_power(st, st.selected);
            let money = vehicle.as_ref().and_then(|v| allowance(v, power, business));
            let detail = if money.is_some() {
                trf(
                    "Barème fiscal {}, {} CV",
                    &[
                        &mileage::SCALE_YEAR.to_string(),
                        &power.unwrap_or(0).to_string(),
                    ],
                )
            } else if vehicle.is_some_and(|v| mileage::is_covered(v.kind)) && power.is_none() {
                tr("Notez la puissance fiscale (P.6) sur la carte grise")
            } else {
                tr("Pas de barème pour ce véhicule")
            };
            vec![
                stat(
                    trf("Professionnel en {}", &[&year.to_string()]),
                    km_text(business, unit),
                    String::new(),
                ),
                stat(
                    tr("Frais kilométriques estimés"),
                    money.map_or_else(|| "—".into(), format_amount),
                    detail,
                ),
                stat(
                    trf("Domicile-travail en {}", &[&year.to_string()]),
                    km_text(commute, unit),
                    String::new(),
                ),
            ]
        }
        RecordKind::Handover => {
            // La liste est triée, la plus récente d'abord.
            let (holder, detail) = match all.first() {
                Some(r) if r.text("direction") == "out" => (
                    r.text("driver").to_string(),
                    r.date("date")
                        .map(|d| trf("Depuis le {}", &[&format_date(d)]))
                        .unwrap_or_default(),
                ),
                Some(r) => (
                    tr("Disponible"),
                    r.date("date")
                        .map(|d| trf("Rendu le {}", &[&format_date(d)]))
                        .unwrap_or_default(),
                ),
                None => ("—".into(), String::new()),
            };
            vec![stat(tr("Véhicule confié à"), holder, detail)]
        }
        RecordKind::Claim => {
            let open = all.iter().filter(|r| r.text("status") != "closed").count();
            let net: i64 = all.iter().filter_map(Record::net_cost).sum();
            vec![
                warn(
                    stat(tr("Dossiers en cours"), open.to_string(), String::new()),
                    open > 0,
                ),
                stat(
                    tr("Resté à charge"),
                    format_amount(net),
                    tr("Coût moins remboursements"),
                ),
            ]
        }
        RecordKind::Driver => {
            let late = all
                .iter()
                .filter(|r| {
                    r.date("licence_end")
                        .is_some_and(|d| days_until(d) <= LICENCE_WARN_DAYS)
                })
                .count();
            vec![
                stat(tr("Conducteurs"), all.len().to_string(), String::new()),
                warn(
                    stat(tr("Permis à renouveler"), late.to_string(), String::new()),
                    late > 0,
                ),
            ]
        }
        RecordKind::Part => {
            let low = all.iter().filter(|r| is_low(r)).count();
            let value: i64 = all
                .iter()
                .map(|r| r.int("quantity").unwrap_or(0) * r.int("price").unwrap_or(0))
                .sum();
            vec![
                stat(tr("Références"), all.len().to_string(), String::new()),
                warn(
                    stat(tr("À racheter"), low.to_string(), String::new()),
                    low > 0,
                ),
                stat(tr("Valeur du stock"), format_amount(value), String::new()),
            ]
        }
    }
}

/// Recharge la liste affichée (rien si aucune ne l'est).
pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let Some(kind) = st.record_kind else {
        return Ok(());
    };
    if kind.per_vehicle() && st.selected <= 0 {
        st.records.set_vec(Vec::new());
        return Ok(());
    }
    let unit = super::unit_label(st);
    let all = st
        .store
        .list_records(kind, kind.per_vehicle().then_some(st.selected))?;
    let (empty_title, empty_text) = empty(kind);
    ui.set_records_view(RecordsView {
        title: match kind {
            RecordKind::Driver => tr("Conducteurs"),
            RecordKind::Part => tr("Stock de pièces"),
            _ => String::new(),
        }
        .into(),
        note: if kind == RecordKind::Trip {
            tr("Estimation pour ce véhicule et l'année en cours, à vérifier avant toute déclaration.")
        } else {
            String::new()
        }
        .into(),
        add_text: titles(kind).0.into(),
        export_text: if kind == RecordKind::Trip {
            tr("Relevé de l'année (PDF)…")
        } else {
            String::new()
        }
        .into(),
        empty_title: empty_title.into(),
        empty_text: empty_text.into(),
        stats: ModelRc::new(VecModel::from(stats(st, kind, &all, unit))),
    });
    let mut rows: Vec<RecordRow> = Vec::with_capacity(all.len());
    // Travaux : ceux qui restent à faire d'abord, urgents en tête.
    let mut sorted: Vec<&Record> = all.iter().collect();
    if kind == RecordKind::Work {
        sorted.sort_by_key(|r| {
            (
                r.text("status") == "done",
                match r.text("priority") {
                    "urgent" => 0,
                    "low" => 2,
                    _ => 1,
                },
                r.date("date").is_none(),
                r.date("date"),
            )
        });
    }
    for (i, r) in sorted.into_iter().enumerate() {
        let mut row = row(r, unit);
        // Seul le conducteur actuel peut rendre le véhicule.
        if kind == RecordKind::Handover && i == 0 && r.text("direction") == "out" {
            row.action = tr("Retour").into();
        }
        rows.push(row);
    }
    st.records.set_vec(rows);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Formulaire

/// Ouvre le formulaire de la fiche `r`.
fn open(st: &mut State, ui: &AppWindow, r: &Record) {
    let persons = st.store.driver_names().unwrap_or_default();
    let garages = st
        .store
        .provider_names(rouage_core::ProviderKind::Garage)
        .unwrap_or_default();
    let mut fields = Vec::new();
    for f in r.kind.fields() {
        let mut out = RecordField {
            label: label(r.kind, f.key).into(),
            required: f.required,
            hint: hint(r.kind, f.key).into(),
            ..Default::default()
        };
        let texts = |v: Vec<String>| -> ModelRc<SharedString> {
            ModelRc::new(VecModel::from(
                v.into_iter().map(Into::into).collect::<Vec<_>>(),
            ))
        };
        match f.kind {
            FieldType::Text if f.key == "garage" => {
                out.kind = 6;
                out.options = texts(garages.clone());
                out.value = r.text(f.key).into();
            }
            FieldType::Text => out.value = r.text(f.key).into(),
            FieldType::Long => {
                out.kind = 1;
                out.value = r.text(f.key).into();
            }
            FieldType::Person => {
                out.kind = 6;
                out.options = texts(persons.clone());
                out.value = r.text(f.key).into();
            }
            FieldType::Date => {
                out.kind = 2;
                out.value = date_text(r.date(f.key));
            }
            FieldType::Amount => {
                out.kind = 3;
                out.value = r
                    .int(f.key)
                    .map(amount_for_input)
                    .unwrap_or_default()
                    .into();
            }
            FieldType::Number | FieldType::Odometer => {
                out.kind = 4;
                out.value = r
                    .int(f.key)
                    .map(|n| n.to_string())
                    .unwrap_or_default()
                    .into();
            }
            FieldType::Choice(codes) => {
                out.kind = 5;
                out.index = codes.iter().position(|c| *c == r.text(f.key)).unwrap_or(0) as i32;
                out.options = texts(codes.iter().map(|c| choice(r.kind, f.key, c)).collect());
            }
        }
        fields.push(out);
    }
    ui.set_record_lines(ModelRc::new(VecModel::from(lines(r.kind))));
    st.record_fields.set_vec(fields);
    let (new, existing) = titles(r.kind);
    ui.set_record_form(RecordForm {
        id: r.id.unwrap_or(0) as i32,
        title: if r.id.is_some() { existing } else { new }.into(),
        file_id: r.file_id.unwrap_or_default() as i32,
        file_name: r
            .file_id
            .and_then(|a| st.store.attachment_info(a).ok())
            .map(|a| a.file_name)
            .unwrap_or_default()
            .into(),
        file_label: file_label(r.kind).into(),
    });
}

/// Deux champs par ligne ; un titre et un texte long prennent toute la largeur.
fn lines(kind: RecordKind) -> Vec<RecordLine> {
    let fields = kind.fields();
    let wide =
        |i: usize| fields[i].kind == FieldType::Long || matches!(fields[i].key, "title" | "name");
    let mut out = Vec::new();
    let mut i = 0;
    while i < fields.len() {
        if wide(i) || i + 1 == fields.len() || wide(i + 1) {
            out.push(RecordLine {
                left: i as i32,
                right: -1,
            });
            i += 1;
        } else {
            out.push(RecordLine {
                left: i as i32,
                right: i as i32 + 1,
            });
            i += 2;
        }
    }
    out
}

fn from_form(st: &State, kind: RecordKind, form: &RecordForm) -> Result<Record, Notice> {
    let mut r = Record::new(kind, Some(st.selected).filter(|v| *v > 0));
    r.id = (form.id > 0).then_some(i64::from(form.id));
    r.file_id = (form.file_id > 0).then_some(i64::from(form.file_id));
    for (f, row) in kind.fields().iter().zip(st.record_fields.iter()) {
        let value = match f.kind {
            FieldType::Text | FieldType::Long | FieldType::Person => {
                non_empty(&row.value).map(FieldValue::Text)
            }
            FieldType::Date => date_field(&row.value)?.map(FieldValue::Date),
            FieldType::Amount => amount_field(&row.value)?.map(FieldValue::Int),
            FieldType::Number | FieldType::Odometer => {
                km_field(&row.value)?.map(|n| FieldValue::Int(i64::from(n)))
            }
            FieldType::Choice(codes) => codes
                .get(usize::try_from(row.index).unwrap_or(0))
                .map(|c| FieldValue::Text((*c).into())),
        };
        if f.required && value.is_none() {
            return Err(Notice::new(Msg::FieldRequired, label(kind, f.key)));
        }
        r.set(f.key, value);
    }
    Ok(r)
}

fn close(ui: &AppWindow) {
    ui.set_record_form(RecordForm {
        id: -1,
        ..Default::default()
    });
}

/// Après un changement : la liste, le compteur et les rappels.
fn changed(st: &State, ui: &AppWindow, kind: RecordKind) -> Result<(), Notice> {
    refresh(st, ui)?;
    if kind.reading_link().is_some() {
        super::refresh_readings(st, ui)?;
    } else {
        super::alerts::refresh(st, ui)?;
    }
    Ok(())
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_show_records(move |kind| {
        c.run(|st, ui| {
            st.record_kind = usize::try_from(kind).ok().and_then(RecordKind::from_index);
            refresh(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_new_record(move || {
        c.run(|st, ui| {
            let Some(kind) = st.record_kind else {
                return Ok(None);
            };
            let mut r = Record::new(kind, Some(st.selected));
            if kind.fields().iter().any(|f| f.key == "date" && f.required) {
                r.set("date", Some(FieldValue::Date(today())));
            }
            if kind == RecordKind::Part {
                r.set("quantity", Some(FieldValue::Int(1)));
            }
            open(st, ui, &r);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_record(move |id| {
        c.run(|st, ui| {
            let Some(kind) = st.record_kind else {
                return Ok(None);
            };
            let r = st.store.get_record(kind, i64::from(id))?;
            open(st, ui, &r);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_record(move || {
        c.run(|st, ui| {
            let Some(kind) = st.record_kind else {
                return Ok(None);
            };
            let r = from_form(st, kind, &ui.get_record_form())?;
            st.store.save_record(&r)?;
            close(ui);
            changed(st, ui, kind)?;
            done(Msg::RecordSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_record(move |id| {
        c.run(|st, ui| {
            let Some(kind) = st.record_kind else {
                return Ok(None);
            };
            if id > 0 {
                super::keep_for_undo(st, kind.table(), i64::from(id))?;
                st.store.delete_record(kind, i64::from(id))?;
            }
            close(ui);
            changed(st, ui, kind)?;
            done(Msg::RecordDeleted)
        })
    });

    let c = ctx.clone();
    ui.on_attach_record_file(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            let (id, name) = import_document(st, &path)?;
            let mut f = ui.get_record_form();
            f.file_id = id as i32;
            f.file_name = name.into();
            ui.set_record_form(f);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_act_on_record(move |id| c.run(|st, ui| act(st, ui, i64::from(id))));

    let c = ctx.clone();
    ui.on_export_records(move || c.run(|st, _| export_trips(st)));
}

/// Bouton de la ligne : « Fait », « Retour » ou « Utiliser ».
fn act(st: &mut State, ui: &AppWindow, id: i64) -> Outcome {
    let Some(kind) = st.record_kind else {
        return Ok(None);
    };
    let mut r = st.store.get_record(kind, id)?;
    match kind {
        RecordKind::Work => {
            finish_work(st, ui, &r);
            Ok(None)
        }
        RecordKind::Handover => {
            let mut back = Record::new(kind, r.vehicle_id);
            back.set("date", Some(FieldValue::Date(today())));
            back.set("direction", Some(FieldValue::Text("back".into())));
            back.set("driver", Some(FieldValue::Text(r.text("driver").into())));
            open(st, ui, &back);
            Ok(None)
        }
        RecordKind::Part => {
            let left = (r.int("quantity").unwrap_or(0) - 1).max(0);
            r.set("quantity", Some(FieldValue::Int(left)));
            st.store.save_record(&r)?;
            refresh(st, ui)?;
            Ok(Some(Notice::new(Msg::PartUsed, left.to_string())))
        }
        _ => Ok(None),
    }
}

/// Travaux faits : ouvre l'entretien prérempli ; les travaux sont terminés à son enregistrement.
pub(super) fn finish_work(st: &mut State, ui: &AppWindow, r: &Record) {
    super::start_new_maintenance(st, ui);
    let form = ui.get_maintenance_form();
    ui.set_maintenance_form(MaintenanceForm {
        kind: rouage_core::MaintenanceKind::Repair.index() as i32,
        garage: r.text("garage").into(),
        total: r
            .int("estimate")
            .map(amount_for_input)
            .unwrap_or_default()
            .into(),
        notes: r.text("title").into(),
        ..form
    });
    st.finishing_work = r.id;
}

/// L'entretien ouvert par « Fait » vient d'être enregistré.
pub(super) fn work_finished(st: &mut State) -> Result<(), Notice> {
    if let Some(id) = st.finishing_work.take()
        && let Ok(mut r) = st.store.get_record(RecordKind::Work, id)
    {
        r.set("status", Some(FieldValue::Text("done".into())));
        st.store.save_record(&r)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Relevé annuel des trajets

fn export_trips(st: &State) -> Outcome {
    if st.record_kind != Some(RecordKind::Trip) || st.selected <= 0 {
        return Ok(None);
    }
    let v = st.store.get_vehicle(st.selected)?;
    let year = today().year();
    let name = format!(
        "{} {year} - {}.pdf",
        tr("Trajets"),
        super::export::safe_file_name(&v.name)
    );
    let Some(dest) = files::pick_export_path(&name) else {
        return Ok(None);
    };
    let bytes =
        crate::pdf::render(&trip_report(st, &v, year)?).map_err(|e| Notice::new(Msg::Error, e))?;
    std::fs::write(&dest, bytes).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
    Ok(Some(Notice::new(Msg::Exported, dest.display().to_string())))
}

fn trip_report(st: &State, v: &Vehicle, year: i16) -> Result<Report, Notice> {
    let unit = super::unit_label(st);
    let mut trips = st.store.list_records(RecordKind::Trip, v.id)?;
    trips.retain(|t| {
        t.text("kind") != "private" && t.date("date").is_some_and(|d| d.year() == year)
    });
    trips.sort_by_key(|t| (t.date("date"), t.id));
    let business = year_distance(&trips, year, "business");
    let commute = year_distance(&trips, year, "commute");
    let power = fiscal_power(st, v.id.unwrap_or_default());
    let mut facts = vec![
        (
            tr("Immatriculation"),
            v.plate.clone().unwrap_or_else(|| "—".into()),
        ),
        (
            tr("Puissance fiscale"),
            power.map_or_else(|| "—".into(), |p| trf("{} CV", &[&p.to_string()])),
        ),
        (tr("Trajets professionnels"), km_text(business, unit)),
        (tr("Domicile-travail"), km_text(commute, unit)),
    ];
    if let Some(a) = allowance(v, power, business) {
        facts.push((
            trf(
                "Frais professionnels, barème {}",
                &[&mileage::SCALE_YEAR.to_string()],
            ),
            format_amount(a),
        ));
    }
    if commute > 0
        && let Some(a) = allowance(v, power, business + commute)
    {
        facts.push((tr("Avec le domicile-travail"), format_amount(a)));
    }
    let col = |title: String, width: f32, align: Align| Column {
        title,
        width,
        align,
    };
    Ok(Report {
        title: trf("Trajets {}", &[&year.to_string()]),
        subtitle: trf(
            "{}, édité le {} avec Rouage. Montants estimés, à vérifier avant toute déclaration.",
            &[&v.name, &format_date(today())],
        ),
        facts,
        tables: vec![Table {
            title: tr("Trajets"),
            columns: vec![
                col(tr("Date"), 1.4, Align::Left),
                col(tr("Conducteur"), 1.6, Align::Left),
                col(tr("Trajet"), 3.2, Align::Left),
                col(tr("Motif"), 2.4, Align::Left),
                col(tr("Type"), 1.6, Align::Left),
                col(tr("Distance"), 1.2, Align::Right),
            ],
            rows: trips
                .iter()
                .map(|t| {
                    vec![
                        t.date("date").map(format_date).unwrap_or_default(),
                        t.text("driver").into(),
                        [t.text("departure"), t.text("arrival")]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" - "),
                        t.text("purpose").into(),
                        choice_of(t, "kind"),
                        t.distance().map(|d| km_text(d, unit)).unwrap_or_default(),
                    ]
                })
                .collect(),
            footer: vec![
                tr("Total"),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                km_text(business + commute, unit),
            ],
            empty: tr("Aucun trajet"),
        }],
        footer: trf("{} · Rouage", &[&v.name]),
        page_label: tr("Page {} sur {}"),
        ..Default::default()
    })
}

// ---------------------------------------------------------------------------------------------
// Rappels

fn status(days: i64, warn: i64) -> i32 {
    if days < 0 {
        2
    } else if days <= warn {
        1
    } else {
        0
    }
}

/// Lignes d'alerte d'un véhicule : travaux datés (ou prévus à un kilométrage) et fins de validité.
pub(super) fn alert_rows(st: &State, vehicle_id: i64, name: &str) -> Result<Vec<AlertRow>, Notice> {
    let base = |category: i32, rule_id: i32, label: &str| AlertRow {
        rule_id,
        vehicle_id: vehicle_id as i32,
        vehicle_name: name.into(),
        category,
        label: label.into(),
        active: true,
        ..Default::default()
    };
    let mut out = Vec::new();
    let works = st.store.list_records(RecordKind::Work, Some(vehicle_id))?;
    let current = st.store.current_km(vehicle_id)?.map(i64::from);
    let unit = match st.store.get_vehicle(vehicle_id)?.distance_unit {
        rouage_core::DistanceUnit::Miles => "mi",
        rouage_core::DistanceUnit::Km => "km",
    };
    for w in works.iter().filter(|w| w.text("status") != "done") {
        let mut row = base(
            -6,
            -(WORK_BASE + w.id.unwrap_or_default() as i32),
            w.text("title"),
        );
        let date = w.date("date");
        let km = w.int("km");
        if date.is_none() && km.is_none() {
            continue;
        }
        if let Some(d) = date {
            row.due_date = format_date(d).into();
            row.days = days_until(d) as i32;
            row.status = status(days_until(d), WARN_DAYS);
        }
        if let Some(km) = km {
            row.due_km = km_text(km, unit).into();
            if let Some(current) = current {
                let left = km - current;
                if left < 0 {
                    row.over_km = km_text(-left, unit).into();
                } else {
                    row.km_left = km_text(left, unit).into();
                }
                row.status = row.status.max(status(left, WARN_KM));
            }
        }
        out.push(row);
    }
    for d in st
        .store
        .list_records(RecordKind::Document, Some(vehicle_id))?
    {
        if let Some(end) = d.date("end_date") {
            let days = days_until(end);
            out.push(AlertRow {
                due_date: format_date(end).into(),
                days: days as i32,
                status: status(days, warn_days(&d)),
                ..base(
                    -7,
                    -(DOCUMENT_BASE + d.id.unwrap_or_default() as i32),
                    d.text("title"),
                )
            });
        }
    }
    Ok(out)
}

/// Fins de validité des permis : elles ne dépendent d'aucun véhicule.
pub(super) fn driver_alerts(st: &State) -> Vec<AlertRow> {
    st.store
        .list_records(RecordKind::Driver, None)
        .unwrap_or_default()
        .iter()
        .filter_map(|d| {
            let end = d.date("licence_end")?;
            let days = days_until(end);
            Some(AlertRow {
                rule_id: -(DRIVER_BASE + d.id.unwrap_or_default() as i32),
                vehicle_name: d.text("name").into(),
                category: -8,
                status: status(days, LICENCE_WARN_DAYS),
                due_date: format_date(end).into(),
                days: days as i32,
                active: true,
                ..Default::default()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_and_choice_has_a_text() {
        for kind in RecordKind::ALL {
            for f in kind.fields() {
                assert!(!label(kind, f.key).is_empty(), "{kind:?} {}", f.key);
                if let FieldType::Choice(codes) = f.kind {
                    for c in codes {
                        assert!(!choice(kind, f.key, c).is_empty(), "{kind:?} {} {c}", f.key);
                    }
                }
            }
        }
    }

    #[test]
    fn every_field_is_on_the_form_once() {
        for kind in RecordKind::ALL {
            let mut shown: Vec<i32> = lines(kind)
                .iter()
                .flat_map(|l| [l.left, l.right])
                .filter(|i| *i >= 0)
                .collect();
            shown.sort_unstable();
            let all: Vec<i32> = (0..kind.fields().len() as i32).collect();
            assert_eq!(shown, all, "{kind:?}");
        }
    }

    #[test]
    fn a_part_is_low_at_its_threshold() {
        let mut p = Record::new(RecordKind::Part, None);
        assert!(is_low(&p));
        p.set("quantity", Some(FieldValue::Int(2)));
        assert!(!is_low(&p));
        p.set("min_quantity", Some(FieldValue::Int(2)));
        assert!(is_low(&p));
    }

    #[test]
    fn deadlines_are_soon_then_overdue() {
        assert_eq!(status(31, 30), 0);
        assert_eq!(status(30, 30), 1);
        assert_eq!(status(0, 30), 1);
        assert_eq!(status(-1, 30), 2);
    }
}
