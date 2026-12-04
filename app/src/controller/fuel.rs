//! Onglet Carburant : pleins et recharges, consommation et coûts.

use rouage_core::fuel::{format_consumption, format_quantity, parse_quantity, summarize};
use rouage_core::input::{amount_for_input, format_amount, format_date, format_km, non_empty};
use rouage_core::{Energy, FuelEntry, FuelUnit};
use slint::{ModelRc, SharedString, VecModel};

use super::{
    Ctx, Msg, Notice, State, amount_field, date_field, done, km_field, refresh_readings, today,
    unit_label,
};
use crate::{AppWindow, FuelForm, FuelRow, FuelSummaryView};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_new_fuel(move || {
        c.run(|st, ui| {
            start_new(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_fuel(move |id| {
        c.run(|st, ui| {
            let f = st.store.get_fuel(i64::from(id))?;
            ui.set_fuel_form(FuelForm {
                id,
                date: format_date(f.date).into(),
                km: f.km.to_string().into(),
                quantity: format_quantity(f.quantity).into(),
                unit: f.unit.index() as i32,
                price: f.price.map(amount_for_input).unwrap_or_default().into(),
                full: f.full_tank,
                station: f.station.unwrap_or_default().into(),
                km_hint: SharedString::default(),
            });
            refresh_stations(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_fuel(move || {
        c.run(|st, ui| {
            let f = from_form(st, &ui.get_fuel_form())?;
            match f.id {
                Some(_) => st.store.update_fuel(&f)?,
                None => {
                    st.store.insert_fuel(&f)?;
                }
            }
            close(ui);
            refresh(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::FuelSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_fuel(move || {
        c.run(|st, ui| {
            let id = ui.get_fuel_form().id;
            if id > 0 {
                super::keep_for_undo(st, "fuel_entry", i64::from(id))?;
                st.store.delete_fuel(i64::from(id))?;
            }
            close(ui);
            refresh(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::FuelDeleted)
        })
    });
}

fn close(ui: &AppWindow) {
    ui.set_fuel_form(FuelForm {
        id: -1,
        ..Default::default()
    });
}

/// Ouvre la saisie d'un plein daté du jour, dans l'unité du dernier plein (ou en kWh pour un
/// véhicule électrique).
fn start_new(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let last = st.store.list_fuel(st.selected)?.into_iter().next();
    let unit = match &last {
        Some(f) => f.unit,
        None => match st.store.get_vehicle(st.selected)?.energy {
            Some(Energy::Electric) => FuelUnit::Kwh,
            _ => FuelUnit::Litre,
        },
    };
    let current = st.store.current_km(st.selected)?;
    ui.set_fuel_form(FuelForm {
        id: 0,
        date: format_date(today()).into(),
        unit: unit.index() as i32,
        full: true,
        station: last.and_then(|f| f.station).unwrap_or_default().into(),
        km_hint: current
            .map(|k| format!("{} {}", format_km(k), unit_label(st)))
            .unwrap_or_default()
            .into(),
        ..Default::default()
    });
    refresh_stations(st, ui);
    Ok(())
}

fn from_form(st: &State, f: &FuelForm) -> Result<FuelEntry, Notice> {
    let date = date_field(&f.date)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let km = km_field(&f.km)?.ok_or_else(|| Notice::new(Msg::BadKm, ""))?;
    let quantity = parse_quantity(&f.quantity)
        .map_err(|_| Notice::new(Msg::BadQuantity, f.quantity.as_str()))?
        .ok_or_else(|| Notice::new(Msg::BadQuantity, ""))?;
    let mut e = FuelEntry::new(st.selected, date, km, quantity);
    e.id = (f.id > 0).then_some(i64::from(f.id));
    e.unit = FuelUnit::from_index(f.unit.max(0) as usize);
    e.price = amount_field(&f.price)?;
    e.full_tank = f.full;
    e.station = non_empty(&f.station);
    Ok(e)
}

fn refresh_stations(st: &State, ui: &AppWindow) {
    let names: Vec<SharedString> = st
        .store
        .fuel_stations()
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect();
    ui.set_fuel_stations(ModelRc::new(VecModel::from(names)));
}

pub(super) fn unit_symbol(u: FuelUnit) -> &'static str {
    match u {
        FuelUnit::Litre => "l",
        FuelUnit::Kwh => "kWh",
    }
}

/// Recharge l'historique et le résumé du véhicule affiché. Litres et kWh (hybrides rechargeables)
/// sont calculés séparément ; le résumé suit l'unité du dernier plein.
pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let list = st.store.list_fuel(st.selected)?;
    let dist = unit_label(st);
    let mut consumption = vec![None; list.len()];
    for unit in FuelUnit::ALL {
        let idx: Vec<usize> = (0..list.len()).filter(|&i| list[i].unit == unit).collect();
        let group: Vec<FuelEntry> = idx.iter().map(|&i| list[i].clone()).collect();
        let s = summarize(&group);
        for (k, &i) in idx.iter().enumerate() {
            consumption[i] = s.consumption[k];
        }
    }
    let rows: Vec<FuelRow> = list
        .iter()
        .zip(&consumption)
        .map(|(f, c)| {
            let sym = unit_symbol(f.unit);
            FuelRow {
                id: f.id.unwrap_or_default() as i32,
                date: format_date(f.date).into(),
                km: format!("{} {dist}", format_km(f.km)).into(),
                quantity: format!("{} {sym}", format_quantity(f.quantity)).into(),
                price: f.price.map(format_amount).unwrap_or_default().into(),
                unit_price: f
                    .unit_price()
                    .map(|p| format!("{}/{sym}", format_unit_price(p)))
                    .unwrap_or_default()
                    .into(),
                full: f.full_tank,
                consumption: c
                    .map(|c| format!("{} {sym}/100 {dist}", format_consumption(c)))
                    .unwrap_or_default()
                    .into(),
                station: f.station.clone().unwrap_or_default().into(),
            }
        })
        .collect();
    st.fuel.set_vec(rows);

    let main_unit = list.first().map_or(FuelUnit::Litre, |f| f.unit);
    let group: Vec<FuelEntry> = list
        .iter()
        .filter(|f| f.unit == main_unit)
        .cloned()
        .collect();
    let s = summarize(&group);
    let sym = unit_symbol(main_unit);
    ui.set_fuel_summary(FuelSummaryView {
        count: list.len() as i32,
        average: s
            .average
            .map(|a| format!("{} {sym}/100 {dist}", format_consumption(a)))
            .unwrap_or_default()
            .into(),
        cost_per_100: s
            .cost_per_100km
            .map(|c| format!("{}/100 {dist}", format_amount(c.round() as i64)))
            .unwrap_or_default()
            .into(),
        total_cost: format_amount(list.iter().filter_map(|f| f.price).sum()).into(),
        total_quantity: format!("{} {sym}", format_quantity(s.total_quantity)).into(),
        last_unit_price: group
            .first()
            .and_then(FuelEntry::unit_price)
            .map(|p| format!("{}/{sym}", format_unit_price(p)))
            .unwrap_or_default()
            .into(),
    });
    Ok(())
}

/// Prix au litre avec trois décimales, comme à la pompe : « 1,799 € ».
fn format_unit_price(cents: f64) -> String {
    rouage_core::input::decimal(format!("{:.3} €", cents / 100.0))
}
