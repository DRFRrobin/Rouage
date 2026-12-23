//! Calendrier des échéances de tous les véhicules, et son export pour Outlook, Google Agenda ou
//! tout autre agenda (fichier `.ics`, RFC 5545).

use jiff::civil::Date;
use jiff::{Span, ToSpan};
use rouage_core::input::parse_date;
use slint::{ModelRc, VecModel};

use super::{Ctx, Msg, Notice, Outcome, State, dashboard, dates, today};
use crate::i18n::{tr, trf};
use crate::{AlertRow, AppWindow, CalendarDay, CalendarEvent, files};

/// Échéances montrées dans une case ; les autres sont comptées.
const PER_DAY: usize = 3;

fn due(a: &AlertRow) -> Option<Date> {
    parse_date(&a.due_date).ok().flatten()
}

fn event_text(a: &AlertRow) -> String {
    format!("{} · {}", a.vehicle_name, dashboard::alert_title(a))
}

fn first_of(shift: i32) -> Date {
    let first = today().first_of_month();
    first
        .checked_add(Span::new().months(shift))
        .unwrap_or(first)
}

/// Six semaines, à partir du lundi qui précède le 1er du mois.
fn grid_start(first: Date) -> Date {
    first
        .checked_sub(i64::from(first.weekday().to_monday_zero_offset()).days())
        .unwrap_or(first)
}

pub(super) fn refresh(st: &State, ui: &AppWindow) {
    let first = first_of(ui.get_calendar_shift());
    let alerts = st.all_alerts.borrow();
    let start = grid_start(first);
    let days: Vec<CalendarDay> = (0..42)
        .filter_map(|i| start.checked_add(i64::from(i).days()).ok())
        .map(|day| {
            let of_day: Vec<&AlertRow> = alerts.iter().filter(|a| due(a) == Some(day)).collect();
            CalendarDay {
                day: i32::from(day.day()),
                in_month: day.first_of_month() == first,
                today: day == today(),
                more: of_day.len().saturating_sub(PER_DAY) as i32,
                events: ModelRc::new(VecModel::from(
                    of_day
                        .iter()
                        .take(PER_DAY)
                        .map(|a| CalendarEvent {
                            text: event_text(a).into(),
                            status: a.status,
                            vehicle_id: a.vehicle_id,
                            rule_id: a.rule_id,
                        })
                        .collect::<Vec<_>>(),
                )),
            }
        })
        .collect();
    ui.set_calendar_title(dates::month_title(first).into());
    ui.set_calendar_days(ModelRc::new(VecModel::from(days)));
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_show_calendar(move || {
        c.run(|st, ui| {
            refresh(st, ui);
            Ok(None)
        })
    });
    let c = ctx.clone();
    ui.on_export_calendar(move || c.run(|st, _| export(st)));
}

fn export(st: &State) -> Outcome {
    let Some(dest) = files::pick_export_path(&format!("{}.ics", tr("Échéances Rouage"))) else {
        return Ok(None);
    };
    let text = ics(&st.all_alerts.borrow(), &jiff::Timestamp::now());
    std::fs::write(&dest, text).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
    Ok(Some(Notice::new(
        Msg::CalendarExported,
        dest.display().to_string(),
    )))
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

/// Une ligne d'un fichier `.ics` : 75 octets au plus, la suite sur des lignes décalées.
fn push_line(out: &mut String, line: &str) {
    let mut length = 0;
    for c in line.chars() {
        if length + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            length = 1;
        }
        out.push(c);
        length += c.len_utf8();
    }
    out.push_str("\r\n");
}

/// Une journée entière par échéance datée, avec un rappel une semaine avant. L'identifiant est
/// stable : un nouvel import met à jour l'agenda au lieu de créer des doublons.
fn ics(alerts: &[AlertRow], now: &jiff::Timestamp) -> String {
    let mut out = String::new();
    let mut line = |s: &str| push_line(&mut out, s);
    line("BEGIN:VCALENDAR");
    line("VERSION:2.0");
    line("PRODID:-//Rouage//Rouage//FR");
    line("CALSCALE:GREGORIAN");
    let stamp = now.strftime("%Y%m%dT%H%M%SZ").to_string();
    for a in alerts {
        let Some(day) = due(a) else { continue };
        let next = day.tomorrow().unwrap_or(day);
        line("BEGIN:VEVENT");
        line(&format!(
            "UID:rouage-{}-{}{}@rouage.app",
            a.vehicle_id,
            // Règle, ou échéance calculée (identifiant négatif).
            if a.rule_id < 0 { "c" } else { "r" },
            a.rule_id.unsigned_abs()
        ));
        line(&format!("DTSTAMP:{stamp}"));
        line(&format!("DTSTART;VALUE=DATE:{}", day.strftime("%Y%m%d")));
        line(&format!("DTEND;VALUE=DATE:{}", next.strftime("%Y%m%d")));
        line(&format!("SUMMARY:{}", escape(&event_text(a))));
        if a.projected {
            line(&format!(
                "DESCRIPTION:{}",
                escape(&trf("Date estimée au rythme actuel, à {}.", &[&a.due_km]))
            ));
        }
        line("TRANSP:TRANSPARENT");
        line("BEGIN:VALARM");
        line("ACTION:DISPLAY");
        line(&format!("DESCRIPTION:{}", escape(&event_text(a))));
        line("TRIGGER:-P7D");
        line("END:VALARM");
        line("END:VEVENT");
    }
    line("END:VCALENDAR");
    out
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn weeks_start_on_monday() {
        assert_eq!(grid_start(date(2026, 12, 1)), date(2026, 11, 30));
        assert_eq!(grid_start(date(2027, 2, 1)), date(2027, 2, 1));
    }

    #[test]
    fn calendar_file_is_well_formed() {
        let alerts = [
            AlertRow {
                vehicle_id: 3,
                rule_id: 12,
                vehicle_name: "Clio, la grise; de Julie et de toute la famille réunie à Évry"
                    .into(),
                category: 0,
                label: "Vidange".into(),
                due_date: "31/12/2026".into(),
                ..Default::default()
            },
            // Sans date : absente du fichier.
            AlertRow::default(),
        ];
        let text = ics(&alerts, &"2026-12-22T10:00:00Z".parse().unwrap());
        assert_eq!(text.matches("BEGIN:VEVENT").count(), 1);
        assert!(text.contains("DTSTART;VALUE=DATE:20261231\r\n"));
        assert!(text.contains("DTEND;VALUE=DATE:20270101\r\n"));
        assert!(text.contains("DTSTAMP:20261222T100000Z\r\n"));
        assert!(text.contains("SUMMARY:Clio\\, la grise\\; de Julie"));
        assert!(text.split("\r\n").all(|l| l.len() <= 75), "{text}");
        assert!(
            text.replace("\r\n ", "")
                .contains("réunie à Évry · Vidange")
        );
        assert!(!text.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn rules_and_computed_alerts_have_distinct_ids() {
        let row = |rule_id| AlertRow {
            rule_id,
            due_date: "31/12/2026".into(),
            ..Default::default()
        };
        let text = ics(&[row(1), row(-1), row(0)], &jiff::Timestamp::UNIX_EPOCH);
        let mut ids: Vec<&str> = text
            .split("\r\n")
            .filter(|l| l.starts_with("UID"))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 3);
    }
}
