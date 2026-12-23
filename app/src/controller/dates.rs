//! Calendrier des champs date (voir `DateField` dans widgets.slint).

use jiff::civil::Date;
use jiff::{Span, ToSpan};
use rouage_core::input::{format_date, parse_date};
use slint::ComponentHandle;

use super::today;
use crate::{AppWindow, Dates, MonthGrid};

/// Premier jour du mois de la date saisie (ou d'aujourd'hui), décalé de `shift` mois.
fn first_day(text: &str, shift: i32, today: Date) -> Date {
    let base = parse_date(text).ok().flatten().unwrap_or(today);
    base.first_of_month()
        .checked_add(Span::new().months(shift))
        .unwrap_or(base.first_of_month())
}

/// Mois et année en toutes lettres : « décembre 2026 ».
pub(super) fn month_title(first: Date) -> String {
    if crate::i18n::is_english() {
        return first.strftime("%B %Y").to_string();
    }
    let names = [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ];
    let month = usize::try_from(first.month() - 1).unwrap_or(0);
    format!("{} {}", names[month], first.year())
}

fn grid(text: &str, shift: i32, today: Date) -> MonthGrid {
    let first = first_day(text, shift, today);
    let day_in_month = |d: Option<Date>| {
        d.filter(|d| d.first_of_month() == first)
            .map_or(0, |d| i32::from(d.day()))
    };
    MonthGrid {
        title: month_title(first).into(),
        offset: i32::from(first.weekday().to_monday_zero_offset()),
        days: i32::from(first.days_in_month()),
        selected: day_in_month(parse_date(text).ok().flatten()),
        today: day_in_month(Some(today)),
    }
}

fn pick(text: &str, shift: i32, day: i32, today: Date) -> String {
    let first = first_day(text, shift, today);
    format_date(first.checked_add((day - 1).days()).unwrap_or(first))
}

pub(super) fn install(ui: &AppWindow) {
    let dates = ui.global::<Dates>();
    dates.on_month(|text, shift| grid(&text, shift, today()));
    dates.on_pick(|text, shift, day| pick(&text, shift, day, today()).into());
    dates.on_day(|offset| {
        let d = today();
        format_date(d.checked_add(offset.days()).unwrap_or(d)).into()
    });
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn month_of_the_typed_date() {
        let today = date(2026, 12, 22);
        // 1er mars 2026 : un dimanche.
        let g = grid("15/03/2026", 0, today);
        assert_eq!((g.offset, g.days, g.selected, g.today), (6, 31, 15, 0));
        let g = grid("", 0, today);
        assert_eq!((g.offset, g.days, g.selected, g.today), (1, 31, 0, 22));
        // Saisie en cours, illisible : le mois du jour.
        assert_eq!(grid("15/0", 0, today).today, 22);
        assert_eq!(grid("31/01/2026", 1, today).days, 28);
    }

    #[test]
    fn day_picked_across_years() {
        let today = date(2026, 12, 22);
        assert_eq!(pick("", 1, 5, today), "05/01/2027");
        assert_eq!(pick("31/01/2026", 1, 28, today), "28/02/2026");
    }
}
