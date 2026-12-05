//! Pneus : jeux montés ou stockés (vue de l'onglet Entretiens), alerte d'usure et d'âge.

use rouage_core::input::{amount_for_input, format_amount, format_date, format_km, non_empty};
use rouage_core::tire::{TireState, format_tread, parse_dot, parse_tread, tread_for_input};
use rouage_core::{TireSeason, TireSet};
use slint::{ModelRc, SharedString, VecModel};

use super::{Ctx, Msg, Notice, State, amount_field, date_field, done, km_field, today, unit_label};
use crate::i18n::{tr, trf};
use crate::{AlertRow, AppWindow, TireForm, TireRow};

/// Identifiant des lignes d'alerte « pneus » : -(BASE + id du jeu).
pub(super) const ALERT_BASE: i32 = 200_000;

fn state_code(s: TireState) -> i32 {
    match s {
        TireState::Good => 0,
        TireState::Watch => 1,
        TireState::Replace => 2,
    }
}

fn closed() -> TireForm {
    TireForm {
        id: -1,
        ..Default::default()
    }
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_new_tires(move || {
        c.run(|st, ui| {
            // Nouveau jeu : même dimension que le dernier, monté aujourd'hui au compteur actuel.
            let last = st.store.list_tire_sets(st.selected)?.into_iter().next();
            let km = st.store.current_km(st.selected)?;
            ui.set_tire_form(TireForm {
                id: 0,
                dimension: last.and_then(|t| t.dimension).unwrap_or_default().into(),
                mounted_date: format_date(today()).into(),
                mounted_km: km.map(format_km).unwrap_or_default().into(),
                ..Default::default()
            });
            refresh_suggestions(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_tires(move |id| {
        c.run(|st, ui| {
            let t = st.store.get_tire_set(i64::from(id))?;
            ui.set_tire_form(TireForm {
                id,
                dimension: t.dimension.unwrap_or_default().into(),
                brand: t.brand.unwrap_or_default().into(),
                model: t.model.unwrap_or_default().into(),
                season: t.season.index() as i32,
                dot: t.dot.unwrap_or_default().into(),
                mounted_date: format_date(t.mounted_date).into(),
                mounted_km: t.mounted_km.map(format_km).unwrap_or_default().into(),
                removed_date: t.removed_date.map(format_date).unwrap_or_default().into(),
                removed_km: t.removed_km.map(format_km).unwrap_or_default().into(),
                tread: t.tread_mm.map(tread_for_input).unwrap_or_default().into(),
                tread_date: t.tread_date.map(format_date).unwrap_or_default().into(),
                price: t.price.map(amount_for_input).unwrap_or_default().into(),
                notes: t.notes.unwrap_or_default().into(),
            });
            refresh_suggestions(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_tires(move || {
        c.run(|st, ui| {
            let t = from_form(st, &ui.get_tire_form())?;
            match t.id {
                Some(_) => st.store.update_tire_set(&t)?,
                None => {
                    // Un nouveau jeu monté remplace celui qui l'était : il est démonté le même
                    // jour, au même compteur.
                    if t.is_mounted() {
                        for mut old in st.store.list_tire_sets(st.selected)? {
                            if old.is_mounted() && old.mounted_date <= t.mounted_date {
                                old.removed_date = Some(t.mounted_date);
                                old.removed_km = t.mounted_km;
                                st.store.update_tire_set(&old)?;
                            }
                        }
                    }
                    st.store.insert_tire_set(&t)?;
                }
            }
            ui.set_tire_form(closed());
            refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::TiresSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_tires(move || {
        c.run(|st, ui| {
            let id = ui.get_tire_form().id;
            if id > 0 {
                super::keep_for_undo(st, "tire_set", i64::from(id))?;
                st.store.delete_tire_set(i64::from(id))?;
            }
            ui.set_tire_form(closed());
            refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::TiresDeleted)
        })
    });
}

fn from_form(st: &State, f: &TireForm) -> Result<TireSet, Notice> {
    let mounted = date_field(&f.mounted_date)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let mut t = TireSet::new(st.selected, mounted);
    t.id = (f.id > 0).then_some(i64::from(f.id));
    t.dimension = non_empty(&f.dimension).map(|d| d.to_uppercase());
    t.brand = non_empty(&f.brand);
    t.model = non_empty(&f.model);
    t.season = TireSeason::from_index(f.season.max(0) as usize);
    t.dot = match non_empty(&f.dot) {
        None => None,
        Some(d) => match parse_dot(&d) {
            Some(_) => Some(d.chars().filter(|c| !c.is_whitespace()).collect()),
            None => return Err(Notice::new(Msg::BadDot, d)),
        },
    };
    t.mounted_km = km_field(&f.mounted_km)?;
    t.removed_date = date_field(&f.removed_date)?;
    t.removed_km = km_field(&f.removed_km)?;
    if t.removed_date.is_some_and(|d| d < mounted) {
        return Err(Notice::new(Msg::BadDate, f.removed_date.as_str()));
    }
    if let (Some(a), Some(b)) = (t.mounted_km, t.removed_km)
        && b < a
    {
        return Err(Notice::new(Msg::BadKm, f.removed_km.as_str()));
    }
    t.tread_mm = parse_tread(&f.tread).map_err(|_| Notice::new(Msg::BadTread, f.tread.as_str()))?;
    t.tread_date = date_field(&f.tread_date)?;
    if t.tread_mm.is_some() && t.tread_date.is_none() {
        t.tread_date = Some(today());
    }
    t.price = amount_field(&f.price)?;
    t.notes = non_empty(&f.notes);
    Ok(t)
}

fn refresh_suggestions(st: &State, ui: &AppWindow) {
    let (dims, brands) = st.store.tire_suggestions().unwrap_or_default();
    let model = |v: Vec<String>| {
        let v: Vec<SharedString> = v.into_iter().map(Into::into).collect();
        ModelRc::new(VecModel::from(v))
    };
    ui.set_tire_dimensions(model(dims));
    ui.set_tire_brands(model(brands));
}

fn title(t: &TireSet) -> String {
    match (&t.brand, &t.model) {
        (Some(b), Some(m)) => format!("{b} {m}"),
        (Some(b), None) => b.clone(),
        (None, Some(m)) => m.clone(),
        (None, None) => String::new(),
    }
}

fn age_text(t: &TireSet) -> String {
    match (t.age_years(today()), &t.dot) {
        (Some(a), Some(dot)) => trf("{} an(s) (DOT {})", &[&a.to_string(), dot]),
        _ => String::new(),
    }
}

pub(super) fn refresh(st: &State, _ui: &AppWindow) -> Result<(), Notice> {
    let today = today();
    let current = st.store.current_km(st.selected)?;
    let unit = unit_label(st);
    let rows: Vec<TireRow> = st
        .store
        .list_tire_sets(st.selected)?
        .into_iter()
        .map(|t| {
            let period = match t.removed_date {
                None => match t.mounted_km {
                    Some(km) => trf(
                        "Montés le {} à {} {}",
                        &[&format_date(t.mounted_date), &format_km(km), unit],
                    ),
                    None => trf("Montés le {}", &[&format_date(t.mounted_date)]),
                },
                Some(end) => trf(
                    "Du {} au {}",
                    &[&format_date(t.mounted_date), &format_date(end)],
                ),
            };
            TireRow {
                id: t.id.unwrap_or_default() as i32,
                title: title(&t).into(),
                dimension: t.dimension.clone().unwrap_or_default().into(),
                season: t.season.index() as i32,
                mounted: t.is_mounted(),
                period: period.into(),
                distance: t
                    .distance(current)
                    .map(|d| format!("{} {unit}", format_km(d)))
                    .unwrap_or_default()
                    .into(),
                tread: t.tread_mm.map(format_tread).unwrap_or_default().into(),
                tread_date: t.tread_date.map(format_date).unwrap_or_default().into(),
                tread_state: state_code(t.tread_state()),
                age: age_text(&t).into(),
                age_state: state_code(t.age_state(today)),
                state: state_code(t.state(today)),
                price: t.price.map(format_amount).unwrap_or_default().into(),
            }
        })
        .collect();
    st.tires.set_vec(rows);
    Ok(())
}

/// Lignes d'alerte : une par jeu monté usé ou trop vieux.
pub(super) fn alert_rows(st: &State, vehicle_id: i64, name: &str) -> Result<Vec<AlertRow>, Notice> {
    let today = today();
    Ok(st
        .store
        .list_tire_sets(vehicle_id)?
        .into_iter()
        .filter(|t| t.is_mounted() && t.state(today) != TireState::Good)
        .map(|t| {
            let mut notes = Vec::new();
            if let Some(mm) = t.tread_mm {
                match t.tread_state() {
                    TireState::Replace => notes.push(trf(
                        "Usure {} : minimum légal atteint (1,6 mm).",
                        &[&format_tread(mm)],
                    )),
                    TireState::Watch => notes.push(trf(
                        "Usure {} : moins de 3 mm, à remplacer bientôt.",
                        &[&format_tread(mm)],
                    )),
                    TireState::Good => {}
                }
            }
            match t.age_state(today) {
                TireState::Replace => {
                    notes.push(trf("{} : à remplacer.", &[&age_text(&t)]));
                }
                TireState::Watch => {
                    notes.push(trf("{} : à faire contrôler.", &[&age_text(&t)]));
                }
                TireState::Good => {}
            }
            let label = t
                .brand
                .clone()
                .or_else(|| t.dimension.clone())
                .unwrap_or_default();
            AlertRow {
                rule_id: -(ALERT_BASE + t.id.unwrap_or_default() as i32),
                vehicle_id: vehicle_id as i32,
                vehicle_name: name.into(),
                category: -4,
                label: label.into(),
                status: state_code(t.state(today)),
                note: notes.join(" ").into(),
                active: true,
                ..Default::default()
            }
        })
        .collect())
}

/// Libellé court pour la notification.
pub(super) fn notify_label() -> String {
    tr("Pneus")
}
