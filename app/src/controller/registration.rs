//! Onglet Carte grise : saisie des rubriques à côté du scan d'origine, et report sur la fiche.

use std::path::Path;

use rouage_core::RegistrationCard;
use rouage_core::input::format_date;
use rouage_core::registration::{FIELDS, SECTION_COUNT, is_valid};
use slint::{ModelRc, SharedString, VecModel};

use super::{
    Ctx, Msg, Notice, Outcome, State, done, form_from_vehicle, import_document, inspections,
    refresh_vehicles, today,
};
use crate::{AppWindow, RegField, RegSection, RegistrationView, files};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_registration_field_edited(move |code, value| {
        c.run(|st, ui| {
            st.registration.set(&code, &value);
            if !st.registration_dirty {
                st.registration_dirty = true;
                show_view(st, ui);
            }
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_registration(move || c.run(save));

    let c = ctx.clone();
    ui.on_apply_registration(move || {
        c.run(|st, ui| {
            save(st, ui)?;
            let mut v = st.store.get_vehicle(st.selected)?;
            let n = st.registration.apply_to(&mut v);
            if n == 0 {
                return done(Msg::VehicleAlreadyMatchesCard);
            }
            st.store.update_vehicle(&v)?;
            ui.set_vehicle_form(form_from_vehicle(&v));
            refresh_vehicles(st);
            inspections::refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            Ok(Some(Notice::new(
                Msg::VehicleUpdatedFromCard,
                n.to_string(),
            )))
        })
    });

    let c = ctx.clone();
    ui.on_attach_registration_scan(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            attach_scan_file(st, ui, &path)?;
            Ok(Some(Notice::new(
                Msg::ScanAttached,
                files::file_name(&path),
            )))
        })
    });

    let c = ctx.clone();
    ui.on_detach_registration_scan(move || {
        c.run(|st, ui| {
            st.registration.scan_id = None;
            persist(st)?;
            refresh(st, ui)?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_delete_registration(move || {
        c.run(|st, ui| {
            if let Some(id) = st.registration.id {
                st.store.delete_registration(id)?;
            }
            refresh(st, ui)?;
            inspections::refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::RegistrationDeleted)
        })
    });
}

/// Joint (ou remplace) le scan de la carte grise du véhicule affiché, et l'enregistre aussitôt.
pub(super) fn attach_scan_file(st: &mut State, ui: &AppWindow, path: &Path) -> Outcome {
    let (id, _) = import_document(st, path)?;
    st.registration.scan_id = Some(id);
    persist(st)?;
    refresh(st, ui)?;
    Ok(None)
}

/// Écrit la carte en cours (avec ses modifications éventuelles) sans changer l'affichage.
fn persist(st: &mut State) -> Result<(), Notice> {
    let id = st.store.save_registration(&st.registration)?;
    st.registration.id = Some(id);
    Ok(())
}

fn save(st: &mut State, ui: &AppWindow) -> Outcome {
    st.registration.validated_at = Some(today());
    // Une rubrique corrigée à la main n'est plus « à vérifier ».
    let card = &mut st.registration;
    card.confidence
        .retain(|code, _| card.values.contains_key(code));
    persist(st)?;
    refresh(st, ui)?;
    inspections::refresh(st, ui)?;
    super::alerts::refresh(st, ui)?;
    let invalid = st.registration.invalid_codes();
    if invalid.is_empty() {
        done(Msg::RegistrationSaved)
    } else {
        Ok(Some(Notice::new(
            Msg::RegistrationInvalid,
            invalid.join(", "),
        )))
    }
}

/// Recharge la carte du véhicule affiché depuis le fichier (les saisies non enregistrées sont
/// abandonnées).
pub(super) fn refresh(st: &mut State, ui: &AppWindow) -> Result<(), Notice> {
    st.registration = match st.store.get_registration(st.selected)? {
        Some(c) => c,
        None => RegistrationCard::new(st.selected),
    };
    st.registration_dirty = false;
    let sections: Vec<RegSection> = (0..SECTION_COUNT)
        .map(|s| RegSection {
            index: i32::from(s),
            fields: ModelRc::new(VecModel::from(
                FIELDS
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.section == s)
                    .map(|(i, d)| field_row(&st.registration, i, d))
                    .collect::<Vec<_>>(),
            )),
        })
        .collect();
    st.registration_sections.set_vec(sections);
    show_view(st, ui);
    Ok(())
}

fn field_row(
    card: &RegistrationCard,
    index: usize,
    d: &rouage_core::registration::FieldDef,
) -> RegField {
    let value = card.get(d.code).unwrap_or_default();
    RegField {
        index: index as i32,
        code: d.code.into(),
        value: value.into(),
        invalid: !value.is_empty() && !is_valid(d.kind, value),
        confidence: card
            .confidence
            .get(d.code)
            .map_or(-1, |c| (c * 100.0).round() as i32),
    }
}

fn show_view(st: &State, ui: &AppWindow) {
    let card = &st.registration;
    let (scan_name, scan_image) = match card.scan_id {
        Some(id) => {
            let name = st
                .store
                .attachment_info(id)
                .map(|a| a.file_name)
                .unwrap_or_default();
            let image = st
                .store
                .attachment_data(id)
                .ok()
                .and_then(|b| files::to_slint_image(&b));
            (name, image)
        }
        None => (String::new(), None),
    };
    ui.set_registration(RegistrationView {
        exists: card.id.is_some(),
        scan_id: card.scan_id.unwrap_or_default() as i32,
        scan_name: SharedString::from(scan_name),
        has_image: scan_image.is_some(),
        scan_image: scan_image.unwrap_or_default(),
        validated: card
            .validated_at
            .map(format_date)
            .unwrap_or_default()
            .into(),
        dirty: st.registration_dirty,
        invalid_count: card.invalid_codes().len() as i32,
    });
}
