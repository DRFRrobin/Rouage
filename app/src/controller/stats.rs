//! Statistiques : dépenses par mois et par poste, coût au kilomètre, comparaison des véhicules.

use rouage_core::input::{format_amount, format_km};
use rouage_core::stats::{
    CostCategory, Spend, cost_per_100km, cost_per_km, distance_in_year, year_stats, years,
};
use rouage_core::{DistanceUnit, Km};
use slint::{Model, ModelRc, SharedString, VecModel};

use super::{Ctx, Editor, Notice, State, today};
use crate::i18n::tr;
use crate::{AppWindow, StatBar, StatsView, VehicleCost};

/// Section « Statistiques » (propriété `section` d'app.slint).
const SECTION: i32 = 3;

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_show_stats(move || {
        c.run(|st, ui| {
            ui.set_editor(Editor::NONE);
            ui.set_section(SECTION);
            // On ouvre sur le véhicule affiché, s'il y en a un.
            st.stats_vehicle = (st.selected > 0).then_some(st.selected);
            st.stats_year = None;
            refresh(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_stats_changed(move || {
        c.run(|st, ui| {
            let i = usize::try_from(ui.get_stats_vehicle()).unwrap_or(0);
            st.stats_vehicle = i
                .checked_sub(1)
                .and_then(|i| st.stats_vehicle_ids.get(i).copied());
            let years: Vec<SharedString> = ui.get_stats_years().iter().collect();
            st.stats_year = usize::try_from(ui.get_stats_year())
                .ok()
                .and_then(|i| years.get(i))
                .and_then(|y| y.parse().ok());
            refresh(st, ui)?;
            Ok(None)
        })
    });
}

/// Montant arrondi à l'euro (« 1 234 € »), pour l'échelle du graphique.
fn whole_euros(cents: i64) -> String {
    format_amount((cents + 50) / 100 * 100).replace(",00", "")
}

/// Haut d'échelle « rond » (1, 2 ou 5 × 10ⁿ euros) au-dessus du maximum.
fn nice_top(max: i64) -> i64 {
    if max <= 0 {
        return 100;
    }
    let mut step = 100i64; // 1 €
    loop {
        for m in [1, 2, 5] {
            if step * m >= max {
                return step * m;
            }
        }
        step *= 10;
    }
}

fn ratio(v: i64, top: i64) -> f32 {
    if top <= 0 {
        0.0
    } else {
        (v as f64 / top as f64).clamp(0.0, 1.0) as f32
    }
}

fn percent(v: i64, total: i64) -> String {
    if total <= 0 {
        return String::new();
    }
    let p = (v as f64 * 100.0 / total as f64).round() as i64;
    format!("{p} %")
}

fn unit(st: &State, id: i64) -> &'static str {
    match st.store.get_vehicle(id).map(|v| v.distance_unit) {
        Ok(DistanceUnit::Miles) => "mi",
        _ => "km",
    }
}

pub(super) fn refresh(st: &mut State, ui: &AppWindow) -> Result<(), Notice> {
    let vehicles = st.store.list_all_vehicles()?;
    st.stats_vehicle_ids = vehicles.iter().filter_map(|v| v.id).collect();
    let mut names: Vec<SharedString> = vec![tr("Tous les véhicules").into()];
    names.extend(vehicles.iter().map(|v| SharedString::from(v.name.as_str())));
    ui.set_stats_vehicles(ModelRc::new(VecModel::from(names)));
    if st
        .stats_vehicle
        .is_some_and(|id| !st.stats_vehicle_ids.contains(&id))
    {
        st.stats_vehicle = None;
    }
    let vehicle_index = st
        .stats_vehicle
        .and_then(|id| st.stats_vehicle_ids.iter().position(|v| *v == id))
        .map_or(0, |i| i + 1);
    ui.set_stats_vehicle(vehicle_index as i32);

    let shown: Vec<i64> = match st.stats_vehicle {
        Some(id) => vec![id],
        None => st.stats_vehicle_ids.clone(),
    };
    let per_vehicle: Vec<(i64, Vec<Spend>)> = shown
        .iter()
        .map(|&id| Ok((id, st.store.spends(id)?)))
        .collect::<Result<_, Notice>>()?;
    let all: Vec<Spend> = per_vehicle
        .iter()
        .flat_map(|(_, s)| s.iter().copied())
        .collect();

    let mut year_list = years(&all);
    if year_list.is_empty() {
        year_list.push(today().year());
    }
    let year = st
        .stats_year
        .filter(|y| year_list.contains(y))
        .unwrap_or(year_list[0]);
    st.stats_year = Some(year);
    let labels: Vec<SharedString> = year_list.iter().map(|y| y.to_string().into()).collect();
    ui.set_stats_years(ModelRc::new(VecModel::from(labels)));
    ui.set_stats_year(year_list.iter().position(|y| *y == year).unwrap_or(0) as i32);

    let ys = year_stats(&all, year);

    // Distance de l'année : somme des véhicules dont le compteur la donne. Le coût au km ne
    // compte que les dépenses de ces véhicules-là, pour ne pas le gonfler.
    let mut distance: Km = 0;
    let mut cost_with_distance = 0i64;
    let mut vehicle_rows = Vec::new();
    for (id, spends) in &per_vehicle {
        let total = year_stats(spends, year).total;
        let d = distance_in_year(&st.store.list_odometer_readings(*id)?, year);
        if let Some(d) = d {
            distance += d;
            cost_with_distance += total;
        }
        let name = vehicles
            .iter()
            .find(|v| v.id == Some(*id))
            .map(|v| v.name.clone())
            .unwrap_or_default();
        vehicle_rows.push((name, total, d.and_then(|d| cost_per_km(total, d))));
    }
    let unit_label = match st.stats_vehicle {
        Some(id) => unit(st, id),
        None => "km",
    };

    // Moyenne mensuelle : sur les mois écoulés pour l'année en cours.
    let months_elapsed = if year == today().year() {
        i64::from(today().month())
    } else {
        12
    };

    let top = nice_top(ys.months.iter().copied().max().unwrap_or(0));
    let months: Vec<StatBar> = ys
        .months
        .iter()
        .enumerate()
        .map(|(i, v)| StatBar {
            index: i as i32,
            value: format_amount(*v).into(),
            ratio: ratio(*v, top),
            share: SharedString::new(),
        })
        .collect();

    let cat_max = ys.by_category.iter().copied().max().unwrap_or(0);
    let mut categories: Vec<StatBar> = CostCategory::ALL
        .iter()
        .map(|c| {
            let v = ys.by_category[c.index()];
            StatBar {
                index: c.index() as i32,
                value: format_amount(v).into(),
                ratio: ratio(v, cat_max),
                share: percent(v, ys.total).into(),
            }
        })
        .filter(|b| b.ratio > 0.0)
        .collect();
    categories.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));

    vehicle_rows.sort_by_key(|v| std::cmp::Reverse(v.1));
    let veh_max = vehicle_rows.first().map_or(0, |v| v.1);
    let vehicles_view: Vec<VehicleCost> = vehicle_rows
        .into_iter()
        .map(|(name, total, per_km)| VehicleCost {
            name: name.into(),
            total: format_amount(total).into(),
            per_km: per_km.map(format_amount).unwrap_or_default().into(),
            ratio: ratio(total, veh_max),
        })
        .collect();

    ui.set_stats(StatsView {
        has_data: !all.is_empty(),
        total: format_amount(ys.total).into(),
        per_month: format_amount(ys.total / months_elapsed.max(1)).into(),
        distance: if distance > 0 {
            format!("{} {unit_label}", format_km(distance)).into()
        } else {
            SharedString::new()
        },
        per_km: cost_per_km(cost_with_distance, distance)
            .map(format_amount)
            .unwrap_or_default()
            .into(),
        per_100: cost_per_100km(cost_with_distance, distance)
            .map(format_amount)
            .unwrap_or_default()
            .into(),
        scale_top: whole_euros(top).into(),
        scale_mid: whole_euros(top / 2).into(),
        months: ModelRc::new(VecModel::from(months)),
        categories: ModelRc::new(VecModel::from(categories)),
        vehicles: ModelRc::new(VecModel::from(vehicles_view)),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::nice_top;

    #[test]
    fn scale_top_is_round() {
        assert_eq!(nice_top(0), 100);
        assert_eq!(nice_top(4_300), 5_000);
        assert_eq!(nice_top(12_000), 20_000);
        assert_eq!(nice_top(60_000), 100_000);
    }
}
