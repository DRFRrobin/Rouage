//! Tableau de bord « À venir » : échéances de tous les véhicules actifs, les plus urgentes d'abord,
//! et pastille d'alerte de chaque véhicule dans la barre latérale.

use jiff::Span;
use rouage_core::input::format_date;

use super::{Ctx, State, alerts, today};
use crate::i18n::{tr, trf};
use crate::{AlertRow, AppWindow, notify};

/// Durée de « Rappeler plus tard ».
const SNOOZE_DAYS: i64 = 7;

fn snooze_key(vehicle_id: i32, rule_id: i32) -> String {
    format!("snooze:{vehicle_id}:{rule_id}")
}

/// Date jusqu'à laquelle l'alerte est mise en sourdine, si elle l'est encore.
fn snoozed_until(st: &State, a: &AlertRow) -> Option<jiff::civil::Date> {
    st.store
        .setting(&snooze_key(a.vehicle_id, a.rule_id))
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok())
        .filter(|d| *d >= today())
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_snooze_alert(move |vehicle, rule| {
        c.run(|st, ui| {
            let until = today()
                .checked_add(Span::new().days(SNOOZE_DAYS))
                .unwrap_or_else(|_| today());
            st.store
                .set_setting(&snooze_key(vehicle, rule), &until.to_string())?;
            super::alerts::refresh(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_unsnooze_alert(move |vehicle, rule| {
        c.run(|st, ui| {
            st.store.remove_setting(&snooze_key(vehicle, rule))?;
            super::alerts::refresh(st, ui)?;
            Ok(None)
        })
    });
}

/// Efface les mises en sourdine expirées (appelé à l'ouverture d'un fichier).
pub(super) fn purge_snoozes(st: &State) {
    let today = today();
    for (key, value) in st.store.settings_with_prefix("snooze:").unwrap_or_default() {
        let expired = value
            .parse::<jiff::civil::Date>()
            .map_or(true, |d| d < today);
        if expired {
            let _ = st.store.remove_setting(&key);
        }
    }
}

/// Notification de lancement : un résumé des échéances dépassées et proches non mises en sourdine.
pub(super) fn notify_due(st: &State) {
    if let Some((title, body)) = due_notification(st) {
        notify::show(title, body);
    }
}

/// Comme [`notify_due`], mais attend que la notification soit affichée (lancement sans fenêtre,
/// où le programme se termine juste après).
pub(super) fn notify_due_blocking(st: &State) {
    if let Some((title, body)) = due_notification(st) {
        notify::show_blocking(&title, &body);
    }
}

/// Titre et texte de la notification des échéances dépassées ou proches, s'il y en a.
fn due_notification(st: &State) -> Option<(String, String)> {
    let urgent: Vec<AlertRow> = all(st)
        .into_iter()
        .filter(|a| (a.status == 1 || a.status == 2) && a.snoozed_until.is_empty())
        .collect();
    if urgent.is_empty() {
        return None;
    }
    let overdue = urgent.iter().filter(|a| a.status == 2).count();
    let soon = urgent.len() - overdue;
    let title = match (overdue, soon) {
        (0, n) => trf("Rouage : {} échéance(s) proche(s)", &[&n.to_string()]),
        (n, 0) => trf("Rouage : {} échéance(s) dépassée(s)", &[&n.to_string()]),
        (o, n) => trf(
            "Rouage : {} échéance(s) dépassée(s), {} proche(s)",
            &[&o.to_string(), &n.to_string()],
        ),
    };
    let mut lines: Vec<String> = urgent
        .iter()
        .take(4)
        .map(|a| {
            let what = alert_title(a);
            let state = if a.status == 2 {
                tr("dépassé")
            } else if a.due_date.is_empty() {
                tr("bientôt")
            } else {
                trf("avant le {}", &[&a.due_date])
            };
            format!("{} : {what} ({state})", a.vehicle_name)
        })
        .collect();
    if urgent.len() > 4 {
        lines.push(trf("… et {} autre(s)", &[&(urgent.len() - 4).to_string()]));
    }
    Some((title, lines.join("\n")))
}

/// Nom court d'une échéance.
pub(super) fn alert_title(a: &AlertRow) -> String {
    match a.category {
        -2 => tr("Fin de l'assurance"),
        -3 => tr("Amende à payer"),
        -4 => super::tires::notify_label(),
        -5 => tr("Contrôle pollution"),
        -8 => tr("Permis de conduire à renouveler"),
        c if !a.label.is_empty() || c >= 0 => {
            if a.label.is_empty() {
                category_name(c)
            } else {
                a.label.to_string()
            }
        }
        _ => tr("Contrôle technique"),
    }
}

/// Nom d'une catégorie d'entretien (même ordre que `Labels.categories` d'app.slint).
pub(super) fn category_name(index: i32) -> String {
    let names = [
        tr("Vidange"),
        tr("Filtre à huile"),
        tr("Filtre à air"),
        tr("Filtre d'habitacle"),
        tr("Filtre à carburant"),
        tr("Bougies"),
        tr("Freins"),
        tr("Liquide de frein"),
        tr("Liquide de refroidissement"),
        tr("Courroie de distribution"),
        tr("Pneus"),
        tr("Batterie"),
        tr("Autre"),
    ];
    names
        .get(usize::try_from(index).unwrap_or(0))
        .cloned()
        .unwrap_or_default()
}

/// Nombre maximal d'échéances « à jour » listées après les urgentes.
const MAX_UP_TO_DATE: usize = 15;

/// Rang de tri : dépassé, bientôt, en sourdine, à jour ; les inconnues ne sont pas listées.
fn rank(a: &AlertRow) -> i32 {
    match a.status {
        _ if !a.snoozed_until.is_empty() => 2,
        2 => 0,
        1 => 1,
        _ => 3,
    }
}

/// Toutes les échéances connues des véhicules actifs, triées par urgence.
fn all(st: &State) -> Vec<AlertRow> {
    let mut rows: Vec<AlertRow> = st
        .store
        .list_vehicles()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.id)
        .flat_map(|id| alerts::vehicle_alerts(st, id).unwrap_or_default())
        .chain(if super::is_fleet(st) {
            super::records::driver_alerts(st)
        } else {
            Vec::new()
        })
        .filter(|a| a.active && a.status != 3)
        .map(|mut a| {
            if let Some(d) = snoozed_until(st, &a) {
                a.snoozed_until = format_date(d).into();
            }
            a
        })
        .collect();
    // En sourdine : après les urgentes, avant les échéances à jour.
    rows.sort_by_key(|a| (rank(a), a.due_date.is_empty(), a.days));
    rows
}

/// Pire état parmi les échéances d'un véhicule : 0 rien (ou véhicule archivé), 1 bientôt,
/// 2 dépassé. D'après le dernier calcul de [`refresh`].
pub(super) fn vehicle_level(st: &State, vehicle_id: i64) -> i32 {
    st.all_alerts
        .borrow()
        .iter()
        .filter(|a| i64::from(a.vehicle_id) == vehicle_id && a.snoozed_until.is_empty())
        .map(|a| a.status)
        .max()
        .unwrap_or(0)
}

pub(super) fn refresh(st: &State, ui: &AppWindow) {
    let mut rows = all(st);
    *st.all_alerts.borrow_mut() = rows.clone();
    super::calendar::refresh(st, ui);
    if ui.get_section() == super::FLEET_SECTION {
        let _ = super::fleet::refresh(st, ui);
    }
    let awake = |status| {
        rows.iter()
            .filter(|a| a.status == status && a.snoozed_until.is_empty())
            .count() as i32
    };
    ui.set_upcoming_overdue(awake(2));
    ui.set_upcoming_soon(awake(1));
    ui.set_active_vehicle_count(st.store.list_vehicles().map(|v| v.len()).unwrap_or(0) as i32);
    let urgent = rows.iter().filter(|a| a.status != 0).count();
    rows.truncate(urgent + MAX_UP_TO_DATE);
    st.upcoming.set_vec(rows);
}
