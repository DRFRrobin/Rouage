//! Tableau de bord « À venir » : échéances de tous les véhicules actifs, les plus urgentes d'abord,
//! et pastille d'alerte de chaque véhicule dans la barre latérale.

use super::{State, alerts};
use crate::{AlertRow, AppWindow};

/// Nombre maximal d'échéances « à jour » listées après les urgentes.
const MAX_UP_TO_DATE: usize = 15;

/// Rang de tri : dépassé, bientôt, à jour ; les inconnues ne sont pas listées.
fn rank(status: i32) -> i32 {
    match status {
        2 => 0,
        1 => 1,
        _ => 2,
    }
}

/// Échéances triées de tous les véhicules actifs.
pub(super) fn upcoming(st: &State) -> Vec<AlertRow> {
    let mut rows: Vec<AlertRow> = st
        .store
        .list_vehicles()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.id)
        .flat_map(|id| alerts::vehicle_alerts(st, id).unwrap_or_default())
        .filter(|a| a.active && a.status != 3)
        .collect();
    rows.sort_by_key(|a| (rank(a.status), a.due_date.is_empty(), a.days));
    let urgent = rows.iter().filter(|a| a.status != 0).count();
    rows.truncate(urgent + MAX_UP_TO_DATE);
    rows
}

/// Pire état parmi les alertes actives d'un véhicule : 0 rien, 1 bientôt, 2 dépassé.
pub(super) fn vehicle_level(st: &State, vehicle_id: i64) -> i32 {
    alerts::vehicle_alerts(st, vehicle_id)
        .unwrap_or_default()
        .iter()
        .filter(|a| a.active && (a.status == 1 || a.status == 2))
        .map(|a| a.status)
        .max()
        .unwrap_or(0)
}

pub(super) fn refresh(st: &State, ui: &AppWindow) {
    let rows = upcoming(st);
    ui.set_upcoming_overdue(rows.iter().filter(|a| a.status == 2).count() as i32);
    ui.set_upcoming_soon(rows.iter().filter(|a| a.status == 1).count() as i32);
    ui.set_active_vehicle_count(st.store.list_vehicles().map(|v| v.len()).unwrap_or(0) as i32);
    st.upcoming.set_vec(rows);
}
