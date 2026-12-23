//! Glisser-déposer de fichiers depuis l'explorateur sur la fenêtre de Rouage.
//!
//! Slint ne transmet pas encore les fichiers déposés depuis le système : on les lit directement dans
//! les événements winit. Chaque fichier arrive dans un événement séparé ; ils sont regroupés puis
//! traités ensemble juste après le dernier.
//!
//! Destination selon l'écran affiché :
//! - un fichier Rouage (`.rge`, `.rouage`) est ouvert ;
//! - un tableau `.csv` ouvre l'import d'historique ;
//! - pendant la saisie d'un entretien, le document devient sa facture ;
//! - sur l'onglet Carte grise, le document devient le scan de la carte ;
//! - sur la page d'un véhicule, les images vont dans ses photos, un PDF ouvre un nouvel entretien
//!   avec ce PDF pour facture.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};

use super::{
    Ctx, Editor, Msg, Notice, Outcome, State, add_photo_files, attach_invoice_file, open_path,
    start_new_maintenance,
};
use super::{import, inspections, registration};
use crate::files;
use crate::settings::{EXTENSION, OLD_EXTENSION};
use crate::{AppWindow, Tab};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let pending: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let weak = ui.as_weak();
    let ctx = ctx.clone();
    ui.window().on_winit_window_event(move |_, event| {
        match event {
            WindowEvent::HoveredFile(_) => {
                if let Some(ui) = weak.upgrade() {
                    ui.set_drop_hover(true);
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(ui) = weak.upgrade() {
                    ui.set_drop_hover(false);
                }
            }
            WindowEvent::DroppedFile(path) => {
                let first = {
                    let mut p = pending.borrow_mut();
                    p.push(path.clone());
                    p.len() == 1
                };
                if first {
                    let pending = pending.clone();
                    let ctx = ctx.clone();
                    slint::Timer::single_shot(Duration::from_millis(80), move || {
                        let paths = std::mem::take(&mut *pending.borrow_mut());
                        if let Some(ui) = ctx.ui.upgrade() {
                            ui.set_drop_hover(false);
                        }
                        ctx.run(|st, ui| dropped(st, ui, &paths));
                    });
                }
            }
            _ => return EventResult::Propagate,
        }
        EventResult::PreventDefault
    });
}

/// Ce que Rouage fait d'un fichier déposé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    RouageFile,
    Image,
    Document,
    /// Historique d'une autre application.
    Table,
    Other,
}

fn kind_of(path: &std::path::Path) -> Kind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == EXTENSION || ext == OLD_EXTENSION {
        return Kind::RouageFile;
    }
    if ext == "csv" {
        return Kind::Table;
    }
    match files::mime_for(path) {
        m if files::is_image_mime(m) => Kind::Image,
        "application/pdf" => Kind::Document,
        _ => Kind::Other,
    }
}

fn dropped(st: &mut State, ui: &AppWindow, paths: &[PathBuf]) -> Outcome {
    let paths: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
    let Some(first) = paths.first() else {
        return Ok(None);
    };
    if let Some(rge) = paths.iter().find(|p| kind_of(p) == Kind::RouageFile) {
        return open_path(st, ui, rge);
    }
    if kind_of(first) == Kind::Table && ui.get_editor() == Editor::NONE {
        return import::open(st, ui, first);
    }
    if st.selected <= 0 || ui.get_section() != 0 {
        return Err(Notice::new(Msg::DropNeedsVehicle, ""));
    }
    if ui.get_editor() == Editor::INSPECTION {
        if matches!(kind_of(first), Kind::Other | Kind::Table) {
            return Err(Notice::new(Msg::DropUnsupported, files::file_name(first)));
        }
        inspections::attach_report_file(st, ui, first)?;
        return Ok(Some(Notice::new(
            Msg::InvoiceAttached,
            files::file_name(first),
        )));
    }
    if ui.get_editor() == Editor::MAINTENANCE {
        if matches!(kind_of(first), Kind::Other | Kind::Table) {
            return Err(Notice::new(Msg::DropUnsupported, files::file_name(first)));
        }
        attach_invoice_file(st, ui, first)?;
        return Ok(Some(Notice::new(
            Msg::InvoiceAttached,
            files::file_name(first),
        )));
    }
    if ui.get_page() == ui.global::<Tab>().get_registration() {
        if matches!(kind_of(first), Kind::Other | Kind::Table) {
            return Err(Notice::new(Msg::DropUnsupported, files::file_name(first)));
        }
        registration::attach_scan_file(st, ui, first)?;
        return Ok(Some(Notice::new(
            Msg::ScanAttached,
            files::file_name(first),
        )));
    }
    let images: Vec<PathBuf> = paths
        .iter()
        .filter(|p| kind_of(p) == Kind::Image)
        .cloned()
        .collect();
    if !images.is_empty() {
        ui.invoke_show_page(ui.global::<Tab>().get_photos());
        return add_photo_files(st, ui, &images);
    }
    if kind_of(first) == Kind::Document {
        ui.invoke_show_page(ui.global::<Tab>().get_maintenance());
        start_new_maintenance(st, ui);
        attach_invoice_file(st, ui, first)?;
        return Ok(Some(Notice::new(
            Msg::InvoiceAttached,
            files::file_name(first),
        )));
    }
    Err(Notice::new(Msg::DropUnsupported, files::file_name(first)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn kinds() {
        assert_eq!(kind_of(Path::new("a/garage.RGE")), Kind::RouageFile);
        assert_eq!(kind_of(Path::new("vieux.rouage")), Kind::RouageFile);
        assert_eq!(kind_of(Path::new("photo.JPG")), Kind::Image);
        assert_eq!(kind_of(Path::new("facture.pdf")), Kind::Document);
        assert_eq!(kind_of(Path::new("Fuelio.CSV")), Kind::Table);
        assert_eq!(kind_of(Path::new("notes.txt")), Kind::Other);
    }
}
