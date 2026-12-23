//! Lecture d'une facture jointe à un entretien : les champs encore vides du formulaire sont
//! remplis, et l'utilisateur vérifie avant d'enregistrer. Un PDF qui contient du texte est lu
//! dès qu'il est joint ; une photo passe par la reconnaissance de texte.

use std::cell::RefCell;

use rouage_core::input::{amount_for_input, format_date};
use rouage_core::{ItemCategory, MaintenanceKind};
use rouage_ocr::invoice::Invoice;
use slint::{ComponentHandle, Model};

use super::registration::Ocr;
use super::{Ctx, Editor, Msg, Notice, Outcome, State, today};
use crate::{AppWindow, ItemRow, ocr};

thread_local! {
    /// Contexte du contrôleur, pour livrer le résultat de la lecture faite en arrière-plan.
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// Ce que l'on fait quand le moteur de reconnaissance n'est pas encore sur l'ordinateur.
#[derive(Clone, Copy, PartialEq)]
enum Engine {
    /// Lecture lancée d'elle-même : on n'insiste pas.
    Skip,
    Ask,
    Download,
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    let c = ctx.clone();
    ui.on_read_invoice(move || c.run(|st, ui| start(st, ui, Engine::Ask)));
    let c = ctx.clone();
    ui.on_download_ocr_and_read_invoice(move || {
        c.run(|st, ui| {
            ui.set_ocr_offer(false);
            start(st, ui, Engine::Download)
        })
    });
}

/// Une facture vient d'être jointe : lue tout de suite si rien n'est à télécharger.
pub(super) fn attached(st: &State, ui: &AppWindow) -> Outcome {
    start(st, ui, Engine::Skip)
}

fn start(st: &State, ui: &AppWindow, engine: Engine) -> Outcome {
    let form = ui.get_maintenance_form();
    if form.invoice_id <= 0 || !form.invoice_readable || ui.get_ocr_state() != Ocr::IDLE {
        return Ok(None);
    }
    let id = form.invoice_id;
    let bytes = st.store.attachment_data(i64::from(id))?;
    let garages: Vec<String> = ui.get_garage_names().iter().map(Into::into).collect();
    ui.set_ocr_state(if engine == Engine::Download {
        Ocr::DOWNLOADING
    } else {
        Ocr::READING
    });
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = if engine == Engine::Download
            && let Err(e) = ocr::download()
        {
            Err(Notice::new(Msg::OcrDownloadFailed, e))
        } else {
            let _ = weak.upgrade_in_event_loop(|ui| ui.set_ocr_state(Ocr::READING));
            ocr::read_invoice(&bytes, &garages, today()).map_err(|e| Notice::new(Msg::OcrFailed, e))
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_ocr_state(Ocr::IDLE);
            if let Some(ctx) = CTX.with(|c| c.borrow().clone()) {
                ctx.run(|st, ui| finish(st, ui, id, engine, result));
            }
        });
    });
    Ok(None)
}

fn finish(
    st: &mut State,
    ui: &AppWindow,
    id: i32,
    engine: Engine,
    result: Result<Option<Invoice>, Notice>,
) -> Outcome {
    // La saisie a été quittée, ou la facture remplacée, pendant la lecture : résultat abandonné.
    if ui.get_editor() != Editor::MAINTENANCE || ui.get_maintenance_form().invoice_id != id {
        return Ok(None);
    }
    let asked = engine != Engine::Skip;
    let invoice = match result {
        Ok(Some(i)) => i,
        Ok(None) if asked => {
            ui.set_ocr_for_invoice(true);
            ui.set_ocr_offer(true);
            return Ok(None);
        }
        Err(e) if asked => return Err(e),
        _ => return Ok(None),
    };
    match fill(st, ui, &invoice) {
        0 if invoice.is_empty() && asked => Err(Notice::new(Msg::InvoiceNothing, "")),
        0 if asked => Ok(Some(Notice::new(Msg::InvoiceNoNews, ""))),
        0 => Ok(None),
        n => Ok(Some(Notice::new(Msg::InvoiceRead, n.to_string()))),
    }
}

/// Remplit les champs encore vides ; renvoie le nombre d'informations reprises.
fn fill(st: &State, ui: &AppWindow, i: &Invoice) -> usize {
    let mut form = ui.get_maintenance_form();
    let is_new = form.id == 0;
    let mut n = 0;
    if let Some(d) = i.date
        && (form.date.trim().is_empty() || (is_new && form.date == format_date(today()).as_str()))
    {
        form.date = format_date(d).into();
        n += 1;
    }
    if let Some(km) = i.km
        && form.km.trim().is_empty()
    {
        form.km = km.to_string().into();
        n += 1;
    }
    // Travaux terminés : le montant déjà là n'était que le devis.
    if let Some(t) = i.total
        && (form.total.trim().is_empty() || st.finishing_work.is_some())
    {
        form.total = amount_for_input(t).into();
        n += 1;
    }
    if let Some(g) = &i.garage
        && form.garage.trim().is_empty()
    {
        form.garage = g.into();
        n += 1;
    }
    let other = ItemCategory::Other.index() as i32;
    let blank = st
        .items
        .iter()
        .all(|r| r.category == other && r.part.trim().is_empty() && r.price.trim().is_empty());
    if blank && !i.items.is_empty() {
        st.items.set_vec(
            i.items
                .iter()
                .map(|x| ItemRow {
                    category: x.category.index() as i32,
                    part: x.label.as_str().into(),
                    price: x.price.map(amount_for_input).unwrap_or_default().into(),
                })
                .collect::<Vec<_>>(),
        );
        n += i.items.len();
        if let Some(kind) = i.kind()
            && is_new
            && form.kind == MaintenanceKind::Service.index() as i32
        {
            form.kind = kind.index() as i32;
        }
    }
    ui.set_maintenance_form(form);
    n
}
