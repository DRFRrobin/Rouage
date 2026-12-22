//! Contrôles techniques : historique, saisie et prochaine échéance.

use std::path::Path;

use rouage_core::input::{amount_for_input, format_amount, format_date, format_km, non_empty};
use rouage_core::inspection::{DueSource, next_inspection_due, next_pollution_due};
use rouage_core::{Inspection, InspectionResult, ProviderKind};
use slint::{ModelRc, SharedString, VecModel};

use super::{
    Ctx, Editor, Msg, Notice, Outcome, State, amount_field, date_field, done, import_document,
    km_field, refresh_readings, today, unit_label,
};
use crate::{AlertRow, AppWindow, InspectionDue, InspectionForm, InspectionRow, files};

/// Préavis avant l'échéance du contrôle technique (passage en « bientôt »).
pub const WARN_DAYS: i64 = 60;

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_new_inspection(move || {
        c.run(|st, ui| {
            start_new(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_inspection(move |id| {
        c.run(|st, ui| {
            let i = st.store.get_inspection(i64::from(id))?;
            let center = i
                .provider_id
                .and_then(|p| st.store.provider_name(p).ok())
                .unwrap_or_default();
            let report_name = i
                .report_id
                .and_then(|r| st.store.attachment_info(r).ok())
                .map(|a| a.file_name)
                .unwrap_or_default();
            ui.set_inspection_form(InspectionForm {
                id,
                date: format_date(i.date).into(),
                km: i.km.map(|k| k.to_string()).unwrap_or_default().into(),
                result: i.result.index() as i32,
                center: center.into(),
                price: i.price.map(amount_for_input).unwrap_or_default().into(),
                defects: i.defects.unwrap_or_default().into(),
                next_due: i.next_due.map(format_date).unwrap_or_default().into(),
                report_id: i.report_id.unwrap_or_default() as i32,
                report_name: report_name.into(),
                pollution: i.pollution,
                can_pollution: i.pollution || is_van(st),
            });
            refresh_center_names(st, ui);
            super::open_editor(st, ui, Editor::INSPECTION);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_attach_report(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            attach_report_file(st, ui, &path)
        })
    });

    let c = ctx.clone();
    ui.on_detach_report(move || {
        c.run(|_, ui| {
            let mut f = ui.get_inspection_form();
            f.report_id = 0;
            f.report_name = SharedString::default();
            ui.set_inspection_form(f);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_inspection(move || {
        c.run(|st, ui| {
            let i = from_form(st, &ui.get_inspection_form())?;
            match i.id {
                Some(_) => st.store.update_inspection(&i)?,
                None => {
                    st.store.insert_inspection(&i)?;
                }
            }
            ui.set_editor(Editor::NONE);
            refresh(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::InspectionSaved)
        })
    });

    let c = ctx.clone();
    ui.on_cancel_inspection(move || {
        c.run(|st, ui| {
            ui.set_editor(Editor::NONE);
            st.store.purge_orphan_attachments()?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_delete_inspection(move || {
        c.run(|st, ui| {
            let id = ui.get_inspection_form().id;
            if id > 0 {
                super::keep_for_undo(st, "inspection", i64::from(id))?;
                st.store.delete_inspection(i64::from(id))?;
            }
            ui.set_editor(Editor::NONE);
            refresh(st, ui)?;
            refresh_readings(st, ui)?;
            done(Msg::InspectionDeleted)
        })
    });
}

/// Seuls les utilitaires ont un contrôle pollution à part.
fn is_van(st: &State) -> bool {
    st.store
        .get_vehicle(st.selected)
        .is_ok_and(|v| v.kind == rouage_core::VehicleKind::Van)
}

/// Ouvre le formulaire d'un nouveau contrôle, daté du jour.
pub(super) fn start_new(st: &mut State, ui: &AppWindow) {
    ui.set_inspection_form(InspectionForm {
        date: format_date(today()).into(),
        can_pollution: is_van(st),
        ..Default::default()
    });
    refresh_center_names(st, ui);
    super::open_editor(st, ui, Editor::INSPECTION);
}

/// Joint un document comme procès-verbal du contrôle en cours de saisie.
pub(super) fn attach_report_file(st: &State, ui: &AppWindow, path: &Path) -> Outcome {
    let (id, name) = import_document(st, path)?;
    let mut f = ui.get_inspection_form();
    f.report_id = id as i32;
    f.report_name = name.into();
    ui.set_inspection_form(f);
    Ok(None)
}

fn from_form(st: &State, f: &InspectionForm) -> Result<Inspection, Notice> {
    let date = date_field(&f.date)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let mut i = Inspection::new(
        st.selected,
        date,
        InspectionResult::from_index(f.result.max(0) as usize),
    );
    i.id = (f.id > 0).then_some(i64::from(f.id));
    i.pollution = f.pollution;
    i.km = km_field(&f.km)?;
    i.price = amount_field(&f.price)?;
    i.defects = non_empty(&f.defects);
    i.next_due = date_field(&f.next_due)?;
    i.report_id = (f.report_id > 0).then_some(i64::from(f.report_id));
    i.provider_id = match non_empty(&f.center) {
        Some(name) => Some(
            st.store
                .find_or_create_provider(ProviderKind::InspectionCenter, &name)?,
        ),
        None => None,
    };
    Ok(i)
}

fn refresh_center_names(st: &State, ui: &AppWindow) {
    let names: Vec<SharedString> = st
        .store
        .provider_names(ProviderKind::InspectionCenter)
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect();
    ui.set_center_names(ModelRc::new(VecModel::from(names)));
}

/// Échéance du contrôle technique d'un véhicule, pour l'onglet et le tableau de bord.
pub(super) fn due_of(st: &State, vehicle_id: i64) -> Result<InspectionDue, Notice> {
    let v = st.store.get_vehicle(vehicle_id)?;
    let mut list = st.store.list_inspections(vehicle_id)?;
    list.retain(|i| !i.pollution);
    let applicable = rouage_core::inspection::inspection_period(v.kind).is_some();
    // Sans contrôle saisi, la date X.1 de la carte grise prime sur le calcul depuis la mise en
    // circulation.
    let from_card = list
        .is_empty()
        .then(|| st.store.get_registration(vehicle_id).ok().flatten())
        .flatten()
        .and_then(|c| c.next_inspection())
        .filter(|_| applicable);
    let computed = || {
        next_inspection_due(v.kind, v.first_registration, &list).map(|(d, s)| {
            (
                d,
                match s {
                    DueSource::Report => 0,
                    DueSource::LastInspection => 1,
                    DueSource::Recheck => 2,
                    DueSource::FirstRegistration => 3,
                },
            )
        })
    };
    let Some((date, source)) = from_card.map(|d| (d, 4)).or_else(computed) else {
        return Ok(InspectionDue {
            applicable,
            ..Default::default()
        });
    };
    let days = i64::from((date - today()).get_days());
    Ok(InspectionDue {
        applicable,
        known: true,
        date: format_date(date).into(),
        status: if days < 0 {
            2
        } else if days <= WARN_DAYS {
            1
        } else {
            0
        },
        days: days as i32,
        source,
    })
}

/// Échéance du contrôle pollution d'un utilitaire et dernier contrôle pollution fait.
pub(super) fn pollution_alert(st: &State, vehicle_id: i64) -> Result<Option<AlertRow>, Notice> {
    let v = st.store.get_vehicle(vehicle_id)?;
    let list = st.store.list_inspections(vehicle_id)?;
    let Some(date) = next_pollution_due(v.kind, v.energy, v.first_registration, &list) else {
        return Ok(None);
    };
    let days = (date - today()).get_days();
    Ok(Some(AlertRow {
        rule_id: -2,
        vehicle_id: vehicle_id as i32,
        vehicle_name: v.name.as_str().into(),
        category: -5,
        status: if days < 0 {
            2
        } else if i64::from(days) <= WARN_DAYS {
            1
        } else {
            0
        },
        due_date: format_date(date).into(),
        days,
        last: list
            .iter()
            .find(|i| i.pollution)
            .map(|i| format_date(i.date))
            .unwrap_or_default()
            .into(),
        active: true,
        ..Default::default()
    }))
}

/// Recharge l'historique et l'échéance du véhicule affiché.
pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let unit = unit_label(st);
    let rows: Vec<InspectionRow> = st
        .store
        .list_inspections(st.selected)?
        .into_iter()
        .map(|i| InspectionRow {
            id: i.id.unwrap_or_default() as i32,
            date: format_date(i.date).into(),
            km: i
                .km
                .map(|k| format!("{} {unit}", format_km(k)))
                .unwrap_or_default()
                .into(),
            result: i.result.index() as i32,
            center: i
                .provider_id
                .and_then(|p| st.store.provider_name(p).ok())
                .unwrap_or_default()
                .into(),
            price: i.price.map(format_amount).unwrap_or_default().into(),
            defects: i
                .defects
                .as_deref()
                .map(|d| d.lines().next().unwrap_or_default())
                .unwrap_or_default()
                .into(),
            report_id: i.report_id.unwrap_or_default() as i32,
            pollution: i.pollution,
        })
        .collect();
    st.inspections.set_vec(rows);
    ui.set_inspection_due(due_of(st, st.selected)?);
    Ok(())
}
