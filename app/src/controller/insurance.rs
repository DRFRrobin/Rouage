//! Assurance : contrats du véhicule (onglet Papiers) et alerte de fin de contrat.

use rouage_core::input::{amount_for_input, format_amount, format_date, non_empty};
use rouage_core::insurance::{PolicyState, coverage_end};
use rouage_core::{InsurancePolicy, ProviderKind};
use slint::{ModelRc, SharedString, VecModel};

use super::{Ctx, Msg, Notice, State, amount_field, date_field, done, import_document, today};
use crate::{AlertRow, AppWindow, InsuranceForm, InsuranceRow, files};

/// Préavis avant la fin d'un contrat.
const WARN_DAYS: i64 = 30;

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_new_insurance(move || {
        c.run(|st, ui| {
            // Nouveau contrat : il prend la suite du dernier, avec le même assureur et la même
            // formule.
            let last = st.store.list_insurance(st.selected)?.into_iter().next();
            let start = last
                .as_ref()
                .and_then(|p| p.end_date)
                .and_then(|d| d.tomorrow().ok())
                .unwrap_or_else(today);
            let next_end = start
                .checked_add(jiff::Span::new().years(1))
                .ok()
                .and_then(|d| d.yesterday().ok());
            ui.set_insurance_form(InsuranceForm {
                id: 0,
                insurer: last
                    .as_ref()
                    .and_then(|p| p.provider_id)
                    .and_then(|id| st.store.provider_name(id).ok())
                    .unwrap_or_default()
                    .into(),
                contract: last
                    .as_ref()
                    .and_then(|p| p.contract_no.clone())
                    .unwrap_or_default()
                    .into(),
                coverage: last
                    .as_ref()
                    .and_then(|p| p.coverage.clone())
                    .unwrap_or_default()
                    .into(),
                start: format_date(start).into(),
                end: next_end.map(format_date).unwrap_or_default().into(),
                ..Default::default()
            });
            refresh_insurers(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_insurance(move |id| {
        c.run(|st, ui| {
            let p = st.store.get_insurance(i64::from(id))?;
            ui.set_insurance_form(InsuranceForm {
                id,
                insurer: p
                    .provider_id
                    .and_then(|id| st.store.provider_name(id).ok())
                    .unwrap_or_default()
                    .into(),
                contract: p.contract_no.unwrap_or_default().into(),
                coverage: p.coverage.unwrap_or_default().into(),
                start: format_date(p.start_date).into(),
                end: p.end_date.map(format_date).unwrap_or_default().into(),
                premium: p.premium.map(amount_for_input).unwrap_or_default().into(),
                deductible: p
                    .deductible
                    .map(amount_for_input)
                    .unwrap_or_default()
                    .into(),
                certificate_id: p.certificate_id.unwrap_or_default() as i32,
                certificate_name: p
                    .certificate_id
                    .and_then(|a| st.store.attachment_info(a).ok())
                    .map(|a| a.file_name)
                    .unwrap_or_default()
                    .into(),
            });
            refresh_insurers(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_attach_insurance_certificate(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            let (id, name) = import_document(st, &path)?;
            let mut f = ui.get_insurance_form();
            f.certificate_id = id as i32;
            f.certificate_name = name.into();
            ui.set_insurance_form(f);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_insurance(move || {
        c.run(|st, ui| {
            let p = from_form(st, &ui.get_insurance_form())?;
            match p.id {
                Some(_) => st.store.update_insurance(&p)?,
                None => {
                    st.store.insert_insurance(&p)?;
                }
            }
            close(ui);
            st.store.purge_orphan_attachments()?;
            refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::InsuranceSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_insurance(move || {
        c.run(|st, ui| {
            let id = ui.get_insurance_form().id;
            if id > 0 {
                super::keep_for_undo(st, "insurance_policy", i64::from(id))?;
                st.store.delete_insurance(i64::from(id))?;
            }
            close(ui);
            refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::InsuranceDeleted)
        })
    });
}

fn close(ui: &AppWindow) {
    ui.set_insurance_form(InsuranceForm {
        id: -1,
        ..Default::default()
    });
}

fn from_form(st: &State, f: &InsuranceForm) -> Result<InsurancePolicy, Notice> {
    let start = date_field(&f.start)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let mut p = InsurancePolicy::new(st.selected, start);
    p.id = (f.id > 0).then_some(i64::from(f.id));
    p.end_date = date_field(&f.end)?;
    p.contract_no = non_empty(&f.contract);
    p.coverage = non_empty(&f.coverage);
    p.premium = amount_field(&f.premium)?;
    p.deductible = amount_field(&f.deductible)?;
    p.certificate_id = (f.certificate_id > 0).then_some(i64::from(f.certificate_id));
    p.provider_id = match non_empty(&f.insurer) {
        Some(name) => Some(
            st.store
                .find_or_create_provider(ProviderKind::Insurer, &name)?,
        ),
        None => None,
    };
    Ok(p)
}

fn refresh_insurers(st: &State, ui: &AppWindow) {
    let names: Vec<SharedString> = st
        .store
        .provider_names(ProviderKind::Insurer)
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect();
    ui.set_insurer_names(ModelRc::new(VecModel::from(names)));
}

pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let today = today();
    let rows: Vec<InsuranceRow> = st
        .store
        .list_insurance(st.selected)?
        .into_iter()
        .map(|p| InsuranceRow {
            id: p.id.unwrap_or_default() as i32,
            insurer: p
                .provider_id
                .and_then(|id| st.store.provider_name(id).ok())
                .unwrap_or_default()
                .into(),
            contract: p.contract_no.clone().unwrap_or_default().into(),
            coverage: p.coverage.clone().unwrap_or_default().into(),
            start: format_date(p.start_date).into(),
            end: p.end_date.map(format_date).unwrap_or_default().into(),
            state: match p.state(today) {
                PolicyState::Upcoming => 0,
                PolicyState::Active => 1,
                PolicyState::Ended => 2,
            },
            premium: p.premium.map(format_amount).unwrap_or_default().into(),
            deductible: p.deductible.map(format_amount).unwrap_or_default().into(),
            certificate_id: p.certificate_id.unwrap_or_default() as i32,
        })
        .collect();
    st.insurance.set_vec(rows);
    let _ = ui;
    Ok(())
}

/// Ligne d'alerte « fin de l'assurance », s'il y a une échéance à surveiller.
pub(super) fn alert_row(
    st: &State,
    vehicle_id: i64,
    name: &str,
) -> Result<Option<AlertRow>, Notice> {
    let policies = st.store.list_insurance(vehicle_id)?;
    let Some(end) = coverage_end(&policies) else {
        return Ok(None);
    };
    let days = i64::from((end - today()).get_days());
    let insurer = policies
        .iter()
        .find(|p| p.end_date == Some(end))
        .and_then(|p| p.provider_id)
        .and_then(|id| st.store.provider_name(id).ok())
        .unwrap_or_default();
    Ok(Some(AlertRow {
        rule_id: -1,
        vehicle_id: vehicle_id as i32,
        vehicle_name: name.into(),
        category: -2,
        label: insurer.into(),
        status: if days < 0 {
            2
        } else if days <= WARN_DAYS {
            1
        } else {
            0
        },
        due_date: format_date(end).into(),
        days: days as i32,
        active: true,
        ..Default::default()
    }))
}
