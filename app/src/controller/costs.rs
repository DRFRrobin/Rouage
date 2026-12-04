//! Frais : amendes (avec alerte avant majoration) et autres dépenses.

use rouage_core::fine::default_deadline;
use rouage_core::input::{amount_for_input, format_amount, format_date, non_empty};
use rouage_core::{Expense, ExpenseCategory, Fine, FineStatus};
use slint::{ModelRc, SharedString, VecModel};

use super::{Ctx, Msg, Notice, State, amount_field, date_field, done, import_document, today};
use crate::{AlertRow, AppWindow, CostsSummary, ExpenseForm, ExpenseRow, FineForm, FineRow, files};

/// Préavis avant la date limite de paiement d'une amende.
const WARN_DAYS: i64 = 10;

/// Identifiant des lignes d'alerte « amende » : -(BASE + id de l'amende).
pub(super) const ALERT_BASE: i32 = 100_000;

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    // --- Amendes ---
    let c = ctx.clone();
    ui.on_new_fine(move || {
        c.run(|st, ui| {
            let proposed = default_deadline(today())
                .map(format_date)
                .unwrap_or_default();
            ui.set_fine_form(FineForm {
                id: 0,
                date: format_date(today()).into(),
                pay_before: proposed.as_str().into(),
                ..Default::default()
            });
            st.fine_deadline_proposed = proposed;
            refresh_drivers(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_fine_date_edited(move |text| {
        c.run(|st, ui| {
            // La date limite suit la date de l'infraction tant qu'elle n'a pas été corrigée à la
            // main (elle vaut alors la dernière date proposée) ou qu'elle est vide.
            let Ok(Some(date)) = date_field(&text) else {
                return Ok(None);
            };
            let mut f = ui.get_fine_form();
            if f.pay_before.is_empty() || f.pay_before.as_str() == st.fine_deadline_proposed {
                let proposed = default_deadline(date).map(format_date).unwrap_or_default();
                f.pay_before = proposed.as_str().into();
                st.fine_deadline_proposed = proposed;
            }
            ui.set_fine_form(f);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_fine(move |id| {
        c.run(|st, ui| {
            let f = st.store.get_fine(i64::from(id))?;
            st.fine_deadline_proposed = default_deadline(f.date)
                .map(format_date)
                .unwrap_or_default();
            ui.set_fine_form(FineForm {
                id,
                date: format_date(f.date).into(),
                place: f.place.unwrap_or_default().into(),
                reason: f.reason.unwrap_or_default().into(),
                amount: f.amount.map(amount_for_input).unwrap_or_default().into(),
                points: f.points.map(|p| p.to_string()).unwrap_or_default().into(),
                driver: f.driver.unwrap_or_default().into(),
                status: f.status.index() as i32,
                pay_before: f.pay_before.map(format_date).unwrap_or_default().into(),
                notice_id: f.notice_id.unwrap_or_default() as i32,
                notice_name: f
                    .notice_id
                    .and_then(|a| st.store.attachment_info(a).ok())
                    .map(|a| a.file_name)
                    .unwrap_or_default()
                    .into(),
            });
            refresh_drivers(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_attach_fine_notice(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            let (id, name) = import_document(st, &path)?;
            let mut f = ui.get_fine_form();
            f.notice_id = id as i32;
            f.notice_name = name.into();
            ui.set_fine_form(f);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_fine(move || {
        c.run(|st, ui| {
            let f = fine_from_form(st, &ui.get_fine_form())?;
            match f.id {
                Some(_) => st.store.update_fine(&f)?,
                None => {
                    st.store.insert_fine(&f)?;
                }
            }
            ui.set_fine_form(FineForm {
                id: -1,
                ..Default::default()
            });
            st.store.purge_orphan_attachments()?;
            refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::FineSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_fine(move || {
        c.run(|st, ui| {
            let id = ui.get_fine_form().id;
            if id > 0 {
                super::keep_for_undo(st, "fine", i64::from(id))?;
                st.store.delete_fine(i64::from(id))?;
            }
            ui.set_fine_form(FineForm {
                id: -1,
                ..Default::default()
            });
            st.store.purge_orphan_attachments()?;
            refresh(st, ui)?;
            super::alerts::refresh(st, ui)?;
            done(Msg::FineDeleted)
        })
    });

    // --- Autres dépenses ---
    let c = ctx.clone();
    ui.on_new_expense(move || {
        c.run(|_, ui| {
            ui.set_expense_form(ExpenseForm {
                id: 0,
                date: format_date(today()).into(),
                category: ExpenseCategory::Toll.index() as i32,
                ..Default::default()
            });
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_expense(move |id| {
        c.run(|st, ui| {
            let e = st.store.get_expense(i64::from(id))?;
            ui.set_expense_form(ExpenseForm {
                id,
                date: format_date(e.date).into(),
                category: e.category.index() as i32,
                amount: amount_for_input(e.amount).into(),
                notes: e.notes.unwrap_or_default().into(),
                receipt_id: e.receipt_id.unwrap_or_default() as i32,
                receipt_name: e
                    .receipt_id
                    .and_then(|a| st.store.attachment_info(a).ok())
                    .map(|a| a.file_name)
                    .unwrap_or_default()
                    .into(),
            });
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_attach_expense_receipt(move || {
        c.run(|st, ui| {
            let Some(path) = files::pick_document() else {
                return Ok(None);
            };
            let (id, name) = import_document(st, &path)?;
            let mut f = ui.get_expense_form();
            f.receipt_id = id as i32;
            f.receipt_name = name.into();
            ui.set_expense_form(f);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_expense(move || {
        c.run(|st, ui| {
            let e = expense_from_form(st, &ui.get_expense_form())?;
            match e.id {
                Some(_) => st.store.update_expense(&e)?,
                None => {
                    st.store.insert_expense(&e)?;
                }
            }
            ui.set_expense_form(ExpenseForm {
                id: -1,
                ..Default::default()
            });
            st.store.purge_orphan_attachments()?;
            refresh(st, ui)?;
            done(Msg::ExpenseSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_expense(move || {
        c.run(|st, ui| {
            let id = ui.get_expense_form().id;
            if id > 0 {
                super::keep_for_undo(st, "expense", i64::from(id))?;
                st.store.delete_expense(i64::from(id))?;
            }
            ui.set_expense_form(ExpenseForm {
                id: -1,
                ..Default::default()
            });
            st.store.purge_orphan_attachments()?;
            refresh(st, ui)?;
            done(Msg::ExpenseDeleted)
        })
    });
}

fn fine_from_form(st: &State, f: &FineForm) -> Result<Fine, Notice> {
    let date = date_field(&f.date)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let mut fine = Fine::new(st.selected, date);
    fine.id = (f.id > 0).then_some(i64::from(f.id));
    fine.place = non_empty(&f.place);
    fine.reason = non_empty(&f.reason);
    fine.amount = amount_field(&f.amount)?;
    fine.points = match non_empty(&f.points) {
        None => None,
        Some(p) => match p.trim().parse::<i32>() {
            Ok(n) if (0..=12).contains(&n) => (n > 0).then_some(n),
            _ => return Err(Notice::new(Msg::BadPoints, p)),
        },
    };
    fine.driver = non_empty(&f.driver);
    fine.status = FineStatus::from_index(f.status.max(0) as usize);
    fine.pay_before = date_field(&f.pay_before)?;
    fine.notice_id = (f.notice_id > 0).then_some(i64::from(f.notice_id));
    Ok(fine)
}

fn expense_from_form(st: &State, f: &ExpenseForm) -> Result<Expense, Notice> {
    let date = date_field(&f.date)?.ok_or_else(|| Notice::new(Msg::BadDate, ""))?;
    let amount = amount_field(&f.amount)?.ok_or_else(|| Notice::new(Msg::BadAmount, ""))?;
    let mut e = Expense::new(
        st.selected,
        date,
        ExpenseCategory::from_index(f.category.max(0) as usize),
        amount,
    );
    e.id = (f.id > 0).then_some(i64::from(f.id));
    e.notes = non_empty(&f.notes);
    e.receipt_id = (f.receipt_id > 0).then_some(i64::from(f.receipt_id));
    Ok(e)
}

fn refresh_drivers(st: &State, ui: &AppWindow) {
    let names: Vec<SharedString> = st
        .store
        .fine_drivers()
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect();
    ui.set_fine_drivers(ModelRc::new(VecModel::from(names)));
}

fn days_until(d: jiff::civil::Date) -> i64 {
    i64::from((d - today()).get_days())
}

pub(super) fn refresh(st: &State, ui: &AppWindow) -> Result<(), Notice> {
    let fines = st.store.list_fines(st.selected)?;
    let expenses = st.store.list_expenses(st.selected)?;
    let year = today().year();

    let mut summary = CostsSummary::default();
    let (mut due, mut total, mut points) = (0i64, 0i64, 0i32);
    for f in &fines {
        total += f.amount.unwrap_or(0);
        points += f.points.unwrap_or(0);
        if f.status == FineStatus::ToPay {
            summary.fines_open += 1;
            due += f.amount.unwrap_or(0);
        }
    }
    summary.fines_due = format_amount(due).into();
    summary.fines_total = format_amount(total).into();
    summary.points = points;
    summary.expenses_total = format_amount(expenses.iter().map(|e| e.amount).sum()).into();
    summary.expenses_year = format_amount(
        expenses
            .iter()
            .filter(|e| e.date.year() == year)
            .map(|e| e.amount)
            .sum(),
    )
    .into();
    ui.set_costs_summary(summary);

    let rows: Vec<FineRow> = fines
        .into_iter()
        .map(|f| {
            let deadline = f.deadline();
            FineRow {
                id: f.id.unwrap_or_default() as i32,
                date: format_date(f.date).into(),
                reason: f.reason.clone().unwrap_or_default().into(),
                place: f.place.clone().unwrap_or_default().into(),
                driver: f.driver.clone().unwrap_or_default().into(),
                amount: f.amount.map(format_amount).unwrap_or_default().into(),
                points: f.points.unwrap_or(0),
                status: f.status.index() as i32,
                deadline: deadline.map(format_date).unwrap_or_default().into(),
                days: deadline.map(days_until).unwrap_or(0) as i32,
                notice_id: f.notice_id.unwrap_or_default() as i32,
            }
        })
        .collect();
    st.fines.set_vec(rows);

    let rows: Vec<ExpenseRow> = expenses
        .into_iter()
        .map(|e| ExpenseRow {
            id: e.id.unwrap_or_default() as i32,
            date: format_date(e.date).into(),
            category: e.category.index() as i32,
            amount: format_amount(e.amount).into(),
            notes: e.notes.unwrap_or_default().into(),
            receipt_id: e.receipt_id.unwrap_or_default() as i32,
        })
        .collect();
    st.expenses.set_vec(rows);
    Ok(())
}

/// Lignes d'alerte : une par amende à payer, avec sa date limite.
pub(super) fn alert_rows(st: &State, vehicle_id: i64, name: &str) -> Result<Vec<AlertRow>, Notice> {
    Ok(st
        .store
        .list_fines(vehicle_id)?
        .into_iter()
        .filter_map(|f| {
            let end = f.deadline()?;
            let days = days_until(end);
            Some(AlertRow {
                rule_id: -(ALERT_BASE + f.id.unwrap_or_default() as i32),
                vehicle_id: vehicle_id as i32,
                vehicle_name: name.into(),
                category: -3,
                label: f.reason.unwrap_or_default().into(),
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
            })
        })
        .collect())
}
