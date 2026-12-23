//! Onglet Récap d'un véhicule (tableau de bord de la voiture) et graphique du compteur, partagé
//! avec la page Statistiques.

use jiff::civil::Date;
use rouage_core::fuel::{format_consumption, summarize};
use rouage_core::input::{format_amount, format_date, format_km};
use rouage_core::ownership::Ownership;
use rouage_core::stats::{
    CostCategory, Spend, TimeTick, change_percent, cost_per_100km, cost_per_km, distance_in_year,
    km_per_year, km_scale, km_series, largest, months_between, time_ticks, totals_by_category,
    until, year_stats, year_totals,
};
use rouage_core::{Cents, FuelEntry, Km};
use slint::{ModelRc, VecModel};

use super::fuel::unit_symbol;
use super::{Ctx, Notice, State, today, unit_label};
use crate::i18n::{tr, trf};
use crate::{AppWindow, ChartPoint, ChartTick, KmChart, RecapView, StatBar, YearRow};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_show_recap(move || {
        c.run(|st, ui| {
            refresh(st, ui)?;
            Ok(None)
        })
    });
}

/// Nom d'un poste de dépense (mêmes textes que `Labels.cost-categories` côté Slint).
pub(super) fn category_name(c: CostCategory) -> String {
    tr(match c {
        CostCategory::Maintenance => "Entretien",
        CostCategory::Inspection => "Contrôle technique",
        CostCategory::Fuel => "Carburant",
        CostCategory::Insurance => "Assurance",
        CostCategory::Fines => "Amendes",
        CostCategory::Other => "Autres frais",
    })
}

/// « 8 450 km ».
pub(super) fn km_text(km: f64, unit: &str) -> String {
    format!(
        "{} {unit}",
        format_km(km.round().clamp(0.0, f64::from(Km::MAX)) as Km)
    )
}

/// « +12 % », « -5 % ».
pub(super) fn percent_change(p: i64) -> String {
    format!("{p:+} %")
}

pub(super) fn ratio(v: i64, top: i64) -> f32 {
    if top <= 0 {
        0.0
    } else {
        (v as f64 / top as f64).clamp(0.0, 1.0) as f32
    }
}

pub(super) fn share(v: i64, total: i64) -> String {
    if total <= 0 {
        return String::new();
    }
    format!("{} %", (v as f64 * 100.0 / total as f64).round() as i64)
}

/// Répartition par poste, du plus gros au plus petit, sans les postes vides.
pub(super) fn category_bars(by_category: &[Cents; 6]) -> Vec<StatBar> {
    let total: Cents = by_category.iter().sum();
    let max = by_category.iter().copied().max().unwrap_or(0);
    let mut bars: Vec<StatBar> = CostCategory::ALL
        .iter()
        .map(|c| {
            let v = by_category[c.index()];
            StatBar {
                index: c.index() as i32,
                value: format_amount(v).into(),
                ratio: ratio(v, max),
                share: share(v, total).into(),
            }
        })
        .filter(|b| b.ratio > 0.0)
        .collect();
    bars.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
    bars
}

/// « Entretien · 12/03/2026 », pour la plus grosse dépense.
pub(super) fn largest_detail(s: &Spend) -> String {
    format!("{} · {}", category_name(s.category), format_date(s.date))
}

/// Consommation moyenne et coût du carburant aux 100 km, dans l'unité du dernier plein
/// (litres ou kWh), comme l'onglet Carburant.
pub(super) fn fuel_figures(list: &[FuelEntry], dist: &str) -> (String, String) {
    let Some(unit) = list.first().map(|f| f.unit) else {
        return (String::new(), String::new());
    };
    let group: Vec<FuelEntry> = list.iter().filter(|f| f.unit == unit).cloned().collect();
    let s = summarize(&group);
    let sym = unit_symbol(unit);
    (
        s.average
            .map(|a| format!("{} {sym}/100 {dist}", format_consumption(a)))
            .unwrap_or_default(),
        s.cost_per_100km
            .map(|c| format!("{}/100 {dist}", format_amount(c.round() as i64)))
            .unwrap_or_default(),
    )
}

/// Graphique du compteur : positions relatives, tracés et graduations.
pub(super) fn km_chart(series: &[(Date, Km)], unit: &str) -> KmChart {
    let (Some(first), Some(last)) = (series.first(), series.last()) else {
        return KmChart::default();
    };
    let lo = series.iter().map(|p| p.1).min().unwrap_or(first.1);
    let hi = series.iter().map(|p| p.1).max().unwrap_or(last.1);
    let scale = km_scale(lo, hi);
    let span_days = f64::from((last.0 - first.0).get_days().max(0));
    let x_of = |d: Date| -> f64 {
        if span_days <= 0.0 {
            0.5
        } else {
            f64::from((d - first.0).get_days()) / span_days
        }
    };
    let range = f64::from(scale.max - scale.min).max(1.0);
    let y_of = |km: Km| -> f64 { (f64::from(km) - f64::from(scale.min)) / range };

    let xs: Vec<f64> = series.iter().map(|p| x_of(p.0)).collect();
    let points: Vec<ChartPoint> = series
        .iter()
        .enumerate()
        .map(|(i, (d, km))| {
            let x = xs[i];
            let x0 = if i == 0 { 0.0 } else { (xs[i - 1] + x) / 2.0 };
            let x1 = if i + 1 == xs.len() {
                1.0
            } else {
                (x + xs[i + 1]) / 2.0
            };
            ChartPoint {
                x: x as f32,
                y: y_of(*km) as f32,
                x0: x0 as f32,
                x1: x1 as f32,
                date: format_date(*d).into(),
                km: format!("{} {unit}", format_km(*km)).into(),
            }
        })
        .collect();

    // Tracés SVG dans un carré de 1000 × 1000, y vers le bas.
    let coords: Vec<(f64, f64)> = points
        .iter()
        .map(|p| (f64::from(p.x) * 1000.0, (1.0 - f64::from(p.y)) * 1000.0))
        .collect();
    let mut line = String::new();
    for (i, (x, y)) in coords.iter().enumerate() {
        line.push_str(&format!(
            "{}{x:.1} {y:.1} ",
            if i == 0 { "M " } else { "L " }
        ));
    }
    let area = if coords.len() >= 2 {
        format!(
            "{line}L {:.1} 1000 L {:.1} 1000 Z",
            coords[coords.len() - 1].0,
            coords[0].0
        )
    } else {
        String::new()
    };
    if coords.len() < 2 {
        line.clear();
    }

    let mut y_ticks = Vec::new();
    let mut v = scale.min;
    while v <= scale.max {
        y_ticks.push(ChartTick {
            ratio: ((f64::from(v) - f64::from(scale.min)) / range) as f32,
            text: format!("{} {unit}", format_km(v)).into(),
            month: -1,
        });
        match v.checked_add(scale.step) {
            Some(n) => v = n,
            None => break,
        }
    }

    let ticks = time_ticks(first.0, last.0, 8);
    let x_ticks: Vec<ChartTick> = ticks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let d = t.date();
            let (text, month) = match t {
                TimeTick::Year(_) => (d.year().to_string(), -1),
                // L'année n'est écrite qu'au premier repère (les suivants passent par janvier).
                TimeTick::Month(_) if i == 0 => (d.year().to_string(), i32::from(d.month()) - 1),
                TimeTick::Month(_) => (String::new(), i32::from(d.month()) - 1),
            };
            ChartTick {
                ratio: x_of(d) as f32,
                text: text.into(),
                month,
            }
        })
        .collect();

    KmChart {
        points: ModelRc::new(VecModel::from(points)),
        line: line.trim_end().into(),
        area: area.into(),
        y_ticks: ModelRc::new(VecModel::from(y_ticks)),
        x_ticks: ModelRc::new(VecModel::from(x_ticks)),
    }
}

/// Courbe du compteur d'un véhicule : relevés, précédés du kilométrage à l'achat.
pub(super) fn vehicle_series(st: &State, id: i64) -> Result<Vec<(Date, Km)>, Notice> {
    let v = st.store.get_vehicle(id)?;
    let readings = st.store.list_odometer_readings(id)?;
    Ok(km_series(&readings, v.purchase_date.zip(v.purchase_km)))
}

/// Recalcule l'onglet Récap du véhicule affiché.
pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let id = st.selected;
    if id <= 0 {
        return Ok(());
    }
    let unit = unit_label(st);
    let now = today();
    // Rien après aujourd'hui : la prime d'assurance est répartie jusqu'à la fin du contrat.
    let spends: Vec<Spend> = until(st.store.spends(id)?, now);
    let readings = st.store.list_odometer_readings(id)?;
    let series = vehicle_series(st, id)?;
    let total: Cents = spends.iter().map(|s| s.amount).sum();
    let since = spends.first().map(|s| s.date);

    // Coût moyen : du premier jour de dépense à aujourd'hui.
    let per_month = since.map(|d| (total as f64 / months_between(d, now)).round() as Cents);

    // Coût au km : dépenses faites depuis le premier relevé, sur la distance relevée.
    let (per_km, per_100) = match (series.first(), series.last()) {
        (Some(a), Some(b)) if b.1 > a.1 => {
            let cost: Cents = spends
                .iter()
                .filter(|s| s.date >= a.0)
                .map(|s| s.amount)
                .sum();
            let dist = b.1 - a.1;
            (cost_per_km(cost, dist), cost_per_100km(cost, dist))
        }
        _ => (None, None),
    };
    let km_year = km_per_year(&series);

    let (consumption, fuel_per_100) = fuel_figures(&st.store.list_fuel(id)?, unit);

    // Cette année, comparée à la même période de l'année dernière.
    let year = now.year();
    let this_year = year_stats(&spends, year).total;
    let same_period_last_year: Cents = spends
        .iter()
        .filter(|s| {
            s.date.year() == year - 1 && (s.date.month(), s.date.day()) <= (now.month(), now.day())
        })
        .map(|s| s.amount)
        .sum();
    let year_change = change_percent(this_year, same_period_last_year)
        .map(|p| {
            trf(
                "{} par rapport à la même période de {}",
                &[&percent_change(p), &(year - 1).to_string()],
            )
        })
        .unwrap_or_default();

    let biggest = largest(&spends);

    let totals = year_totals(&spends);
    let year_max = totals.iter().map(|y| y.1).max().unwrap_or(0);
    let years: Vec<YearRow> = totals
        .iter()
        .map(|(y, t)| YearRow {
            year: y.to_string().into(),
            total: format_amount(*t).into(),
            ratio: ratio(*t, year_max),
            detail: distance_in_year(&readings, *y)
                .map(|d| format!("{} {unit}", format_km(d)))
                .unwrap_or_default()
                .into(),
        })
        .collect();

    let v = st.store.get_vehicle(id)?;
    let own = rouage_core::ownership::ownership(&v, &spends, now);
    let own_text = |f: fn(&Ownership) -> Option<Cents>| {
        own.as_ref()
            .and_then(f)
            .map(|c| format_amount(c.abs()))
            .unwrap_or_default()
            .into()
    };

    ui.set_recap(RecapView {
        // Sans achat, revente ni loyer, ce serait le total des dépenses déjà affiché.
        own_total: own_text(|o| (o.depreciation.is_some() || o.rent > 0).then_some(o.total)),
        own_running: own_text(|o| Some(o.running)),
        own_loss: own_text(|o| o.depreciation),
        own_gain: own.is_some_and(|o| o.depreciation.is_some_and(|d| d < 0)),
        own_rent: own_text(|o| Some(o.rent).filter(|r| *r > 0)),
        own_per_month: own_text(|o| Some(o.per_month)),
        sold: v
            .sale_date
            .map(|d| trf("Vendu le {}", &[&format_date(d)]))
            .unwrap_or_default()
            .into(),
        budget: v
            .yearly_budget
            .map(format_amount)
            .unwrap_or_default()
            .into(),
        budget_spent: v
            .yearly_budget
            .map(|b| {
                trf(
                    "{} dépensés sur {} ({} %)",
                    &[
                        &format_amount(this_year),
                        &format_amount(b),
                        &(this_year * 100 / b.max(1)).to_string(),
                    ],
                )
            })
            .unwrap_or_default()
            .into(),
        budget_ratio: v
            .yearly_budget
            .map_or(0.0, |b| this_year as f32 / b.max(1) as f32),
        has_spends: !spends.is_empty(),
        total: format_amount(total).into(),
        since: since.map(format_date).unwrap_or_default().into(),
        per_month: per_month.map(format_amount).unwrap_or_default().into(),
        per_year: per_month
            .map(|m| format_amount(m * 12))
            .unwrap_or_default()
            .into(),
        km_per_year: km_year.map(|k| km_text(k, unit)).unwrap_or_default().into(),
        km_per_month: km_year
            .map(|k| km_text(k / 12.0, unit))
            .unwrap_or_default()
            .into(),
        per_km: per_km.map(format_amount).unwrap_or_default().into(),
        per_100: per_100.map(format_amount).unwrap_or_default().into(),
        consumption: consumption.into(),
        fuel_per_100: fuel_per_100.into(),
        this_year: format_amount(this_year).into(),
        this_year_label: year.to_string().into(),
        year_change: year_change.into(),
        largest: biggest
            .map(|s| format_amount(s.amount))
            .unwrap_or_default()
            .into(),
        largest_detail: biggest
            .map(|s| largest_detail(&s))
            .unwrap_or_default()
            .into(),
        categories: ModelRc::new(VecModel::from(category_bars(&totals_by_category(&spends)))),
        years: ModelRc::new(VecModel::from(years)),
        chart: km_chart(&series, unit),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use slint::{Model, SharedString};

    #[test]
    fn chart_positions_and_paths() {
        let s = [
            (date(2024, 1, 1), 40_000),
            (date(2025, 1, 1), 50_000),
            (date(2026, 1, 1), 58_000),
        ];
        let c = km_chart(&s, "km");
        let p: Vec<ChartPoint> = c.points.iter().collect();
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].x, p[2].x), (0.0, 1.0));
        assert!((p[1].x - 366.0 / 731.0).abs() < 1e-6);
        // Échelle 40 000 → 60 000 : le dernier point est aux 9/10.
        assert!((p[2].y - 0.9).abs() < 1e-6);
        assert_eq!((p[0].x0, p[2].x1), (0.0, 1.0));
        assert!((p[1].x0 - p[1].x / 2.0).abs() < 1e-6);
        assert!(c.line.starts_with("M 0.0 1000.0 L "));
        assert!(c.area.ends_with("L 1000.0 1000 L 0.0 1000 Z"));
        let y: Vec<SharedString> = c.y_ticks.iter().map(|t| t.text).collect();
        assert_eq!(
            y.first().map(|s| s.to_string()),
            Some(format!("{} km", format_km(40_000)))
        );
        assert_eq!(y.len(), 5);
        let x: Vec<ChartTick> = c.x_ticks.iter().collect();
        assert_eq!(x.len(), 2);
        assert_eq!(x[0].text.as_str(), "2025");
    }

    #[test]
    fn single_point_has_no_line() {
        let c = km_chart(&[(date(2026, 3, 1), 12_000)], "km");
        assert_eq!(c.points.row_count(), 1);
        assert_eq!(c.points.row_data(0).map(|p| p.x), Some(0.5));
        assert!(c.line.is_empty() && c.area.is_empty());
        assert_eq!(km_chart(&[], "km").points.row_count(), 0);
    }
}
