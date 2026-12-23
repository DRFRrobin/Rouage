//! Onglet Carte grise : saisie des rubriques à côté du scan d'origine, lecture automatique (OCR)
//! du scan, et report sur la fiche.

use std::cell::RefCell;
use std::path::Path;

use rouage_core::RegistrationCard;
use rouage_core::input::format_date;
use rouage_core::registration::{FIELDS, SECTION_COUNT, is_valid};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    Ctx, Msg, Notice, Outcome, State, done, form_from_vehicle, import_document, inspections,
    refresh_vehicles, today,
};
use crate::{AppWindow, RegField, RegSection, RegistrationView, files, ocr};

thread_local! {
    /// Contexte du contrôleur, pour livrer le résultat de la lecture faite en arrière-plan.
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// État de la lecture automatique affiché dans l'onglet.
pub(super) struct Ocr;
impl Ocr {
    pub(super) const IDLE: i32 = 0;
    pub(super) const DOWNLOADING: i32 = 1;
    pub(super) const READING: i32 = 2;
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));

    let c = ctx.clone();
    ui.on_read_registration_scan(move || {
        c.run(|st, ui| {
            let Some(scan) = st.registration.scan_id else {
                return Err(Notice::new(Msg::OcrNeedsImage, ""));
            };
            if !ui.get_registration().has_image {
                return Err(Notice::new(Msg::OcrNeedsImage, ""));
            }
            if !ocr::ready() {
                ui.set_ocr_for_invoice(false);
                ui.set_ocr_offer(true);
                return Ok(None);
            }
            start_reading(st, ui, scan, false)
        })
    });

    let c = ctx.clone();
    ui.on_download_ocr_and_read(move || {
        c.run(|st, ui| {
            ui.set_ocr_offer(false);
            let Some(scan) = st.registration.scan_id else {
                return Ok(None);
            };
            start_reading(st, ui, scan, true)
        })
    });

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
                super::keep_for_undo(st, "registration_card", id)?;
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

/// Lance la lecture du scan dans un fil à part (téléchargement des modèles d'abord si besoin).
fn start_reading(st: &State, ui: &AppWindow, scan: i64, download: bool) -> Outcome {
    if ui.get_ocr_state() != Ocr::IDLE {
        return Ok(None);
    }
    let bytes = st.store.attachment_data(scan)?;
    let vehicle = st.selected;
    ui.set_ocr_state(if download {
        Ocr::DOWNLOADING
    } else {
        Ocr::READING
    });
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        if download && let Err(e) = ocr::download() {
            finish(&weak, vehicle, Err(Notice::new(Msg::OcrDownloadFailed, e)));
            return;
        }
        let _ = weak.upgrade_in_event_loop(|ui| ui.set_ocr_state(Ocr::READING));
        let result = ocr::read(&bytes).map_err(|e| Notice::new(Msg::OcrFailed, e));
        finish(&weak, vehicle, result);
    });
    Ok(None)
}

fn finish(
    weak: &slint::Weak<AppWindow>,
    vehicle: i64,
    result: Result<rouage_ocr::engine::Reading, Notice>,
) {
    let _ = weak.upgrade_in_event_loop(move |ui| {
        ui.set_ocr_state(Ocr::IDLE);
        let Some(ctx) = CTX.with(|c| c.borrow().clone()) else {
            return;
        };
        ctx.run(|st, ui| {
            // L'utilisateur a changé de véhicule pendant la lecture : résultat abandonné.
            if st.selected != vehicle {
                return Ok(None);
            }
            apply_reading(st, ui, result?)
        });
    });
}

/// Reporte les rubriques lues dans la carte en cours, sans l'enregistrer : l'utilisateur vérifie
/// d'abord. Une rubrique déjà saisie ou vérifiée à la main n'est pas remplacée.
fn apply_reading(st: &mut State, ui: &AppWindow, r: rouage_ocr::engine::Reading) -> Outcome {
    let card = &mut st.registration;
    let (mut read, mut doubtful) = (0, 0);
    for (code, f) in r.fields {
        let typed = card.values.contains_key(code) && !card.confidence.contains_key(code);
        if typed {
            continue;
        }
        card.set(code, &f.value);
        card.confidence.insert(code, f.confidence);
        read += 1;
        if f.confidence < 0.8 {
            doubtful += 1;
        }
    }
    if read == 0 {
        return Err(Notice::new(Msg::OcrNothing, ""));
    }
    st.registration_dirty = true;
    show_sections(st);
    show_view(st, ui);
    Ok(Some(Notice(
        Msg::OcrDone,
        read.to_string(),
        doubtful.to_string(),
    )))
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
    show_sections(st);
    show_view(st, ui);
    Ok(())
}

fn show_sections(st: &State) {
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
                .and_then(|b| files::page_image(&b));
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
