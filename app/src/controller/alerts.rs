//! Alertes d'un véhicule : contrôle technique et règles d'entretien, avec projection du
//! kilométrage. Les mêmes lignes servent au tableau de bord.

use rouage_core::alert::{AlertStatus, LastEvent, ReminderRule};
use rouage_core::input::{format_date, format_km, non_empty, parse_km};
use rouage_core::reminders::{
    StoredRule, TEMPLATES, days_to_months, evaluate, km_per_day, months_to_days,
};
use rouage_core::{ItemCategory, Km};

use slint::ComponentHandle;

use super::{Ctx, Msg, Notice, State, done, inspections, today};
use crate::{AlertRow, AppWindow, RuleForm};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_new_rule(move || {
        c.run(|_, ui| {
            let t = TEMPLATES[0];
            ui.set_rule_form(RuleForm {
                id: 0,
                category: t.category.index() as i32,
                months: t.months.map(|m| m.to_string()).unwrap_or_default().into(),
                km: t.km.map(|k| k.to_string()).unwrap_or_default().into(),
                warn_days: "30".into(),
                warn_km: "1000".into(),
                active: true,
                ..Default::default()
            });
            Ok(None)
        })
    });

    ui.on_rule_category_changed({
        let weak = ui.as_weak();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let category = ItemCategory::from_index(i.max(0) as usize);
            let mut f = ui.get_rule_form();
            if let Some(t) = TEMPLATES.iter().find(|t| t.category == category) {
                f.months = t.months.map(|m| m.to_string()).unwrap_or_default().into();
                f.km = t.km.map(|k| k.to_string()).unwrap_or_default().into();
            }
            f.category = i;
            ui.set_rule_form(f);
        }
    });

    let c = ctx.clone();
    ui.on_edit_rule(move |id| {
        c.run(|st, ui| {
            let r = st.store.get_rule(i64::from(id))?;
            ui.set_rule_form(RuleForm {
                id,
                category: r.category.index() as i32,
                label: r.label.unwrap_or_default().into(),
                months: r
                    .rule
                    .interval_days
                    .map(|d| days_to_months(d).to_string())
                    .unwrap_or_default()
                    .into(),
                km: r
                    .rule
                    .interval_km
                    .map(|k| k.to_string())
                    .unwrap_or_default()
                    .into(),
                warn_days: r.rule.warn_days.to_string().into(),
                warn_km: r.rule.warn_km.to_string().into(),
                active: r.active,
            });
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_rule(move || {
        c.run(|st, ui| {
            let f = ui.get_rule_form();
            let months = number(&f.months)?;
            let km = number(&f.km)?;
            if months.is_none() && km.is_none() {
                return Err(Notice::new(Msg::BadKm, ""));
            }
            let rule = StoredRule {
                id: (f.id > 0).then_some(i64::from(f.id)),
                vehicle_id: st.selected,
                category: ItemCategory::from_index(f.category.max(0) as usize),
                label: non_empty(&f.label),
                rule: ReminderRule {
                    interval_days: months.map(months_to_days),
                    interval_km: km,
                    warn_days: number(&f.warn_days)?.unwrap_or(30),
                    warn_km: number(&f.warn_km)?.unwrap_or(1_000),
                },
                active: f.active,
            };
            match rule.id {
                Some(_) => st.store.update_rule(&rule)?,
                None => {
                    st.store.insert_rule(&rule)?;
                }
            }
            close(ui);
            refresh(st, ui)?;
            done(Msg::RuleSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_rule(move || {
        c.run(|st, ui| {
            let id = ui.get_rule_form().id;
            if id > 0 {
                super::keep_for_undo(st, "reminder_rule", i64::from(id))?;
                st.store.delete_rule(i64::from(id))?;
            }
            close(ui);
            refresh(st, ui)?;
            done(Msg::RuleDeleted)
        })
    });

    let c = ctx.clone();
    ui.on_add_template_rules(move || {
        c.run(|st, ui| {
            let existing: Vec<ItemCategory> = st
                .store
                .list_rules(st.selected)?
                .into_iter()
                .map(|r| r.category)
                .collect();
            let mut added = 0;
            for t in TEMPLATES.iter().filter(|t| !existing.contains(&t.category)) {
                st.store.insert_rule(&StoredRule {
                    id: None,
                    vehicle_id: st.selected,
                    category: t.category,
                    label: None,
                    rule: t.rule(),
                    active: true,
                })?;
                added += 1;
            }
            refresh(st, ui)?;
            Ok(Some(Notice::new(Msg::RulesAdded, added.to_string())))
        })
    });
}

fn close(ui: &AppWindow) {
    ui.set_rule_form(RuleForm {
        id: -1,
        ..Default::default()
    });
}

/// Nombre entier positif saisi (espaces acceptés) ; vide → `None`.
fn number(s: &str) -> Result<Option<u32>, Notice> {
    parse_km(s).map_err(|_| Notice::new(Msg::BadKm, s))
}

fn status_index(s: AlertStatus) -> i32 {
    match s {
        AlertStatus::UpToDate => 0,
        AlertStatus::Soon => 1,
        AlertStatus::Overdue => 2,
    }
}

/// Alertes d'un véhicule : contrôle technique (s'il y en a un) puis règles, dans l'ordre de création.
pub(super) fn vehicle_alerts(st: &State, vehicle_id: i64) -> Result<Vec<AlertRow>, Notice> {
    let v = st.store.get_vehicle(vehicle_id)?;
    let unit = match v.distance_unit {
        rouage_core::DistanceUnit::Miles => "mi",
        rouage_core::DistanceUnit::Km => "km",
    };
    let dist = |k: i64| format!("{} {unit}", format_km(k.unsigned_abs() as Km));
    let today = today();
    let mut rows = Vec::new();

    let ct = inspections::due_of(st, vehicle_id)?;
    if ct.applicable {
        rows.push(AlertRow {
            rule_id: 0,
            vehicle_id: vehicle_id as i32,
            vehicle_name: v.name.as_str().into(),
            category: -1,
            status: if ct.known { ct.status } else { 3 },
            due_date: ct.date.clone(),
            days: ct.days,
            last: st
                .store
                .list_inspections(vehicle_id)?
                .iter()
                .find(|i| !i.pollution)
                .map(|i| format_date(i.date))
                .unwrap_or_default()
                .into(),
            active: true,
            ..Default::default()
        });
    }

    // Contrôle technique dépassé : c'est lui qu'il faut passer, le contrôle pollution suivra.
    if ct.status != 2
        && let Some(row) = inspections::pollution_alert(st, vehicle_id)?
    {
        rows.push(row);
    }
    if let Some(row) = super::insurance::alert_row(st, vehicle_id, &v.name)? {
        rows.push(row);
    }
    rows.extend(super::costs::alert_rows(st, vehicle_id, &v.name)?);
    rows.extend(super::tires::alert_rows(st, vehicle_id, &v.name)?);
    rows.extend(super::records::alert_rows(st, vehicle_id, &v.name)?);

    let rules = st.store.list_rules(vehicle_id)?;
    if rules.is_empty() {
        return Ok(rows);
    }
    let readings = st.store.list_odometer_readings(vehicle_id)?;
    let rate = km_per_day(&readings, today);
    let current = st.store.current_km(vehicle_id)?;
    let fallback = v.purchase_date.map(|date| LastEvent {
        date,
        km: v.purchase_km,
    });
    for r in rules {
        let last_done = st.store.last_item_event(vehicle_id, r.category)?;
        let state = evaluate(&r.rule, last_done.or(fallback), today, current, rate);
        let mut row = AlertRow {
            rule_id: r.id.unwrap_or_default() as i32,
            vehicle_id: vehicle_id as i32,
            vehicle_name: v.name.as_str().into(),
            category: r.category.index() as i32,
            label: r.label.clone().unwrap_or_default().into(),
            months: r.rule.interval_days.map_or(0, days_to_months) as i32,
            km: r
                .rule
                .interval_km
                .map(|k| dist(i64::from(k)))
                .unwrap_or_default()
                .into(),
            status: 3,
            last: last_done
                .map(|e| format_date(e.date))
                .unwrap_or_default()
                .into(),
            active: r.active,
            ..Default::default()
        };
        if let Some(s) = state {
            row.status = status_index(s.due.status);
            row.due_km = s
                .due
                .due_km
                .map(|k| dist(i64::from(k)))
                .unwrap_or_default()
                .into();
            match s.due.km_left {
                Some(left) if left < 0 => row.over_km = dist(left).into(),
                Some(left) => row.km_left = dist(left).into(),
                None => {}
            }
            if let Some(d) = s.effective_date {
                row.due_date = format_date(d).into();
                row.days = (d - today).get_days();
                row.projected = s.projected_date == Some(d) && s.due.due_date != Some(d);
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Recharge l'onglet Alertes du véhicule affiché.
/// Recharge l'onglet Alertes du véhicule affiché, le tableau de bord et les pastilles des véhicules.
pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    if st.selected > 0 {
        let rows = vehicle_alerts(st, st.selected)?;
        st.alerts.set_vec(rows);
    }
    super::dashboard::refresh(st, ui);
    super::refresh_vehicles(st);
    Ok(())
}
