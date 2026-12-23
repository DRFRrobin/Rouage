//! Dossier de vente : un PDF à remettre à l'acheteur, avec les photos, l'historique et les
//! factures jointes.

use rouage_core::Vehicle;
use rouage_core::input::{format_amount, format_date};

use super::{Ctx, Msg, Notice, Outcome, State, amount_field, export, today};
use crate::i18n::{tr, trf};
use crate::pdf::{self, Annex, AnnexData};
use crate::{AppWindow, files};

/// Photos reprises, dans l'ordre de la galerie.
const MAX_PHOTOS: usize = 12;
/// Plus grand côté d'une photo et d'une facture scannée, en pixels.
const PHOTO_SIDE: u32 = 1_100;
const SCAN_SIDE: u32 = 2_000;

struct Options {
    price: Option<i64>,
    photos: bool,
    invoices: bool,
    amounts: bool,
}

/// Pièce jointe mise en annexe ; `None` si son format ne peut pas entrer dans le PDF.
fn annex(st: &State, id: i64, title: String) -> Option<Annex> {
    let info = st.store.attachment_info(id).ok()?;
    let data = st.store.attachment_data(id).ok()?;
    let data = if info.mime_type == "application/pdf" {
        AnnexData::Pdf(pdf::open_pdf(data)?)
    } else {
        AnnexData::Image(files::jpeg_for_print(&data, SCAN_SIDE)?)
    };
    Some(Annex { title, data })
}

fn build(st: &State, v: &Vehicle, o: &Options) -> Result<(Vec<u8>, usize), Notice> {
    let id = v.id.unwrap_or_default();
    let mut report = export::vehicle_report(st, v)?;
    report.subtitle = trf(
        "Dossier de vente, édité le {} avec Rouage",
        &[&format_date(today())],
    );
    if let Some(p) = o.price {
        report
            .facts
            .insert(0, (tr("Prix demandé"), format_amount(p)));
    }
    // L'acheteur n'a pas besoin des dépenses courantes, ni du prix payé à l'achat.
    report.tables.truncate(3);
    if !o.amounts
        && let Some(t) = report.tables.first_mut()
    {
        t.columns.pop();
        t.footer.clear();
        for row in &mut t.rows {
            row.pop();
        }
    }
    if o.photos {
        let main = v.main_photo_id;
        let mut photos = st.store.list_vehicle_photos(id)?;
        // La photo principale en couverture.
        photos.sort_by_key(|p| Some(p.attachment_id) != main);
        let mut images = photos.iter().take(MAX_PHOTOS).filter_map(|p| {
            let data = st.store.attachment_data(p.attachment_id).ok()?;
            Some((
                files::jpeg_for_print(&data, PHOTO_SIDE)?,
                p.caption.clone().unwrap_or_default(),
            ))
        });
        report.cover = images.next().map(|(i, _)| i);
        report.photos = images.collect();
        report.photos_title = tr("Photos");
    }
    let mut missing = 0;
    if o.invoices {
        let mut wanted = Vec::new();
        for m in st.store.list_maintenance(id)? {
            if let Some(a) = m.invoice_id {
                wanted.push((m.date, a, tr("Facture")));
            }
        }
        for i in st.store.list_inspections(id)? {
            if let Some(a) = i.report_id {
                wanted.push((i.date, a, tr("Contrôle technique")));
            }
        }
        wanted.sort_by_key(|w| std::cmp::Reverse(w.0));
        for (date, a, kind) in wanted {
            match annex(st, a, format!("{kind} · {}", format_date(date))) {
                Some(a) => report.annexes.push(a),
                None => missing += 1,
            }
        }
    }
    let bytes = pdf::render(&report).map_err(|e| Notice::new(Msg::Error, e))?;
    Ok((bytes, missing))
}

fn export_sale(st: &State, o: &Options) -> Outcome {
    if st.selected <= 0 {
        return Ok(None);
    }
    let v = st.store.get_vehicle(st.selected)?;
    let name = format!(
        "{} - {}.pdf",
        tr("Dossier de vente"),
        export::safe_file_name(&v.name)
    );
    let Some(dest) = files::pick_export_path(&name) else {
        return Ok(None);
    };
    let (bytes, missing) = build(st, &v, o)?;
    std::fs::write(&dest, bytes).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
    let dest = dest.display().to_string();
    Ok(Some(if missing > 0 {
        Notice(Msg::SaleFilePartial, dest, missing.to_string())
    } else {
        Notice::new(Msg::Exported, dest)
    }))
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_export_sale(move |price, photos, invoices, amounts| {
        c.run(|st, ui| {
            let price = amount_field(&price)?;
            ui.set_show_sale(false);
            export_sale(
                st,
                &Options {
                    price,
                    photos,
                    invoices,
                    amounts,
                },
            )
        })
    });
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{Maintenance, MaintenanceKind, VehicleKind};
    use rouage_storage::{NewAttachment, Store};

    use super::*;
    use crate::settings::Settings;

    fn attach(store: &Store, name: &str, mime: &str, data: &[u8]) -> i64 {
        let a = NewAttachment {
            file_name: name,
            mime_type: mime,
            data,
            thumbnail: None,
        };
        store.add_attachment(&a).unwrap()
    }

    #[test]
    fn photos_and_invoices_are_in_the_file() {
        let store = Store::open_in_memory().unwrap();
        let v = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(400, 300)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        for _ in 0..3 {
            let a = attach(&store, "p.png", "image/png", &png);
            store.add_vehicle_photo(v, a, Some("Avant")).unwrap();
        }
        let st = State::new(store, "t.rge".into(), Settings::default(), false);
        let clio = st.store.get_vehicle(v).unwrap();
        // Un vrai PDF comme facture : le dossier lui-même, sans annexe.
        let plain = Options {
            price: Some(500_000),
            photos: false,
            invoices: false,
            amounts: false,
        };
        let Ok((inner, 0)) = build(&st, &clio, &plain) else {
            panic!("PDF refusé")
        };
        for (day, name, mime, data) in [
            (1, "f.pdf", "application/pdf", inner.as_slice()),
            (2, "f.png", "image/png", &png),
            (3, "abime.pdf", "application/pdf", b"%PDF-rien".as_slice()),
        ] {
            let mut m = Maintenance::new(v, date(2026, 5, day), MaintenanceKind::Service);
            m.invoice_id = Some(attach(&st.store, name, mime, data));
            st.store.insert_maintenance(&m).unwrap();
        }
        let full = Options {
            photos: true,
            invoices: true,
            amounts: true,
            price: None,
        };
        let Ok((bytes, missing)) = build(&st, &clio, &full) else {
            panic!("PDF refusé")
        };
        assert_eq!(missing, 1);
        if let Ok(path) = std::env::var("ROUAGE_PDF_OUT") {
            std::fs::write(path, &bytes).unwrap();
        }
        // Carnet, photos, facture PDF, facture en image.
        let doc = pdf::open_pdf(bytes).unwrap();
        assert_eq!(doc.pages().len(), 4);
    }
}
