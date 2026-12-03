//! Lecture et affichage des valeurs saisies dans les formulaires : montants, dates, kilométrages.
//! Les formats suivent l'usage français (« 1 234,56 », « 03/12/2026 ») ; les formats
//! techniques (« 1234.56 », « 2026-12-03 ») sont acceptés aussi.

use jiff::civil::Date;

use crate::{Cents, Km};

/// La saisie ne correspond pas au format attendu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidInput;

/// Lit un montant en euros (« 89,90 », « 1 234.5 », « 12 € ») et renvoie des centimes.
/// Chaîne vide : `Ok(None)`.
pub fn parse_amount(raw: &str) -> Result<Option<Cents>, InvalidInput> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€' && *c != '\u{a0}')
        .collect();
    if s.is_empty() {
        return Ok(None);
    }
    let s = s.replace(',', ".");
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.as_str()),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty() && frac.is_empty()
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
        || frac.len() > 2
    {
        return Err(InvalidInput);
    }
    let euros: i64 = if int.is_empty() {
        0
    } else {
        int.parse().map_err(|_| InvalidInput)?
    };
    let cents: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().map_err(|_| InvalidInput)? * 10,
        _ => frac.parse().map_err(|_| InvalidInput)?,
    };
    let total = euros
        .checked_mul(100)
        .and_then(|e| e.checked_add(cents))
        .ok_or(InvalidInput)?;
    Ok(Some(if neg { -total } else { total }))
}

/// « 1 234,56 € » (espace insécable comme séparateur de milliers).
pub fn format_amount(cents: Cents) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{},{:02} €", group_thousands(abs / 100), abs % 100)
}

/// Montant tel qu'il doit réapparaître dans un champ de saisie (« 1234,56 »).
pub fn amount_for_input(cents: Cents) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{},{:02}", abs / 100, abs % 100)
}

/// Lit un kilométrage (« 123 456 », « 123456 »). Chaîne vide : `Ok(None)`.
pub fn parse_km(raw: &str) -> Result<Option<Km>, InvalidInput> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.' && *c != '\u{a0}')
        .collect();
    let s = s
        .strip_suffix("km")
        .or_else(|| s.strip_suffix("mi"))
        .unwrap_or(&s);
    if s.is_empty() {
        return Ok(None);
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidInput);
    }
    s.parse().map(Some).map_err(|_| InvalidInput)
}

/// « 123 456 » (espace insécable).
pub fn format_km(km: Km) -> String {
    group_thousands(u64::from(km))
}

/// Lit une date « JJ/MM/AAAA » (aussi « JJ-MM-AAAA », « JJ.MM.AAAA ») ou ISO « AAAA-MM-JJ ».
/// Chaîne vide : `Ok(None)`.
pub fn parse_date(raw: &str) -> Result<Option<Date>, InvalidInput> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = s.split(['/', '-', '.']).collect();
    let [a, b, c] = parts.as_slice() else {
        return Err(InvalidInput);
    };
    let num = |p: &str| -> Result<i16, InvalidInput> {
        if p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return Err(InvalidInput);
        }
        p.parse().map_err(|_| InvalidInput)
    };
    let (y, m, d) = if a.len() == 4 {
        (num(a)?, num(b)?, num(c)?)
    } else if c.len() == 4 {
        (num(c)?, num(b)?, num(a)?)
    } else {
        return Err(InvalidInput);
    };
    Date::new(
        y,
        i8::try_from(m).map_err(|_| InvalidInput)?,
        i8::try_from(d).map_err(|_| InvalidInput)?,
    )
    .map(Some)
    .map_err(|_| InvalidInput)
}

/// « 03/12/2026 ».
pub fn format_date(d: Date) -> String {
    d.strftime("%d/%m/%Y").to_string()
}

fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 * 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// Texte saisi nettoyé : `None` si vide.
pub fn non_empty(raw: &str) -> Option<String> {
    let t = raw.trim();
    (!t.is_empty()).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn amounts() {
        assert_eq!(parse_amount("89,90"), Ok(Some(8990)));
        assert_eq!(parse_amount(" 1 234.5 € "), Ok(Some(123450)));
        assert_eq!(parse_amount("12"), Ok(Some(1200)));
        assert_eq!(parse_amount(",5"), Ok(Some(50)));
        assert_eq!(parse_amount(""), Ok(None));
        assert_eq!(parse_amount("12,345"), Err(InvalidInput));
        assert_eq!(parse_amount("douze"), Err(InvalidInput));
        assert_eq!(parse_amount(","), Err(InvalidInput));
        assert_eq!(format_amount(123450), "1\u{a0}234,50 €");
        assert_eq!(format_amount(-5), "-0,05 €");
        assert_eq!(amount_for_input(123450), "1234,50");
        assert_eq!(parse_amount(&amount_for_input(-1999)), Ok(Some(-1999)));
    }

    #[test]
    fn kilometres() {
        assert_eq!(parse_km("123 456"), Ok(Some(123_456)));
        assert_eq!(parse_km("98000 km"), Ok(Some(98_000)));
        assert_eq!(parse_km(""), Ok(None));
        assert_eq!(parse_km("-3"), Err(InvalidInput));
        assert_eq!(format_km(1_234_567), "1\u{a0}234\u{a0}567");
        assert_eq!(format_km(999), "999");
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("03/12/2026"), Ok(Some(date(2026, 12, 3))));
        assert_eq!(parse_date("3.2.2024"), Ok(Some(date(2024, 2, 3))));
        assert_eq!(parse_date("2026-12-03"), Ok(Some(date(2026, 12, 3))));
        assert_eq!(parse_date(""), Ok(None));
        assert_eq!(parse_date("31/02/2026"), Err(InvalidInput));
        assert_eq!(parse_date("03/12/26"), Err(InvalidInput));
        assert_eq!(format_date(date(2026, 1, 5)), "05/01/2026");
    }
}
