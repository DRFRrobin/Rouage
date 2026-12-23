//! Vue de tous les véhicules dans un tableau triable : compteur, prochaine échéance, conducteur,
//! dépenses de l'année.

use rouage_core::input::{format_amount, format_km};
use rouage_core::stats::{until, year_stats};
use rouage_core::{RecordKind, fold};

use super::{Ctx, Notice, State, dashboard, today};
use crate::{AlertRow, AppWindow, FleetRow};

/// Une ligne avec ses valeurs brutes, pour le tri.
struct Entry {
    row: FleetRow,
    km: i64,
    /// Urgence puis jours restants.
    due: (i32, i32),
    cost: i64,
}

/// Le plus urgent parmi les échéances d'un véhicule.
fn next<'a>(alerts: &'a [AlertRow], vehicle: i32) -> Option<&'a AlertRow> {
    alerts
        .iter()
        .filter(|a| a.vehicle_id == vehicle && a.snoozed_until.is_empty())
        .min_by_key(|a| (-a.status, a.due_date.is_empty(), a.days))
}

pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let year = today().year();
    let alerts = st.all_alerts.borrow();
    let mut entries = Vec::new();
    for v in st.store.list_vehicles()? {
        let id = v.id.unwrap_or_default();
        let unit = match v.distance_unit {
            rouage_core::DistanceUnit::Km => "km",
            rouage_core::DistanceUnit::Miles => "mi",
        };
        let km = st.store.current_km(id)?;
        let due = next(&alerts, id as i32);
        let cost = year_stats(&until(st.store.spends(id)?, today()), year).total;
        let holder = st
            .store
            .list_records(RecordKind::Handover, Some(id))?
            .first()
            .filter(|h| h.text("direction") == "out")
            .map(|h| h.text("driver").to_string())
            .unwrap_or_default();
        entries.push(Entry {
            km: km.map_or(-1, i64::from),
            due: due.map_or((1, 0), |a| (-a.status, a.days)),
            cost,
            row: FleetRow {
                id: id as i32,
                name: v.name.into(),
                kind: v.kind.index() as i32,
                plate: v.plate.unwrap_or_default().into(),
                km: km
                    .map(|k| format!("{} {unit}", format_km(k)))
                    .unwrap_or_default()
                    .into(),
                due: due.map(dashboard::alert_title).unwrap_or_default().into(),
                due_date: due.map(|a| a.due_date.clone()).unwrap_or_default(),
                status: due.map_or(0, |a| a.status),
                holder: holder.into(),
                cost: format_amount(cost).into(),
            },
        });
    }
    sort(&mut entries, ui.get_fleet_sort(), ui.get_fleet_descending());
    st.fleet_rows
        .set_vec(entries.into_iter().map(|e| e.row).collect::<Vec<_>>());
    Ok(())
}

/// Colonnes : 0 nom, 1 type, 2 compteur, 3 échéance, 4 conducteur, 5 dépenses.
fn sort(entries: &mut [Entry], column: i32, descending: bool) {
    entries.sort_by(|a, b| {
        let by_name = || fold(&a.row.name).cmp(&fold(&b.row.name));
        let order = match column {
            1 => a.row.kind.cmp(&b.row.kind),
            2 => a.km.cmp(&b.km),
            3 => a.due.cmp(&b.due),
            4 => fold(&a.row.holder).cmp(&fold(&b.row.holder)),
            5 => a.cost.cmp(&b.cost),
            _ => by_name(),
        };
        let order = if descending { order.reverse() } else { order };
        order.then_with(by_name)
    });
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_show_fleet(move || {
        c.run(|st, ui| {
            refresh(st, ui)?;
            Ok(None)
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_sort_both_ways() {
        let entry = |name: &str, km, cost| Entry {
            km,
            due: (0, 0),
            cost,
            row: FleetRow {
                name: name.into(),
                ..Default::default()
            },
        };
        let mut all = vec![
            entry("Golf", 9, 1),
            entry("Élan", 200, 1),
            entry("Clio", 30, 5),
        ];
        let names = |e: &[Entry]| e.iter().map(|e| e.row.name.to_string()).collect::<Vec<_>>();
        sort(&mut all, 0, false);
        assert_eq!(names(&all), ["Clio", "Élan", "Golf"]);
        sort(&mut all, 2, true);
        assert_eq!(names(&all), ["Élan", "Clio", "Golf"]);
        // Égalité : par nom, dans les deux sens.
        sort(&mut all, 5, true);
        assert_eq!(names(&all), ["Clio", "Élan", "Golf"]);
    }
}
