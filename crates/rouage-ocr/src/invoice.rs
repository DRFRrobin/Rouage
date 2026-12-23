//! Facture de garage : date, compteur, total, garage et travaux, à partir du texte d'un PDF ou
//! d'une photo. Chaque garage a sa présentation : on cherche des mots repères, et ce qui n'est
//! pas sûr est laissé de côté plutôt que deviné.

use jiff::civil::Date;
use rouage_core::fold;
use rouage_core::import::item_category;
use rouage_core::{Cents, ItemCategory, Km, MaintenanceKind};

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceItem {
    pub category: ItemCategory,
    pub label: String,
    /// Seulement si le montant est toutes taxes comprises.
    pub price: Option<Cents>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Invoice {
    pub date: Option<Date>,
    pub km: Option<Km>,
    /// Toutes taxes comprises.
    pub total: Option<Cents>,
    pub garage: Option<String>,
    pub items: Vec<InvoiceItem>,
}

impl Invoice {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Type d'entretien suggéré par les travaux.
    pub fn kind(&self) -> Option<MaintenanceKind> {
        use ItemCategory as C;
        let any = |list: &[C]| self.items.iter().any(|i| list.contains(&i.category));
        if self.items.is_empty() {
            None
        } else if any(&[C::OilChange, C::OilFilter]) {
            Some(MaintenanceKind::Service)
        } else if self.items.iter().all(|i| i.category == C::Tires) {
            Some(MaintenanceKind::Tires)
        } else {
            Some(MaintenanceKind::Repair)
        }
    }
}

/// Rangée du document, telle quelle et sans accents ni majuscules.
struct Row {
    raw: String,
    low: String,
}

impl Row {
    fn has(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.low.contains(w))
    }
}

const MAX_ITEMS: usize = 20;

/// `garages` : noms du carnet d'adresses, reconnus en priorité.
pub fn parse_invoice(text: &str, garages: &[String], today: Date) -> Invoice {
    let rows: Vec<Row> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| Row {
            raw: l.to_string(),
            low: fold(l),
        })
        .collect();
    let total = total(&rows);
    Invoice {
        date: date(&rows, today),
        km: km(&rows),
        total,
        garage: garage(&rows, garages),
        items: items(&rows, total),
    }
}

/// Corrige ce que la reconnaissance abîme à coup sûr : elle ignore les accents (« Kilom?trage »)
/// et lit souvent le signe € des totaux comme un 6 ou un E collé.
pub(crate) fn repair(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let c: Vec<char> = line.chars().collect();
        let mut fixed: String = c
            .iter()
            .enumerate()
            .map(|(i, &ch)| {
                let letter = |k: Option<&char>| k.is_some_and(|c| c.is_alphabetic());
                let inside = i > 0 && letter(c.get(i - 1)) && letter(c.get(i + 1));
                if ch == '?' && inside { 'e' } else { ch }
            })
            .collect();
        let low = fold(&fixed);
        if low.contains("ttc") || low.contains("payer") || low.contains("total") {
            let tail: Vec<char> = fixed.chars().rev().take(5).collect();
            if let [last, d2, d1, sep, unit] = tail[..]
                && matches!(last, '6' | 'E' | 'C' | 'e')
                && matches!(sep, ',' | '.')
                && [d2, d1, unit].iter().all(char::is_ascii_digit)
            {
                fixed.pop();
                fixed.push_str(" €");
            }
        }
        out.push_str(&fixed);
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Date

const MONTHS: [&str; 12] = [
    "janv", "fevr", "mars", "avr", "mai", "juin", "juil", "aout", "sept", "oct", "nov", "dec",
];

/// Dates d'un texte sans accents, avec leur position : 12/03/2025, 12.03.25, 2025-03-12,
/// 12 mars 2025.
fn dates(low: &str) -> Vec<(usize, Date)> {
    let make = |y: &str, m: i8, d: &str| -> Option<Date> {
        let year: i16 = y.parse().ok()?;
        let year = if y.len() == 2 { 2000 + year } else { year };
        Date::new(year, m, d.parse().ok()?).ok()
    };
    // Nombres et mots, avec leur position.
    let mut tokens: Vec<(usize, &str)> = Vec::new();
    let mut start = 0;
    let class = |c: char| {
        if c.is_ascii_digit() {
            1
        } else if c.is_alphabetic() {
            2
        } else {
            0
        }
    };
    let mut last = 0;
    for (i, c) in low.char_indices() {
        let k = class(c);
        if k != last {
            if last != 0 {
                tokens.push((start, &low[start..i]));
            }
            start = i;
            last = k;
        }
    }
    if last != 0 {
        tokens.push((start, &low[start..]));
    }
    let mut out = Vec::new();
    for w in tokens.windows(3) {
        let [(p, a), (pb, b), (pc, c)] = [w[0], w[1], w[2]];
        let sep1 = &low[p + a.len()..pb];
        let sep2 = &low[pb + b.len()..pc];
        // Un nombre collé à d'autres chiffres par le même séparateur n'est pas une date.
        let tail = &low.as_bytes()[pc + c.len()..];
        let glued = tail.len() > 1
            && matches!(tail[0], b'/' | b'.' | b'-' | b',')
            && tail[1].is_ascii_digit();
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        let found = if b.len() >= 3 && !digits(b) {
            let month = MONTHS.iter().position(|m| b.starts_with(m));
            match month {
                Some(m)
                    if digits(a)
                        && a.len() <= 2
                        && digits(c)
                        && c.len() == 4
                        && sep1.len() <= 2
                        && sep2.trim_start_matches('.').trim().is_empty() =>
                {
                    make(c, m as i8 + 1, a)
                }
                _ => None,
            }
        } else if sep1 == sep2 && matches!(sep1, "/" | "." | "-") && !glued {
            if !(digits(a) && digits(b) && digits(c)) || b.len() > 2 {
                None
            } else if a.len() == 4 && c.len() <= 2 {
                b.parse().ok().and_then(|m| make(a, m, c))
            } else if a.len() <= 2 && matches!(c.len(), 2 | 4) {
                b.parse().ok().and_then(|m| make(c, m, a))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(d) = found {
            out.push((p, d));
        }
    }
    out
}

/// Date de la facture : la mieux introduite, puis la première du document.
fn date(rows: &[Row], today: Date) -> Option<Date> {
    const NOT_THE_INVOICE: [&str; 14] = [
        "echeance",
        "circulation",
        "prochain",
        "naissance",
        "valable",
        "validite",
        "mec",
        "regle",
        "paiement",
        "due date",
        "commande",
        "devis",
        "garantie",
        "a prevoir",
    ];
    let mut best: Option<(i32, Date)> = None;
    for (i, row) in rows.iter().enumerate() {
        for (pos, d) in dates(&row.low) {
            if d > today || d.year() < 1980 {
                continue;
            }
            // Ce qui introduit la date : le début de la rangée, sinon l'en-tête au-dessus.
            let before = &row.low[..pos];
            let before = before.rsplit('\t').take(2).collect::<Vec<_>>().join(" ");
            let above = i.checked_sub(1).map(|j| rows[j].low.as_str());
            let mut score = 0;
            if NOT_THE_INVOICE.iter().any(|w| has_word(&before, w)) {
                score -= 6;
            }
            if has_word(&before, "date") || has_word(&before, "le") || has_word(&before, "du") {
                score += 2;
            }
            if before.contains("factur") || before.contains("invoice") {
                score += 3;
            }
            if score == 0
                && let Some(a) = above
                && has_word(a, "date")
                && dates(a).is_empty()
            {
                score += if a.contains("factur") { 3 } else { 2 };
            }
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, d));
            }
        }
    }
    best.filter(|(s, _)| *s > -4).map(|(_, d)| d)
}

/// `word` au début d'un mot de `text`.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let short = word.len() <= 3;
        let after = text[i + word.len()..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric())
            && (!short || after.is_none_or(|c| !c.is_alphanumeric()))
    })
}

// ---------------------------------------------------------------------------------------------
// Montants

/// Montants avec centimes d'un texte (« 1 234,50 », « 1.234,50 », « 89.90 »), avec leur position.
fn amounts(s: &str) -> Vec<(usize, Cents)> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let digit = |i: usize| c.get(i).is_some_and(|(_, c)| c.is_ascii_digit());
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !digit(i) {
            i += 1;
            continue;
        }
        let start = i;
        let mut value = String::new();
        while digit(i) {
            value.push(c[i].1);
            i += 1;
        }
        // Milliers : exactement trois chiffres après l'espace ou la ponctuation.
        while value.len() <= 9
            && i - start <= 3 + (value.len() / 3) * 4
            && c.get(i)
                .is_some_and(|(_, c)| matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '.' | ',' | '\''))
            && (1..=3).all(|k| digit(i + k))
            && !digit(i + 4)
            && (value.len() <= 3 || value.len().is_multiple_of(3) || i - start > 3)
        {
            for k in 1..=3 {
                value.push(c[i + k].1);
            }
            i += 4;
        }
        let decimals = c.get(i).is_some_and(|(_, c)| matches!(c, ',' | '.'))
            && digit(i + 1)
            && digit(i + 2)
            && !digit(i + 3);
        if !decimals {
            continue;
        }
        let cents = format!("{value}{}{}", c[i + 1].1, c[i + 2].1);
        i += 3;
        let before = start.checked_sub(1).map(|k| c[k].1);
        // Date (12.03.25) ou référence (A12.34) : pas un montant. Un pourcentage non plus.
        let next = c.get(i).map(|(_, c)| *c);
        let glued = matches!(next, Some('.' | ',' | '/' | '-')) && digit(i + 1);
        let percent =
            next == Some('%') || (next == Some(' ') && c.get(i + 1).map(|x| x.1) == Some('%'));
        let reference = before.is_some_and(|b| b.is_alphanumeric() || matches!(b, '/' | '.' | ','));
        if glued || percent || reference {
            continue;
        }
        if let Ok(v) = cents.parse::<Cents>() {
            out.push((c[start].0, v));
        }
    }
    out
}

/// Total toutes taxes comprises.
fn total(rows: &[Row]) -> Option<Cents> {
    // Du plus sûr au plus vague. « Net à payer » vient après : un acompte peut en être déduit.
    const LABELS: [&[&str]; 4] = [
        &["total ttc", "ttc total", "total t.t.c", "total general ttc"],
        &[
            "montant ttc",
            "montant total ttc",
            "total facture",
            "grand total",
        ],
        &[
            "net a payer",
            "total a payer",
            "a payer",
            "amount due",
            "total due",
        ],
        &["ttc", "t.t.c", "total eur", "total :", "total\t"],
    ];
    for labels in LABELS {
        let mut found = None;
        for (i, row) in rows.iter().enumerate() {
            let Some(at) = labels
                .iter()
                .filter_map(|l| row.low.find(l).map(|p| p + l.len()))
                .max()
            else {
                continue;
            };
            let next = || {
                // Libellés en en-tête, montants dessous : même colonne, comptée depuis la droite.
                let below = rows.get(i + 1)?;
                let list = amounts(&below.low);
                let after = row.low[at..].matches('\t').count();
                list.len()
                    .checked_sub(after + 1)
                    .and_then(|k| list.get(k))
                    .map(|a| a.1)
            };
            let after: Vec<Cents> = amounts(&row.low[at..]).iter().map(|a| a.1).collect();
            // Rangée du détail (« P.U. TTC ») : pas un total.
            let header = row.has(&["designation", "description", "libelle", "p.u", "qte"]);
            let value = if header {
                None
            } else if let Some(first) = after.first() {
                Some(*first)
            } else if amounts(&row.low).is_empty() {
                next()
            } else {
                None
            };
            if let Some(v) = value.filter(|v| *v > 0) {
                found = Some(v);
            }
        }
        if found.is_some() {
            return found;
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Compteur

fn km(rows: &[Row]) -> Option<Km> {
    const LABELS: [&str; 6] = [
        "kilometrage",
        "compteur",
        "kms",
        "km",
        "mileage",
        "odometer",
    ];
    const OTHER: [&str; 9] = [
        "prochain",
        "tous les",
        "dans ",
        "garantie",
        "/km",
        "km/h",
        "forfait",
        "deplacement",
        "prevoir",
    ];
    let mut best: Option<(i32, Km)> = None;
    for (i, row) in rows.iter().enumerate() {
        if row.has(&OTHER) {
            continue;
        }
        let Some(label) = LABELS.iter().find(|l| has_word_after_digit(&row.low, l)) else {
            continue;
        };
        let here = whole_numbers(&row.low);
        let strong = label.len() > 3;
        // Le nombre suivi de « km », sinon le premier après le libellé, sinon dessous.
        let with_unit = here.iter().find(|n| n.unit).map(|n| n.value);
        let label_at = row.low.find(label).unwrap_or(0);
        let after = here.iter().find(|n| n.at > label_at).map(|n| n.value);
        let below = || {
            let r = rows.get(i + 1)?;
            // Même colonne que le libellé.
            let column = row.low[..label_at].matches('\t').count();
            let cell = r.low.split('\t').nth(column)?;
            whole_numbers(cell).first().map(|n| n.value)
        };
        let (score, value) = if let Some(v) = with_unit {
            (if strong { 3 } else { 1 }, v)
        } else if let Some(v) = after {
            (2, v)
        } else if let Some(v) = below() {
            (2, v)
        } else {
            continue;
        };
        if (10..2_000_000).contains(&value) && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, value));
        }
    }
    best.map(|(_, v)| v)
}

/// Comme `has_word`, mais « 98010km » compte aussi.
fn has_word_after_digit(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphabetic())
            && text[i + word.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphabetic())
    })
}

struct Whole {
    at: usize,
    value: Km,
    /// Suivi de « km ».
    unit: bool,
}

/// Nombres entiers d'un texte, milliers réunis (« 98 010 », « 98.010 »), hors dates et montants.
fn whole_numbers(s: &str) -> Vec<Whole> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let digit = |i: usize| c.get(i).is_some_and(|(_, c)| c.is_ascii_digit());
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !digit(i) {
            i += 1;
            continue;
        }
        let start = i;
        let mut value = String::new();
        while digit(i) {
            value.push(c[i].1);
            i += 1;
        }
        while value.len() <= 6
            && c.get(i)
                .is_some_and(|(_, c)| matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '.' | ','))
            && (1..=3).all(|k| digit(i + k))
            && !digit(i + 4)
        {
            for k in 1..=3 {
                value.push(c[i + k].1);
            }
            i += 4;
        }
        let joined = |k: Option<&(usize, char)>| {
            k.is_some_and(|(_, c)| matches!(c, '/' | ',' | '.' | '-') || c.is_alphabetic())
        };
        let rest: String = c[i..].iter().map(|x| x.1).take(4).collect();
        let unit = rest.trim_start().starts_with("km");
        // Morceau de date, de montant ou de référence.
        let part = (joined(c.get(i)) && !unit && (digit(i + 1) || c[i].1.is_alphabetic()))
            || start.checked_sub(1).is_some_and(|k| joined(c.get(k)));
        if part {
            continue;
        }
        if let Ok(value) = value.parse() {
            out.push(Whole {
                at: c[start].0,
                value,
                unit,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Garage

fn garage(rows: &[Row], known: &[String]) -> Option<String> {
    let all: String = rows.iter().map(|r| format!(" {} ", r.low)).collect();
    // Le nom le plus long d'abord : « Garage du Centre Auto » avant « Garage du Centre ».
    let mut names: Vec<&String> = known
        .iter()
        .filter(|n| n.trim().chars().count() > 3)
        .collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    if let Some(n) = names.into_iter().find(|n| has_word(&all, fold(n).trim())) {
        return Some(n.clone());
    }
    const TRADES: [&str; 22] = [
        "garage",
        "automobile",
        "carrosserie",
        "pneu",
        "norauto",
        "feu vert",
        "speedy",
        "midas",
        "euromaster",
        "point s",
        "carglass",
        "roady",
        "vulco",
        "first stop",
        "bosch car",
        "ad expert",
        "motrio",
        "eurorepar",
        "autos",
        "auto ",
        "mecanique",
        "motors",
    ];
    for row in rows.iter().take(12) {
        for (raw, low) in row.raw.split('\t').zip(row.low.split('\t')) {
            let len = raw.trim().chars().count();
            let named = TRADES.iter().any(|t| has_word(&format!("{low} "), t));
            // Une adresse, un client ou une phrase n'est pas une enseigne.
            let other = [
                "client", "facture", "rue ", "avenue", "www", "@", "http", "vehicule", ":",
            ]
            .iter()
            .any(|w| low.contains(w));
            if named && !other && (4..=48).contains(&len) {
                return Some(raw.trim().to_string());
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Travaux

fn items(rows: &[Row], total: Option<Cents>) -> Vec<InvoiceItem> {
    const HEADER: [&str; 5] = [
        "designation",
        "description",
        "libelle",
        "prestation",
        "intervention",
    ];
    const END: [&str; 7] = [
        "total ht",
        "total h.t",
        "total ttc",
        "net a payer",
        "montant ttc",
        "sous-total",
        "total tva",
    ];
    const ADVICE: [&str; 9] = [
        "prochain",
        "prevoir",
        "conseil",
        "recommand",
        "pression",
        "controle visuel",
        "usure",
        "garantie",
        "a remplacer",
    ];
    let head = rows
        .iter()
        .position(|r| r.has(&HEADER) && amounts(&r.low).is_empty());
    let first = head.map_or(0, |h| h + 1);
    let last = rows[first..]
        .iter()
        .position(|r| r.has(&END))
        .map_or(rows.len(), |n| first + n);
    let taxes_included = head.is_some_and(|h| {
        let low = &rows[h].low;
        low.contains("ttc") && !has_word(low, "ht") && !low.contains("h.t")
    });
    let mut out = Vec::new();
    let mut sum = 0;
    for row in &rows[first..last] {
        let list = amounts(&row.low);
        let price = list.last().map(|a| a.1);
        sum += price.unwrap_or_default();
        // Sans tableau reconnu, seule une rangée chiffrée est sûrement un travail facturé.
        if out.len() >= MAX_ITEMS || row.has(&ADVICE) || (head.is_none() && price.is_none()) {
            continue;
        }
        let cells = row.raw.split('\t').zip(row.low.split('\t'));
        let Some((label, category)) = cells
            .filter_map(|(raw, low)| Some((raw, item_category(low)?)))
            .next()
        else {
            continue;
        };
        out.push(InvoiceItem {
            category,
            label: clean_label(label),
            price,
        });
    }
    // Montants hors taxes : leur somme contredirait le total payé.
    if !taxes_included && Some(sum) != total {
        for i in &mut out {
            i.price = None;
        }
    }
    out
}

/// Libellé sans les montants ni la quantité restés collés à la fin.
fn clean_label(raw: &str) -> String {
    let cut = amounts(raw).first().map_or(raw.len(), |a| a.0);
    let label = raw[..cut]
        .trim()
        .trim_start_matches(['-', '•', '*', '·', ' '])
        .trim_end_matches([':', '-', ' ']);
    label.chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date as day;

    fn read(text: &str) -> Invoice {
        parse_invoice(text, &["Garage du Centre".into()], day(2026, 12, 23))
    }

    #[test]
    fn classic_invoice() {
        let i = read(
            "GARAGE DU CENTRE\tFACTURE N° 2025-0342
12 rue de la Gare\tDate : 14/03/2025
69000 Lyon\tÉchéance : 13/04/2025
Client : M. Durand
Véhicule : Renault Clio\tImmat. AB-123-CD\tKilométrage : 98 010 km
1re mise en circulation : 15/06/2019
Désignation\tQté\tP.U. HT\tMontant HT
Vidange moteur 5W30\t4,5\t12,00\t54,00
Filtre à huile\t1\t14,50\t14,50
Plaquettes de frein avant\t1\t62,00\t62,00
Main d'œuvre\t1,5\t65,00\t97,50
Total HT\t228,00
TVA 20,00 %\t45,60
Total TTC\t273,60 €
Prochaine vidange à 113 010 km ou le 14/03/2026",
        );
        assert_eq!(i.date, Some(day(2025, 3, 14)));
        assert_eq!(i.km, Some(98_010));
        assert_eq!(i.total, Some(27_360));
        assert_eq!(i.garage.as_deref(), Some("Garage du Centre"));
        assert_eq!(i.kind(), Some(MaintenanceKind::Service));
        let labels: Vec<_> = i
            .items
            .iter()
            .map(|x| (x.category, x.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                (ItemCategory::OilChange, "Vidange moteur 5W30"),
                (ItemCategory::OilFilter, "Filtre à huile"),
                (ItemCategory::Brakes, "Plaquettes de frein avant"),
            ]
        );
        // Montants hors taxes : non repris.
        assert!(i.items.iter().all(|x| x.price.is_none()));
    }

    #[test]
    fn headers_above_the_values() {
        let i = read(
            "NORAUTO Bordeaux Lac
N° facture\tDate\tKilométrage
F1234567\t2 avril 2024\t45.200
Libellé\tQuantité\tPrix TTC
Pneu Michelin 205/55 R16\t2\t189,80
Montage et équilibrage pneu\t2\t35,00
Total HT\tTVA\tTotal TTC
187,33\t37,47\t224,80",
        );
        assert_eq!(i.date, Some(day(2024, 4, 2)));
        assert_eq!(i.km, Some(45_200));
        assert_eq!(i.total, Some(22_480));
        assert_eq!(i.garage.as_deref(), Some("NORAUTO Bordeaux Lac"));
        assert_eq!(i.kind(), Some(MaintenanceKind::Tires));
        assert_eq!(i.items[0].price, Some(18_980));
        assert_eq!(i.items[0].label, "Pneu Michelin 205/55 R16");
    }

    #[test]
    fn a_deposit_does_not_hide_the_total() {
        let i = read("Total TTC 1 250,00 €\nAcompte 250,00\nNet à payer 1 000,00 €");
        assert_eq!(i.total, Some(125_000));
        assert_eq!(read("Net à payer : 89,90 €").total, Some(8_990));
        assert_eq!(
            read("Total HT 100,00\tTotal TTC 120,00").total,
            Some(12_000)
        );
    }

    #[test]
    fn unsure_values_are_left_out() {
        let i = read(
            "Bonjour,\nVeuillez trouver nos conditions générales.\nDate d'échéance 01/02/2025\n\
             Garantie 24 mois ou 40 000 km\nVersion 12.03.45.67",
        );
        assert!(i.is_empty(), "{i:?}");
        assert!(read("").is_empty());
        // Une date à venir est une échéance, pas la facture.
        assert_eq!(read("Lyon, le 01/02/2027").date, None);
    }

    #[test]
    fn misread_accents_and_euro_signs() {
        assert_eq!(
            repair("Kilom?trage\t87.456\nTotal TTC\t837.006\nN? 12 ?\nTotal 12"),
            "Kilometrage\t87.456\nTotal TTC\t837.00 €\nN? 12 ?\nTotal 12\n"
        );
    }

    #[test]
    fn numbers() {
        let a = |s| amounts(s).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(a("1 234,50 € 89.90 1.234,56"), [123_450, 8_990, 123_456]);
        assert_eq!(a("12.03.25 20,00 % REF12,50 5W30 4,5"), Vec::<Cents>::new());
        assert_eq!(a("2\t189,80\t379,60"), [18_980, 37_960]);
        let d = |s| dates(s).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(d("le 3 fevrier 2025"), [day(2025, 2, 3)]);
        assert_eq!(d("2025-03-12 12.03.25"), [day(2025, 3, 12); 2]);
        assert_eq!(d("99/99/2025 04 72 00 11 22"), Vec::<Date>::new());
    }
}
