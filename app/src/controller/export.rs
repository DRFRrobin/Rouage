//! Exports : journal CSV de tous les véhicules (tableur) et carnet PDF du véhicule affiché.

use rouage_core::input::{amount_for_input, format_amount, format_date, format_km};
use rouage_core::stats::{cost_per_km, distance_in_year, year_stats};
use rouage_core::{
    ExpenseCategory, FineStatus, FuelUnit, InspectionResult, MaintenanceKind, Vehicle,
};
use rouage_core::{fuel::format_quantity, tire::format_tread};

use super::{Ctx, Msg, Notice, State, dashboard::category_name, today};
use crate::i18n::{tr, trf};
use crate::pdf::{Align, Column, Report, Table};
use crate::{AppWindow, files};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_export_csv(move || {
        c.run(|st, _| {
            let name = format!("rouage-journal-{}.csv", today());
            let Some(dest) = files::pick_export_path(&name) else {
                return Ok(None);
            };
            let csv = journal_csv(st)?;
            std::fs::write(&dest, csv).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
            Ok(Some(Notice::new(Msg::Exported, dest.display().to_string())))
        })
    });

    let c = ctx.clone();
    ui.on_export_pdf(move || {
        c.run(|st, _| {
            if st.selected <= 0 {
                return Ok(None);
            }
            let v = st.store.get_vehicle(st.selected)?;
            let name = format!("{} - {}.pdf", tr("Carnet"), safe_file_name(&v.name));
            let Some(dest) = files::pick_export_path(&name) else {
                return Ok(None);
            };
            let report = vehicle_report(st, &v)?;
            let bytes = crate::pdf::render(&report).map_err(|e| Notice::new(Msg::Error, e))?;
            std::fs::write(&dest, bytes).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
            Ok(Some(Notice::new(Msg::Exported, dest.display().to_string())))
        })
    });
}

pub(super) fn safe_file_name(s: &str) -> String {
    s.chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect()
}

pub(super) fn kind_name(k: MaintenanceKind) -> String {
    tr(match k {
        MaintenanceKind::Service => "Révision",
        MaintenanceKind::Repair => "Réparation",
        MaintenanceKind::Tires => "Pneus",
        MaintenanceKind::Bodywork => "Carrosserie",
        MaintenanceKind::Other => "Autre",
    })
}

fn result_name(r: InspectionResult) -> String {
    tr(match r {
        InspectionResult::Pass => "Favorable",
        InspectionResult::Recheck => "Défavorable : contre-visite",
        InspectionResult::Fail => "Défavorable : défaillance critique",
    })
}

pub(super) fn expense_name(c: ExpenseCategory) -> String {
    tr(match c {
        ExpenseCategory::Toll => "Péage",
        ExpenseCategory::Parking => "Stationnement",
        ExpenseCategory::Wash => "Lavage",
        ExpenseCategory::Tax => "Taxe",
        ExpenseCategory::Accessories => "Accessoires",
        ExpenseCategory::Other => "Autre",
    })
}

fn fine_status(s: FineStatus) -> String {
    tr(match s {
        FineStatus::ToPay => "À payer",
        FineStatus::Paid => "Payée",
        FineStatus::Contested => "Contestée",
    })
}

fn provider(st: &State, id: Option<i64>) -> String {
    id.and_then(|id| st.store.provider_name(id).ok())
        .unwrap_or_default()
}

/// Résumé des lignes d'un entretien : « Vidange, Filtre à huile (Huile 5W30) ».
pub(super) fn items_text(m: &rouage_core::Maintenance) -> String {
    m.items
        .iter()
        .map(|i| {
            let cat = category_name(i.category.index() as i32);
            match &i.part {
                Some(p) if !p.is_empty() => format!("{cat} ({p})"),
                _ => cat,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------------------------------------
// CSV

/// Une cellule CSV (séparateur « ; » pour les tableurs français).
fn cell(s: &str) -> String {
    if s.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

struct Line {
    vehicle: String,
    date: jiff::civil::Date,
    kind: String,
    km: Option<u32>,
    label: String,
    detail: String,
    amount: Option<i64>,
}

fn journal_csv(st: &State) -> Result<String, Notice> {
    let mut lines: Vec<Line> = Vec::new();
    for v in st.store.list_all_vehicles()? {
        let Some(id) = v.id else { continue };
        let name = v.name.clone();
        let line = |date, kind: String, km, label: String, detail: String, amount| Line {
            vehicle: name.clone(),
            date,
            kind,
            km,
            label,
            detail,
            amount,
        };
        for m in st.store.list_maintenance(id)? {
            let label = items_text(&m);
            lines.push(line(
                m.date,
                format!("{} · {}", tr("Entretien"), kind_name(m.kind)),
                m.km,
                if label.is_empty() {
                    m.notes.clone().unwrap_or_default()
                } else {
                    label
                },
                provider(st, m.provider_id),
                m.effective_total(),
            ));
        }
        for i in st.store.list_inspections(id)? {
            lines.push(line(
                i.date,
                if i.pollution {
                    tr("Contrôle pollution")
                } else {
                    tr("Contrôle technique")
                },
                i.km,
                result_name(i.result),
                provider(st, i.provider_id),
                i.price,
            ));
        }
        for f in st.store.list_fuel(id)? {
            let unit = match f.unit {
                FuelUnit::Litre => "l",
                FuelUnit::Kwh => "kWh",
            };
            lines.push(line(
                f.date,
                tr("Carburant"),
                Some(f.km),
                format!("{} {unit}", format_quantity(f.quantity)),
                f.station.clone().unwrap_or_default(),
                f.price,
            ));
        }
        for p in st.store.list_insurance(id)? {
            lines.push(line(
                p.start_date,
                tr("Assurance"),
                None,
                [
                    provider(st, p.provider_id),
                    p.coverage.clone().unwrap_or_default(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
                p.end_date
                    .map(|d| trf("Jusqu'au {}", &[&format_date(d)]))
                    .unwrap_or_default(),
                p.premium,
            ));
        }
        for f in st.store.list_fines(id)? {
            lines.push(line(
                f.date,
                tr("Amende"),
                None,
                f.reason.clone().unwrap_or_default(),
                [f.place.clone().unwrap_or_default(), fine_status(f.status)]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                f.amount,
            ));
        }
        for e in st.store.list_expenses(id)? {
            lines.push(line(
                e.date,
                expense_name(e.category),
                None,
                e.notes.clone().unwrap_or_default(),
                String::new(),
                Some(e.amount),
            ));
        }
    }
    lines.sort_by(|a, b| (&a.vehicle, a.date).cmp(&(&b.vehicle, b.date)));

    // BOM : Excel reconnaît l'UTF-8 et garde les accents.
    let mut out = String::from("\u{FEFF}");
    let header = [
        tr("Véhicule"),
        tr("Date"),
        tr("Type"),
        tr("Kilométrage"),
        tr("Libellé"),
        tr("Détail"),
        tr("Montant (€)"),
    ];
    out.push_str(&header.iter().map(|h| cell(h)).collect::<Vec<_>>().join(";"));
    out += "\r\n";
    for l in lines {
        let row = [
            l.vehicle,
            format_date(l.date),
            l.kind,
            l.km.map(|k| k.to_string()).unwrap_or_default(),
            l.label,
            l.detail,
            l.amount.map(amount_for_input).unwrap_or_default(),
        ];
        out.push_str(&row.iter().map(|c| cell(c)).collect::<Vec<_>>().join(";"));
        out += "\r\n";
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// PDF

fn col(title: &str, width: f32, align: Align) -> Column {
    Column {
        title: tr(title),
        width,
        align,
    }
}

pub(super) fn vehicle_report(st: &State, v: &Vehicle) -> Result<Report, Notice> {
    let id = v.id.unwrap_or_default();
    let unit = super::unit_label(st);
    let km_text = |k: u32| format!("{} {unit}", format_km(k));
    let current = st.store.current_km(id)?;

    let mut facts = Vec::new();
    let mut fact = |label: &str, value: String| {
        if !value.is_empty() {
            facts.push((tr(label), value));
        }
    };
    fact("Immatriculation", v.plate.clone().unwrap_or_default());
    fact(
        "Marque et modèle",
        [v.make.clone(), v.model.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" "),
    );
    fact("Numéro VIN", v.vin.clone().unwrap_or_default());
    fact(
        "1re mise en circulation",
        v.first_registration.map(format_date).unwrap_or_default(),
    );
    fact(
        "Kilométrage actuel",
        current.map(km_text).unwrap_or_default(),
    );
    fact(
        "Acheté le",
        match (v.purchase_date, v.purchase_km) {
            (Some(d), Some(k)) => trf("{} à {}", &[&format_date(d), &km_text(k)]),
            (Some(d), None) => format_date(d),
            _ => String::new(),
        },
    );

    // Entretiens, du plus ancien au plus récent : l'ordre d'un carnet.
    let mut maint = st.store.list_maintenance(id)?;
    maint.sort_by_key(|m| m.date);
    let mut maint_total = 0;
    let maint_rows: Vec<Vec<String>> = maint
        .iter()
        .map(|m| {
            maint_total += m.effective_total().unwrap_or(0);
            let items = items_text(m);
            vec![
                format_date(m.date),
                m.km.map(km_text).unwrap_or_default(),
                if items.is_empty() {
                    kind_name(m.kind)
                } else {
                    format!("{} · {items}", kind_name(m.kind))
                },
                provider(st, m.provider_id),
                m.effective_total().map(format_amount).unwrap_or_default(),
            ]
        })
        .collect();

    let mut insp = st.store.list_inspections(id)?;
    insp.sort_by_key(|i| i.date);
    let insp_rows: Vec<Vec<String>> = insp
        .iter()
        .map(|i| {
            vec![
                format_date(i.date),
                i.km.map(km_text).unwrap_or_default(),
                if i.pollution {
                    format!("{} · {}", tr("Contrôle pollution"), result_name(i.result))
                } else {
                    result_name(i.result)
                },
                provider(st, i.provider_id),
                i.next_due.map(format_date).unwrap_or_default(),
            ]
        })
        .collect();

    let tire_rows: Vec<Vec<String>> = st
        .store
        .list_tire_sets(id)?
        .iter()
        .map(|t| {
            vec![
                format_date(t.mounted_date),
                t.removed_date
                    .map(format_date)
                    .unwrap_or_else(|| tr("Montés")),
                [t.brand.clone(), t.model.clone(), t.dimension.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                t.distance(current).map(km_text).unwrap_or_default(),
                t.tread_mm.map(format_tread).unwrap_or_default(),
            ]
        })
        .collect();

    // Dépenses par année, avec le coût au km quand le compteur le permet.
    let spends = rouage_core::stats::until(st.store.spends(id)?, today());
    let readings = st.store.list_odometer_readings(id)?;
    let cost_rows: Vec<Vec<String>> = rouage_core::stats::years(&spends)
        .into_iter()
        .map(|y| {
            let s = year_stats(&spends, y);
            let d = distance_in_year(&readings, y);
            vec![
                y.to_string(),
                format_amount(s.by_category[0] + s.by_category[1]),
                format_amount(s.by_category[2]),
                format_amount(s.by_category[3]),
                format_amount(s.by_category[4] + s.by_category[5]),
                format_amount(s.total),
                d.and_then(|d| cost_per_km(s.total, d))
                    .map(format_amount)
                    .unwrap_or_default(),
            ]
        })
        .collect();

    Ok(Report {
        title: v.name.clone(),
        subtitle: trf(
            "Carnet du véhicule, édité le {} avec Rouage",
            &[&format_date(today())],
        ),
        facts,
        tables: vec![
            Table {
                title: tr("Entretiens"),
                columns: vec![
                    col("Date", 1.45, Align::Left),
                    col("Compteur", 1.2, Align::Right),
                    col("Intervention", 4.0, Align::Left),
                    col("Garage", 2.0, Align::Left),
                    col("Montant", 1.3, Align::Right),
                ],
                footer: if maint_rows.is_empty() {
                    Vec::new()
                } else {
                    vec![
                        tr("Total"),
                        String::new(),
                        trf("Entretiens : {}", &[&maint_rows.len().to_string()]),
                        String::new(),
                        format_amount(maint_total),
                    ]
                },
                rows: maint_rows,
                empty: tr("Aucun entretien enregistré"),
            },
            Table {
                title: tr("Contrôles techniques"),
                columns: vec![
                    col("Date", 1.45, Align::Left),
                    col("Compteur", 1.2, Align::Right),
                    col("Résultat", 3.0, Align::Left),
                    col("Centre", 2.6, Align::Left),
                    col("Prochain", 1.5, Align::Left),
                ],
                rows: insp_rows,
                footer: Vec::new(),
                empty: tr("Aucun contrôle enregistré"),
            },
            Table {
                title: tr("Pneus"),
                columns: vec![
                    col("Montés le", 1.2, Align::Left),
                    col("Démontés le", 1.3, Align::Left),
                    col("Pneus", 4.0, Align::Left),
                    col("Parcourus", 1.4, Align::Right),
                    col("Usure", 1.0, Align::Right),
                ],
                rows: tire_rows,
                footer: Vec::new(),
                empty: tr("Aucun jeu de pneus"),
            },
            Table {
                title: tr("Dépenses par année"),
                columns: vec![
                    col("Année", 0.8, Align::Left),
                    col("Entretien et CT", 1.5, Align::Right),
                    col("Carburant", 1.3, Align::Right),
                    col("Assurance", 1.3, Align::Right),
                    col("Amendes et frais", 1.5, Align::Right),
                    col("Total", 1.3, Align::Right),
                    col("Au km", 1.0, Align::Right),
                ],
                rows: cost_rows,
                footer: Vec::new(),
                empty: tr("Pas encore de dépenses"),
            },
        ],
        footer: trf("{} · Rouage", &[&v.name]),
        page_label: tr("Page {} sur {}"),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::cell;

    #[test]
    fn csv_cells_are_quoted_when_needed() {
        assert_eq!(cell("Garage du Centre"), "Garage du Centre");
        assert_eq!(cell("A6; sortie 21"), "\"A6; sortie 21\"");
        assert_eq!(cell("dit \"rapide\""), "\"dit \"\"rapide\"\"\"");
    }
}
