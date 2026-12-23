//! Recherche générale (Ctrl+F) : véhicules, entretiens, frais, documents, contacts… Tous les mots
//! saisis doivent être trouvés, sans tenir compte des majuscules ni des accents.

use rouage_core::fold;
use rouage_core::input::{format_amount, format_date};
use rouage_core::record::{Record, RecordKind};
use slint::ComponentHandle;

use super::{Ctx, Notice, State, records, show};
use crate::i18n::tr;
use crate::{AppWindow, SearchRow, Tab};

const MAX_ROWS: usize = 60;

/// Écran qui montre un résultat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Recap,
    Maintenance,
    Tires,
    Work,
    Inspections,
    Fuel,
    Fines,
    Expenses,
    Insurance,
    Documents,
    Fleet(i32),
    Photos,
    AddressBook,
    Drivers,
    Parts,
}

/// Un élément du fichier : texte comparé, ligne affichée et écran à ouvrir.
pub(super) struct Hit {
    text: String,
    row: SearchRow,
    vehicle: i64,
    place: Place,
}

/// Tout ce qui peut être trouvé, relevé à la première lettre tapée : la suite de la saisie ne
/// relit pas le fichier.
#[derive(Default)]
pub(super) struct Index(Vec<Hit>);

impl Index {
    fn add(
        &mut self,
        (vehicle, name): (i64, &str),
        place: Place,
        kind: String,
        date: String,
        title: String,
        detail: String,
    ) {
        let context = [name, &date, &detail]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        self.0.push(Hit {
            text: fold(&format!("{name} {kind} {date} {title} {detail}")),
            row: SearchRow {
                kind: kind.into(),
                title: if title.is_empty() { name } else { &title }.into(),
                detail: context.into(),
            },
            vehicle,
            place,
        });
    }

    /// Rangs des éléments qui contiennent tous les mots.
    fn find(&self, query: &str) -> Vec<usize> {
        let query = fold(query);
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        (0..self.0.len())
            .filter(|&i| words.iter().all(|w| self.0[i].text.contains(w)))
            .take(MAX_ROWS)
            .collect()
    }
}

fn join(parts: &[Option<&str>]) -> String {
    parts
        .iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

fn record_place(kind: RecordKind) -> Place {
    match kind {
        RecordKind::Work => Place::Work,
        RecordKind::Document => Place::Documents,
        RecordKind::Trip => Place::Fleet(0),
        RecordKind::Handover => Place::Fleet(1),
        RecordKind::Claim => Place::Fleet(2),
        RecordKind::Driver => Place::Drivers,
        RecordKind::Part => Place::Parts,
    }
}

/// Tous les textes d'une fiche, pour la recherche.
fn record_text(r: &Record) -> (String, String) {
    let title = ["title", "name", "purpose", "place"]
        .iter()
        .map(|k| r.text(k))
        .find(|t| !t.is_empty())
        .unwrap_or_default()
        .to_string();
    let detail = [
        "driver",
        "departure",
        "arrival",
        "garage",
        "brand",
        "reference",
        "third_party",
        "location",
        "fits",
        "phone",
        "email",
        "notes",
    ]
    .iter()
    .map(|k| r.text(k))
    .filter(|t| !t.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    (title, detail)
}

fn index(st: &State) -> Result<Index, Notice> {
    let mut out = Index::default();
    let fleet = super::is_fleet(st);
    let vehicles = st.store.list_all_vehicles()?;
    for v in &vehicles {
        out.add(
            (v.id.unwrap_or_default(), &v.name),
            Place::Recap,
            tr("Véhicule"),
            String::new(),
            String::new(),
            join(&[
                v.make.as_deref(),
                v.model.as_deref(),
                v.plate.as_deref(),
                v.vin.as_deref(),
            ]),
        );
    }
    for v in &vehicles {
        let id = v.id.unwrap_or_default();
        let owner = (id, v.name.as_str());
        let provider = |p: Option<i64>| p.and_then(|p| st.store.provider_name(p).ok());
        for m in st.store.list_maintenance(id)? {
            let items = super::export::items_text(&m);
            out.add(
                owner,
                Place::Maintenance,
                tr("Entretien"),
                format_date(m.date),
                if items.is_empty() {
                    super::export::kind_name(m.kind)
                } else {
                    items
                },
                join(&[
                    provider(m.provider_id).as_deref(),
                    m.notes.as_deref(),
                    m.effective_total().map(format_amount).as_deref(),
                ]),
            );
        }
        for i in st.store.list_inspections(id)? {
            out.add(
                owner,
                Place::Inspections,
                tr("Contrôle technique"),
                format_date(i.date),
                provider(i.provider_id).unwrap_or_default(),
                i.defects.clone().unwrap_or_default(),
            );
        }
        for f in st.store.list_fuel(id)? {
            if let Some(station) = &f.station {
                out.add(
                    owner,
                    Place::Fuel,
                    tr("Carburant"),
                    format_date(f.date),
                    station.clone(),
                    f.price.map(format_amount).unwrap_or_default(),
                );
            }
        }
        for f in st.store.list_fines(id)? {
            out.add(
                owner,
                Place::Fines,
                tr("Amende"),
                format_date(f.date),
                f.reason.clone().unwrap_or_default(),
                join(&[f.place.as_deref(), f.driver.as_deref()]),
            );
        }
        for e in st.store.list_expenses(id)? {
            out.add(
                owner,
                Place::Expenses,
                super::export::expense_name(e.category),
                format_date(e.date),
                e.notes.clone().unwrap_or_default(),
                format_amount(e.amount),
            );
        }
        for p in st.store.list_insurance(id)? {
            out.add(
                owner,
                Place::Insurance,
                tr("Assurance"),
                format_date(p.start_date),
                provider(p.provider_id).unwrap_or_default(),
                join(&[p.contract_no.as_deref(), p.coverage.as_deref()]),
            );
        }
        for t in st.store.list_tire_sets(id)? {
            out.add(
                owner,
                Place::Tires,
                tr("Pneus"),
                format_date(t.mounted_date),
                join(&[t.brand.as_deref(), t.model.as_deref()]),
                t.dimension.clone().unwrap_or_default(),
            );
        }
        for p in st.store.list_vehicle_photos(id)? {
            if let Some(c) = p.caption.filter(|c| !c.is_empty()) {
                out.add(
                    owner,
                    Place::Photos,
                    tr("Photo"),
                    String::new(),
                    c,
                    String::new(),
                );
            }
        }
    }
    for kind in RecordKind::ALL {
        let place = record_place(kind);
        // Au niveau « Particulier », ces écrans n'existent pas.
        if !fleet && !matches!(place, Place::Work | Place::Documents) {
            continue;
        }
        for r in st.store.list_records(kind, None)? {
            let owner = vehicles
                .iter()
                .find(|v| v.id == r.vehicle_id)
                .map_or((0, ""), |v| (v.id.unwrap_or_default(), v.name.as_str()));
            let (title, detail) = record_text(&r);
            out.add(
                owner,
                place,
                records::titles(kind).1,
                r.date("date").map(format_date).unwrap_or_default(),
                title,
                detail,
            );
        }
    }
    for p in st.store.list_providers(None)? {
        out.add(
            (0, ""),
            Place::AddressBook,
            tr("Contact"),
            String::new(),
            p.name.clone(),
            join(&[
                p.phone.as_deref(),
                p.email.as_deref(),
                p.address.as_deref(),
                p.notes.as_deref(),
            ]),
        );
    }
    Ok(out)
}

/// Affiche l'écran d'un résultat.
pub(super) fn go(st: &mut State, ui: &AppWindow, hit: &Hit) -> Result<(), Notice> {
    let section = match hit.place {
        Place::AddressBook => 1,
        Place::Drivers => 4,
        Place::Parts => 5,
        _ => 0,
    };
    if section > 0 {
        ui.set_editor(super::Editor::NONE);
        ui.set_section(section);
        return Ok(());
    }
    if hit.vehicle != st.selected || ui.get_editor() != super::Editor::NONE {
        show(st, ui, hit.vehicle)?;
    }
    ui.set_section(0);
    let tab = ui.global::<Tab>();
    ui.set_page(match hit.place {
        Place::Maintenance | Place::Tires | Place::Work => tab.get_maintenance(),
        Place::Inspections => tab.get_inspections(),
        Place::Fuel => tab.get_fuel(),
        Place::Fines | Place::Expenses => tab.get_costs(),
        Place::Insurance | Place::Documents => tab.get_registration(),
        Place::Fleet(_) => tab.get_fleet(),
        Place::Photos => tab.get_photos(),
        _ => tab.get_recap(),
    });
    match hit.place {
        Place::Maintenance => ui.set_maintenance_view(0),
        Place::Tires => ui.set_maintenance_view(1),
        Place::Work => ui.set_maintenance_view(2),
        Place::Fines => ui.set_costs_view(0),
        Place::Expenses => ui.set_costs_view(1),
        Place::Insurance => ui.set_papers_view(1),
        Place::Documents => ui.set_papers_view(2),
        Place::Fleet(view) => ui.set_fleet_view(view),
        _ => {}
    }
    Ok(())
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_search_all(move |query| {
        c.run(|st, _| {
            if query.is_empty() {
                // Ouverture de la recherche, ou texte effacé : le relevé sera refait.
                st.search_index = Index::default();
            } else if st.search_index.0.is_empty() {
                st.search_index = index(st)?;
            }
            st.search_hits = st.search_index.find(&query);
            let rows: Vec<SearchRow> = st
                .search_hits
                .iter()
                .map(|&i| st.search_index.0[i].row.clone())
                .collect();
            st.search_rows.set_vec(rows);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_open_search_result(move |i| {
        c.run(|st, ui| {
            let index = std::mem::take(&mut st.search_index);
            let hits = std::mem::take(&mut st.search_hits);
            st.search_rows.set_vec(Vec::new());
            let hit = usize::try_from(i)
                .ok()
                .and_then(|i| hits.get(i))
                .and_then(|&i| index.0.get(i));
            if let Some(hit) = hit {
                go(st, ui, hit)?;
            }
            Ok(None)
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_case_are_ignored() {
        assert_eq!(fold("Révision À L'ŒIL"), "revision a l'oeil");
        assert_eq!(fold("1\u{a0}234,00\u{a0}€"), "1 234,00 €");
    }

    #[test]
    fn every_word_must_match() {
        let mut index = Index::default();
        for (name, title) in [
            ("Clio de Julie", "Vidange"),
            ("Golf", "Vidange"),
            ("Clio de Julie", "Pneus"),
        ] {
            index.add(
                (1, name),
                Place::Maintenance,
                "Entretien".into(),
                String::new(),
                title.into(),
                String::new(),
            );
        }
        assert_eq!(index.find("VIDANGE clio"), [0]);
        assert_eq!(index.find("vidange"), [0, 1]);
        assert!(index.find("  ").is_empty());
    }
}
