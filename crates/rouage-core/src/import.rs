//! Lecture d'un historique tenu dans une autre application : Fuelio, Drivvo, Simply Auto, ou
//! n'importe quel tableau CSV dont une ligne donne les titres des colonnes.
//!
//! Ces applications changent leurs titres selon la langue et la version : les colonnes sont donc
//! reconnues par mots-clés, montrées à l'utilisateur, et modifiables pour un tableau simple. Rien
//! n'est enregistré ici ; [`Source::read`] rend des lignes prêtes à vérifier.

use std::collections::HashMap;

use jiff::civil::Date;

use crate::{Cents, ExpenseCategory, FuelUnit, ItemCategory, Km, MaintenanceKind, fold};

const US_GALLON: f64 = 3.785_411_784;
const UK_GALLON: f64 = 4.546_09;

/// Application d'où vient le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum App {
    Fuelio,
    Drivvo,
    SimplyAuto,
}

/// Ce que contient une colonne. L'ordre est celui de la liste proposée à l'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Ignored,
    Date,
    Km,
    Quantity,
    Total,
    UnitPrice,
    /// Plein complet (oui/non).
    Full,
    /// Plein partiel (oui/non), l'inverse.
    Partial,
    /// Station, garage ou lieu.
    Place,
    /// Libellé : ce qui a été fait ou acheté.
    Title,
    /// Type ou catégorie, éventuellement un numéro.
    Kind,
    Notes,
    Vehicle,
    Day,
    Month,
    Year,
}

impl Role {
    pub const ALL: [Role; 16] = [
        Self::Ignored,
        Self::Date,
        Self::Km,
        Self::Quantity,
        Self::Total,
        Self::UnitPrice,
        Self::Full,
        Self::Partial,
        Self::Place,
        Self::Title,
        Self::Kind,
        Self::Notes,
        Self::Vehicle,
        Self::Day,
        Self::Month,
        Self::Year,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Ignored)
    }

    /// Rôle probable d'une colonne d'après son titre.
    fn guess(header: &str) -> Self {
        let h = fold(header).replace("(optional)", "");
        let h = h.trim();
        let has = |words: &[&str]| words.iter().any(|w| h.contains(w));
        match h {
            "data" | "date" | "fecha" | "datum" => return Self::Date,
            "day" | "jour" => return Self::Day,
            "month" | "mois" => return Self::Month,
            "year" | "annee" => return Self::Year,
            "costtypeid" | "record type" | "type" | "categorie" | "category" => return Self::Kind,
            "costtitle" | "record desc" => return Self::Title,
            "km" | "odo" => return Self::Km,
            "full" | "plein" => return Self::Full,
            _ => {}
        }
        if has(&[
            "100",
            "stationid",
            "uniqueid",
            "eff",
            "fueltype",
            "tank number",
            "distance",
        ]) {
            Self::Ignored
        } else if has(&["partial", "partiel"]) {
            Self::Partial
        } else if has(&["full", "complet", "completo", "cheio", "lleno"]) {
            Self::Full
        } else if h.starts_with("date") {
            Self::Date
        } else if h.starts_with("odo") || has(&["compteur", "kilometr", "mileage", "hodometr"]) {
            Self::Km
        } else if has(&[
            "volumeprice",
            "price /",
            "price/",
            "price per",
            "unit price",
            "prix /",
            "prix/",
            "prix au",
            "prix unit",
            "/ l",
            "/l",
            "/ gal",
            "/gal",
            "/ kwh",
            "/kwh",
        ]) {
            Self::UnitPrice
        } else if has(&[
            "volume", "qty", "quantit", "litre", "liter", "litro", "gallon", "kwh",
        ]) {
            Self::Quantity
        } else if has(&["vehic", "voiture", "veicul"]) || h == "car" {
            Self::Vehicle
        } else if has(&[
            "total", "cost", "cout", "montant", "amount", "price", "prix", "valor", "custo",
        ]) {
            Self::Total
        } else if has(&[
            "station",
            "posto",
            "garage",
            "fournisseur",
            "lieu",
            "place",
            "city",
        ]) {
            Self::Place
        } else if has(&["note", "comment", "remarque", "observ", "detail"]) {
            Self::Notes
        } else if has(&[
            "libelle",
            "descri",
            "title",
            "titre",
            "service",
            "expense",
            "depense",
            "despesa",
            "servic",
            "motif",
            "reason",
            "designation",
            "intervention",
        ]) {
            Self::Title
        } else {
            Self::Ignored
        }
    }
}

/// Ce que décrivent les lignes d'un tableau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TableKind {
    Fuel,
    Maintenance,
    Costs,
    /// À décider ligne par ligne.
    Mixed,
}

#[derive(Debug, Clone)]
struct Table {
    kind: TableKind,
    header: Vec<String>,
    roles: Vec<Role>,
    /// Numéro de ligne dans le fichier et cellules.
    rows: Vec<(usize, Vec<String>)>,
}

/// Une colonne, pour vérifier ou changer son rôle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub header: String,
    /// Première valeur non vide.
    pub sample: String,
    pub role: Role,
}

/// Fichier lu, avant interprétation des lignes.
#[derive(Debug, Clone)]
pub struct Source {
    pub app: Option<App>,
    tables: Vec<Table>,
    /// Nom du véhicule donné une fois pour tout le fichier (Fuelio).
    vehicle: Option<String>,
    /// Catégories de frais numérotées (Fuelio).
    categories: HashMap<String, String>,
    /// Distances en miles ; `None` : le fichier ne le dit pas.
    pub miles: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    /// Ce n'est pas du texte (classeur Excel, archive…).
    NotText,
    /// Aucune ligne sous les titres.
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Fuel {
        /// Litres ou kWh.
        quantity: f64,
        unit: FuelUnit,
        price: Option<Cents>,
        full: bool,
        station: Option<String>,
    },
    Maintenance {
        kind: MaintenanceKind,
        category: ItemCategory,
        title: String,
        price: Option<Cents>,
        garage: Option<String>,
        notes: Option<String>,
    },
    Expense {
        category: ExpenseCategory,
        amount: Cents,
        notes: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Ligne du fichier, à partir de 1.
    pub line: usize,
    /// Rang dans [`Plan::vehicles`].
    pub vehicle: usize,
    pub date: Date,
    pub km: Option<Km>,
    pub data: Data,
}

/// Pourquoi une ligne n'est pas reprise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    BadDate,
    NoKm,
    NoQuantity,
    /// Ni montant, ni libellé.
    Nothing,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Noms trouvés dans le fichier ; un nom vide si le fichier n'en donne pas.
    pub vehicles: Vec<String>,
    /// Dans l'ordre des dates.
    pub rows: Vec<Row>,
    pub skipped: Vec<(usize, Skip)>,
}

// ---------------------------------------------------------------------------------------------
// Lecture du texte

/// UTF-8, UTF-16 (avec marque d'ordre) ou, à défaut, Windows-1252.
fn decode(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return Some(String::from_utf8_lossy(rest).into_owned());
    }
    let utf16 = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| read(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return Some(utf16(rest, u16::from_le_bytes));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return Some(utf16(rest, u16::from_be_bytes));
    }
    // Un octet nul : fichier binaire (un classeur Excel est une archive).
    if bytes.contains(&0) {
        return None;
    }
    Some(match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // Lettres accentuées communes à Latin-1 et Windows-1252, et le signe euro.
        Err(_) => bytes
            .iter()
            .map(|&b| if b == 0x80 { '€' } else { char::from(b) })
            .collect(),
    })
}

/// Séparateur le plus présent hors des guillemets, sur les premières lignes.
fn delimiter(text: &str) -> char {
    let mut counts = [(';', 0), ('\t', 0), (',', 0)];
    let mut quoted = false;
    for c in text.chars().take(4_000) {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted {
            for (d, n) in &mut counts {
                *n += usize::from(c == *d);
            }
        }
    }
    // À égalité, le premier : une virgule peut être décimale, un point-virgule non.
    let best = counts.iter().map(|c| c.1).max().unwrap_or(0);
    counts.iter().find(|c| c.1 == best).map_or(',', |c| c.0)
}

/// Lignes non vides et leur numéro ; une cellule entre guillemets peut contenir des sauts de ligne.
fn cells(text: &str) -> Vec<(usize, Vec<String>)> {
    let sep = delimiter(text);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let (mut quoted, mut line, mut start) = (false, 1, 1);
    let mut chars = text.chars().peekable();
    let mut end = |row: &mut Vec<String>, cell: &mut String, start: usize| {
        row.push(std::mem::take(cell).trim().to_string());
        let row = std::mem::take(row);
        if row.iter().any(|c| !c.is_empty()) {
            rows.push((start, row));
        }
    };
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if quoted => cell.push(c),
            c if c == sep => row.push(std::mem::take(&mut cell).trim().to_string()),
            '\r' => {}
            '\n' => {
                end(&mut row, &mut cell, start);
                start = line;
            }
            c => cell.push(c),
        }
    }
    end(&mut row, &mut cell, start);
    rows
}

/// Titre d'une partie du fichier : `## Log` (Fuelio) ou `##Refuelling` (Drivvo).
fn section_title(row: &[String]) -> Option<String> {
    let first = row.first()?.strip_prefix("##")?;
    row[1..]
        .iter()
        .all(String::is_empty)
        .then(|| fold(first).trim().to_string())
}

fn roles_of(header: &[String]) -> Vec<Role> {
    let mut seen: Vec<Role> = Vec::new();
    header
        .iter()
        .map(|h| {
            let role = Role::guess(h);
            // Deux colonnes ne peuvent pas avoir le même rôle : la première l'emporte.
            if role != Role::Ignored && seen.contains(&role) {
                Role::Ignored
            } else {
                seen.push(role);
                role
            }
        })
        .collect()
}

/// Rang de la ligne des titres d'un tableau simple : la première où l'on reconnaît une date et au
/// moins une autre colonne, sinon la première.
fn header_row(rows: &[(usize, Vec<String>)]) -> usize {
    rows.iter()
        .take(20)
        .position(|(_, r)| {
            let roles = roles_of(r);
            let dated = roles.contains(&Role::Date) || roles.contains(&Role::Year);
            dated && roles.iter().filter(|r| **r != Role::Ignored).count() >= 2
        })
        .unwrap_or(0)
}

impl Source {
    pub fn parse(bytes: &[u8]) -> Result<Self, ImportError> {
        let text = decode(bytes).ok_or(ImportError::NotText)?;
        let rows = cells(&text);
        let mut source = Self {
            app: None,
            tables: Vec::new(),
            vehicle: None,
            categories: HashMap::new(),
            miles: None,
        };
        if rows.iter().any(|(_, r)| section_title(r).is_some()) {
            source.read_sections(&rows);
        } else if !rows.is_empty() {
            let at = header_row(&rows);
            source.push(TableKind::Mixed, &rows[at..]);
            let header = &source.tables[0].header;
            let has = |name: &str| header.iter().any(|h| fold(h) == name);
            if has("record type") && has("vehicle id") {
                source.app = Some(App::SimplyAuto);
            }
        }
        source.miles = source.miles.or_else(|| {
            let mut odo = source.tables.iter().flat_map(|t| {
                t.header
                    .iter()
                    .zip(&t.roles)
                    .filter(|(_, r)| **r == Role::Km)
                    .map(|(h, _)| fold(h))
            });
            odo.find_map(|h| {
                if h.contains("mi)") || h.contains("mile") && !h.contains("mileage") {
                    Some(true)
                } else {
                    h.contains("km").then_some(false)
                }
            })
        });
        if source.tables.iter().all(|t| t.rows.is_empty()) {
            return Err(ImportError::Empty);
        }
        Ok(source)
    }

    /// Ajoute un tableau dont la première ligne donne les titres.
    fn push(&mut self, kind: TableKind, rows: &[(usize, Vec<String>)]) {
        if let Some(((_, header), rows)) = rows.split_first() {
            self.tables.push(Table {
                kind,
                roles: roles_of(header),
                header: header.clone(),
                rows: rows.to_vec(),
            });
        }
    }

    fn read_sections(&mut self, rows: &[(usize, Vec<String>)]) {
        let starts: Vec<(usize, String)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, (_, r))| Some((i, section_title(r)?)))
            .collect();
        for (n, (start, title)) in starts.iter().enumerate() {
            let end = starts.get(n + 1).map_or(rows.len(), |s| s.0);
            let body = &rows[start + 1..end];
            let is = |words: &[&str]| words.iter().any(|w| title.contains(w));
            if is(&["costcategor"]) {
                self.app = Some(App::Fuelio);
                for (_, r) in body.iter().skip(1) {
                    if let [id, name, ..] = r.as_slice() {
                        self.categories.insert(id.clone(), name.clone());
                    }
                }
            } else if is(&["vehicle", "veicul", "vehicul"]) {
                self.read_vehicle(body);
            } else if title == "log" {
                self.app = Some(App::Fuelio);
                self.push(TableKind::Fuel, body);
            } else if is(&[
                "refuel",
                "abastec",
                "repost",
                "plein",
                "ravitail",
                "carburant",
            ]) {
                self.app = self.app.or(Some(App::Drivvo));
                self.push(TableKind::Fuel, body);
            } else if is(&["servic", "entretien", "maint"]) {
                self.push(TableKind::Maintenance, body);
            } else if is(&["cost", "expense", "depens", "despesa", "gasto", "frais"]) {
                self.push(TableKind::Costs, body);
            }
            // Autres parties (rappels, trajets, revenus, photos) : pas d'équivalent sûr.
        }
    }

    fn read_vehicle(&mut self, body: &[(usize, Vec<String>)]) {
        let [(_, header), (_, values), ..] = body else {
            return;
        };
        let value = |name: &str| {
            let i = header.iter().position(|h| fold(h) == name)?;
            values.get(i).filter(|v| !v.is_empty())
        };
        self.vehicle = value("name").or_else(|| value("nom")).cloned();
        self.miles = value("distunit").map(|v| v == "1");
    }

    /// Colonnes d'un tableau simple, à vérifier par l'utilisateur ; vide pour les fichiers en
    /// plusieurs parties, dont les titres sont connus.
    pub fn columns(&self) -> Vec<Column> {
        let [t] = self.tables.as_slice() else {
            return Vec::new();
        };
        if t.kind != TableKind::Mixed {
            return Vec::new();
        }
        t.header
            .iter()
            .enumerate()
            .map(|(i, h)| Column {
                header: h.clone(),
                sample: t
                    .rows
                    .iter()
                    .filter_map(|(_, r)| r.get(i))
                    .find(|c| !c.is_empty())
                    .cloned()
                    .unwrap_or_default(),
                role: t.roles.get(i).copied().unwrap_or(Role::Ignored),
            })
            .collect()
    }

    /// Change le rôle d'une colonne ; la colonne qui l'avait est ignorée.
    pub fn set_role(&mut self, column: usize, role: Role) {
        if let Some(t) = self.tables.first_mut()
            && column < t.roles.len()
        {
            for r in &mut t.roles {
                if *r == role {
                    *r = Role::Ignored;
                }
            }
            t.roles[column] = role;
        }
    }

    /// Ordre des dates : `Some(true)` mois d'abord, `Some(false)` jour d'abord, `None` si rien ne
    /// permet de trancher (toutes les dates vont dans les deux sens).
    pub fn month_first(&self) -> Option<bool> {
        for t in &self.tables {
            let Some(i) = t.roles.iter().position(|r| *r == Role::Date) else {
                continue;
            };
            for (_, r) in &t.rows {
                match r.get(i).and_then(|c| date_parts(c)) {
                    Some([a, b, _]) if a > 31 || b > 31 => return Some(false),
                    Some([a, _, _]) if a > 12 => return Some(false),
                    Some([_, b, _]) if b > 12 => return Some(true),
                    _ => {}
                }
            }
        }
        None
    }

    pub fn read(&self, month_first: bool) -> Plan {
        let mut plan = Plan::default();
        for t in &self.tables {
            self.read_table(t, month_first, &mut plan);
        }
        plan.rows.sort_by_key(|r| (r.date, r.km, r.line));
        plan.skipped.sort_by_key(|s| s.0);
        plan
    }

    fn read_table(&self, t: &Table, month_first: bool, plan: &mut Plan) {
        let at = |role| t.roles.iter().position(|r| *r == role);
        let columns: HashMap<usize, usize> = Role::ALL
            .into_iter()
            .filter_map(|r| Some((r.index(), at(r)?)))
            .collect();
        let (unit, factor) = at(Role::Quantity)
            .map(|i| quantity_unit(&t.header[i]))
            .unwrap_or((FuelUnit::Litre, 1.0));
        // Certaines sauvegardes de Simply Auto comptent les mois à partir de zéro.
        let zero_months = at(Role::Month).is_some_and(|i| {
            t.rows
                .iter()
                .any(|(_, r)| r.get(i).is_some_and(|m| m == "0"))
        });
        for (line, cells) in &t.rows {
            let get = |role: Role| -> &str {
                columns
                    .get(&role.index())
                    .and_then(|&i| cells.get(i))
                    .map_or("", |s| s.as_str())
            };
            let date = if columns.contains_key(&Role::Date.index()) {
                parse_date(get(Role::Date), month_first)
            } else {
                let n = |role| get(role).parse::<i16>().ok();
                n(Role::Year)
                    .zip(n(Role::Month))
                    .zip(n(Role::Day))
                    .and_then(|((y, m), d)| {
                        let m = if zero_months { m + 1 } else { m };
                        Date::new(y, i8::try_from(m).ok()?, i8::try_from(d).ok()?).ok()
                    })
            };
            let Some(date) = date else {
                plan.skipped.push((*line, Skip::BadDate));
                continue;
            };
            let km = number(get(Role::Km), true)
                .filter(|k| *k >= 1.0 && *k < 10_000_000.0)
                .map(|k| k.round() as Km);
            let quantity = number(get(Role::Quantity), false).filter(|q| *q > 0.0);
            let amount = number(get(Role::Total), false).map(cents);
            let kind_text = self
                .categories
                .get(get(Role::Kind))
                .map_or(get(Role::Kind), |s| s.as_str());
            let data = match (t.kind, self.app, kind_text) {
                (TableKind::Fuel, ..) | (_, Some(App::SimplyAuto), "0") => {
                    fuel(quantity, km, amount, &get, (unit, factor))
                }
                (TableKind::Mixed, ..) if quantity.is_some() => {
                    fuel(quantity, km, amount, &get, (unit, factor))
                }
                (_, Some(App::SimplyAuto), "3") => Err(Skip::Nothing),
                (kind, app, text) => {
                    // Numéro de Simply Auto : 1 entretien, 2 dépense.
                    let numbered = app == Some(App::SimplyAuto);
                    let certain = kind == TableKind::Maintenance || numbered && text == "1";
                    let text = if text.parse::<u32>().is_ok() {
                        ""
                    } else {
                        text
                    };
                    other(certain, amount, text, &get)
                }
            };
            match data {
                Ok(data) => {
                    let name = match get(Role::Vehicle) {
                        "" => self.vehicle.as_deref().unwrap_or_default(),
                        name => name,
                    };
                    let vehicle = match plan.vehicles.iter().position(|v| v == name) {
                        Some(i) => i,
                        None => {
                            plan.vehicles.push(name.to_string());
                            plan.vehicles.len() - 1
                        }
                    };
                    plan.rows.push(Row {
                        line: *line,
                        vehicle,
                        date,
                        km,
                        data,
                    });
                }
                Err(skip) => plan.skipped.push((*line, skip)),
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Interprétation des lignes

fn fuel<'a>(
    quantity: Option<f64>,
    km: Option<Km>,
    total: Option<Cents>,
    get: &impl Fn(Role) -> &'a str,
    (unit, factor): (FuelUnit, f64),
) -> Result<Data, Skip> {
    let quantity = quantity.ok_or(Skip::NoQuantity)?;
    km.ok_or(Skip::NoKm)?;
    let price = total
        .filter(|t| *t > 0)
        .or_else(|| Some(cents(number(get(Role::UnitPrice), false)? * quantity)));
    Ok(Data::Fuel {
        quantity: (quantity * factor * 1_000.0).round() / 1_000.0,
        unit,
        price,
        full: match (get(Role::Full), get(Role::Partial)) {
            ("", "") => true,
            ("", p) => !yes(p),
            (f, _) => yes(f),
        },
        station: text(get(Role::Place)),
    })
}

fn other<'a>(
    maintenance: bool,
    amount: Option<Cents>,
    kind: &str,
    get: &impl Fn(Role) -> &'a str,
) -> Result<Data, Skip> {
    let title = match (get(Role::Title), kind) {
        ("", k) => k,
        (t, _) => t,
    };
    let notes = get(Role::Notes);
    if title.is_empty() && notes.is_empty() && amount.is_none() {
        return Err(Skip::Nothing);
    }
    let words = fold(&format!("{title} {kind}"));
    let category = item_category(&words);
    let repair = ["repar", "repair", "panne", "conserto"];
    let service = [
        "entretien",
        "revision",
        "vidange",
        "service",
        "mainten",
        "manuten",
        "manten",
        "garage",
        "mecanique",
    ];
    let known = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if maintenance || category.is_some() || known(&repair) || known(&service) {
        return Ok(Data::Maintenance {
            kind: if known(&repair) {
                MaintenanceKind::Repair
            } else {
                MaintenanceKind::Service
            },
            category: category.unwrap_or(ItemCategory::Other),
            title: title.to_string(),
            price: amount.filter(|a| *a > 0),
            garage: text(get(Role::Place)),
            notes: text(notes),
        });
    }
    let parts = [title, notes, get(Role::Place)];
    Ok(Data::Expense {
        category: expense_category(&words),
        amount: amount.filter(|a| *a != 0).ok_or(Skip::Nothing)?,
        notes: parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
    })
}

/// Catégorie d'entretien évoquée par un libellé sans accents ; le plus précis d'abord.
pub fn item_category(words: &str) -> Option<ItemCategory> {
    const WORDS: [(&[&str], ItemCategory); 13] = [
        (&["filtre a huile", "oil filter"], ItemCategory::OilFilter),
        (&["filtre a air", "air filter"], ItemCategory::AirFilter),
        (&["habitacle", "pollen", "cabin"], ItemCategory::CabinFilter),
        (
            &[
                "filtre a carburant",
                "filtre a gasoil",
                "filtre a essence",
                "fuel filter",
            ],
            ItemCategory::FuelFilter,
        ),
        (
            &["liquide de frein", "brake fluid"],
            ItemCategory::BrakeFluid,
        ),
        (
            &["refroidissement", "coolant", "antigel", "antifreeze"],
            ItemCategory::Coolant,
        ),
        (
            &["distribution", "timing belt", "cambelt"],
            ItemCategory::TimingBelt,
        ),
        (&["vidange", "huile", "oil"], ItemCategory::OilChange),
        (&["bougie", "spark"], ItemCategory::SparkPlugs),
        (
            &["frein", "plaquette", "disque", "brake"],
            ItemCategory::Brakes,
        ),
        (&["pneu", "tire", "tyre"], ItemCategory::Tires),
        (&["batterie", "battery"], ItemCategory::Battery),
        (&["filtre"], ItemCategory::Other),
    ];
    // Au début d'un mot : « voile » ne parle pas d'huile (« oil »).
    let starts = |w: &str| {
        words.match_indices(w).any(|(i, _)| {
            words[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphabetic())
        })
    };
    WORDS
        .iter()
        .find(|(list, _)| list.iter().any(|w| starts(w)))
        .map(|(_, c)| *c)
}

fn expense_category(words: &str) -> ExpenseCategory {
    let has = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if has(&["peage", "toll", "autoroute", "pedagio", "peaje"]) {
        ExpenseCategory::Toll
    } else if has(&["parking", "stationnement", "estaciona"]) {
        ExpenseCategory::Parking
    } else if has(&["lavage", "wash", "nettoy", "lavado", "lavagem"]) {
        ExpenseCategory::Wash
    } else if has(&[
        "taxe",
        "tax",
        "impot",
        "vignette",
        "carte grise",
        "registration",
    ]) {
        ExpenseCategory::Tax
    } else if has(&["accessoire", "accessor", "acessor"]) {
        ExpenseCategory::Accessories
    } else {
        ExpenseCategory::Other
    }
}

/// Unité de la colonne des quantités, et facteur vers des litres ou des kWh.
fn quantity_unit(header: &str) -> (FuelUnit, f64) {
    let h = fold(header);
    if h.contains("kwh") {
        (FuelUnit::Kwh, 1.0)
    } else if h.contains("gal") {
        let uk = h.contains("uk") || h.contains("imp");
        (FuelUnit::Litre, if uk { UK_GALLON } else { US_GALLON })
    } else {
        (FuelUnit::Litre, 1.0)
    }
}

fn text(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn yes(s: &str) -> bool {
    matches!(
        fold(s).as_str(),
        "1" | "true" | "yes" | "oui" | "sim" | "si" | "x" | "vrai" | "y" | "o"
    )
}

fn cents(v: f64) -> Cents {
    (v * 100.0).round() as Cents
}

/// Nombre écrit à la française ou à l'anglaise, avec ou sans unité. Avec un seul séparateur, un
/// kilométrage « 123.456 » est en milliers, une quantité « 45.123 » est décimale.
fn number(raw: &str, whole: bool) -> Option<f64> {
    let s: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .collect();
    let last = s.rfind(['.', ',']);
    let several = s.matches(['.', ',']).count() > 1;
    let mixed = s.contains('.') && s.contains(',');
    let thousands = last.is_some_and(|i| s.len() - i == 4) && (whole || several && !mixed);
    let clean: String = s
        .char_indices()
        .filter_map(|(i, c)| match c {
            '.' | ',' if Some(i) == last && !thousands => Some('.'),
            '.' | ',' => None,
            c => Some(c),
        })
        .collect();
    clean.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Les trois nombres d'une date, l'heure éventuelle retirée.
fn date_parts(raw: &str) -> Option<[i16; 3]> {
    let day = raw.trim().split([' ', 'T']).next()?;
    let mut parts = day.split(['/', '-', '.']).map(|p| p.parse::<i16>().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

fn parse_date(raw: &str, month_first: bool) -> Option<Date> {
    let [a, b, c] = date_parts(raw)?;
    let (y, m, d) = if a > 31 {
        (a, b, c)
    } else if month_first {
        (c, a, b)
    } else {
        (c, b, a)
    };
    let y = if y < 100 { y + 2000 } else { y };
    if y < 1900 {
        return None;
    }
    Date::new(y, i8::try_from(m).ok()?, i8::try_from(d).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const FUELIO: &str = r###""## Vehicle"
"Name","Description","DistUnit","FuelUnit","ConsumptionUnit","ImportCSVDateFormat"
"Clio","","0","0","0","yyyy-MM-dd"
"## Log"
"Data","Odo (km)","Fuel (litres)","Full","Price (optional)","l/100km (optional)","latitude (optional)","longitude (optional)","City (optional)","Notes (optional)","Missed","TankNumber","FuelType","VolumePrice","StationID (optional)","ExcludeDistance","UniqueId","TankCalc"
"2026-05-02 18:20","45210.0","41.25","1","74.66","6.1","0.0","0.0","Total Lyon","autoroute","0","1","100","1.81","0","0.0","2","0.0"
"2026-04-11 09:00","44530.0","20","0","","0.0","0.0","0.0","","","0","1","100","1.80","0","0.0","1","0.0"
"## CostCategories"
"CostTypeID","Name","priority","color"
"1","Service","0",""
"4","Péage","0",""
"## Costs"
"CostTitle","Date","Odo","CostTypeID","Notes","Cost","flag","idR","read","RemindOdo","RemindDate"
"Vidange et filtre","2026-03-01","43900","1","Garage du Port","129.9","0","0","1","0","2011-01-01"
"A7","2026-05-02","0","4","","32.5","0","0","1","0","2011-01-01"
"###;

    #[test]
    fn fuelio_backup() {
        let s = Source::parse(FUELIO.as_bytes()).unwrap();
        assert_eq!((s.app, s.miles), (Some(App::Fuelio), Some(false)));
        assert_eq!(s.month_first(), Some(false));
        assert!(s.columns().is_empty());
        let p = s.read(false);
        assert_eq!(p.vehicles, ["Clio"]);
        assert!(p.skipped.is_empty(), "{:?}", p.skipped);
        assert_eq!(p.rows.len(), 4);
        let r = &p.rows[0];
        assert_eq!((r.date, r.km), (date(2026, 3, 1), Some(43_900)));
        assert_eq!(
            r.data,
            Data::Maintenance {
                kind: MaintenanceKind::Service,
                category: ItemCategory::OilChange,
                title: "Vidange et filtre".into(),
                price: Some(12_990),
                garage: None,
                notes: Some("Garage du Port".into()),
            }
        );
        // Sans total : prix au litre.
        assert_eq!(
            p.rows[1].data,
            Data::Fuel {
                quantity: 20.0,
                unit: FuelUnit::Litre,
                price: Some(3_600),
                full: false,
                station: None,
            }
        );
        assert!(p.rows.iter().any(|r| r.data
            == Data::Expense {
                category: ExpenseCategory::Toll,
                amount: 3_250,
                notes: "A7".into(),
            }
            && r.km.is_none()));
        assert!(p.rows.iter().any(|r| matches!(&r.data,
            Data::Fuel { price: Some(7_466), full: true, station: Some(s), .. } if s == "Total Lyon")));
    }

    #[test]
    fn simply_auto_counts_months_from_zero() {
        let csv = "Vehicle ID,Odometer,Qty,Partial Tank,Missed Fill Up,Total Cost,Distance Travelled,Eff,Octane,Fuel Brand,Filling Station,Notes,Day,Month,Year,Receipt Path,Latitude,Longitude,Record Type,Record Desc\n\
            Golf,120000,40,0,0,70,0,0,,,Shell,,15,0,2026,,,,0,\n\
            Moto,8000,,,,55,,,,,Garage,,3,11,2025,,,,1,Oil change\n\
            Golf,120100,,,,12,,,,,,,20,0,2026,,,,2,Car wash\n\
            Golf,120100,,,,,,,,,,,21,0,2026,,,,3,Trip\n";
        let s = Source::parse(csv.as_bytes()).unwrap();
        assert_eq!(s.app, Some(App::SimplyAuto));
        let p = s.read(false);
        assert_eq!(p.vehicles, ["Golf", "Moto"]);
        assert_eq!(p.skipped, [(5, Skip::Nothing)]);
        assert_eq!(p.rows[0].date, date(2025, 12, 3));
        assert_eq!(p.rows[1].date, date(2026, 1, 15));
        assert!(matches!(
            p.rows[2].data,
            Data::Expense {
                category: ExpenseCategory::Wash,
                amount: 1_200,
                ..
            }
        ));
    }

    #[test]
    fn drivvo_sections() {
        let csv = "##Refuelling\n\
            \"Odometer (mi)\",\"Date\",\"Fuel\",\"Price / gallon\",\"Total cost\",\"Volume (gallons)\",\"Full tank\",\"Gas station\"\n\
            \"30,500\",\"03/25/2026 10:00\",\"Gasoline\",\"3.50\",\"35.00\",\"10\",\"Yes\",\"BP\"\n\
            ##Service\n\
            \"Odometer (mi)\",\"Date\",\"Total cost\",\"Type of service\",\"Place\",\"Notes\"\n\
            \"30,600\",\"04/02/2026\",\"$1,250.00\",\"Clutch\",\"Joe's\",\"two\nlines\"\n\
            ##Income\n\"Date\",\"Value\"\n\"04/02/2026\",\"10\"\n";
        let s = Source::parse(csv.as_bytes()).unwrap();
        assert_eq!((s.app, s.miles), (Some(App::Drivvo), Some(true)));
        assert_eq!(s.month_first(), Some(true));
        let p = s.read(true);
        assert_eq!(p.vehicles, [""]);
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0].km, Some(30_500));
        assert!(matches!(&p.rows[0].data,
            Data::Fuel { quantity, price: Some(3_500), full: true, .. } if (*quantity - 37.854).abs() < 1e-9));
        assert!(matches!(&p.rows[1].data,
            Data::Maintenance { price: Some(125_000), title, garage: Some(g), notes: Some(n), .. }
            if title == "Clutch" && g == "Joe's" && n == "two\nlines"));
    }

    #[test]
    fn plain_table_with_a_preamble() {
        let csv = "Mes dépenses 2026;;;\n\nDate;Libellé;Montant;Fournisseur;Kilométrage\n\
            05/03/2026;Plaquettes avant;1 234,50 €;Garage du Centre;61.200\n\
            06/03/2026;Assurance;45;;\n\
            ;Total;1 279,50;;\n";
        // Windows-1252, comme un vieil Excel.
        let bytes: Vec<u8> = csv
            .chars()
            .map(|c| if c == '€' { 0x80 } else { c as u8 })
            .collect();
        let mut s = Source::parse(&bytes).unwrap();
        assert_eq!((s.app, s.month_first()), (None, None));
        let c = s.columns();
        assert_eq!(c[1].header, "Libellé");
        assert_eq!(c[1].sample, "Plaquettes avant");
        assert_eq!(c[3].role, Role::Place);
        let p = s.read(false);
        assert_eq!(p.skipped, [(6, Skip::BadDate)]);
        assert_eq!(
            (p.rows[0].date, p.rows[0].km),
            (date(2026, 3, 5), Some(61_200))
        );
        assert!(matches!(
            p.rows[0].data,
            Data::Maintenance {
                category: ItemCategory::Brakes,
                price: Some(123_450),
                ..
            }
        ));
        s.set_role(0, Role::Ignored);
        assert!(s.read(false).rows.is_empty());
    }

    #[test]
    fn numbers_in_both_styles() {
        for (raw, whole, expected) in [
            ("1 234,50 €", false, 1234.5),
            ("1,234.50", false, 1234.5),
            ("1.234,50", false, 1234.5),
            ("1,234,567", false, 1_234_567.0),
            ("45.123", false, 45.123),
            ("123.456", true, 123_456.0),
            ("123456.0", true, 123_456.0),
            ("123 456 km", true, 123_456.0),
            ("-12", false, -12.0),
        ] {
            assert_eq!(number(raw, whole), Some(expected), "{raw}");
        }
        assert_eq!(number("", false), None);
        assert_eq!(number("abc", false), None);
    }

    #[test]
    fn not_a_table() {
        assert_eq!(
            Source::parse(b"PK\x03\x04\0\0").err(),
            Some(ImportError::NotText)
        );
        assert_eq!(Source::parse(b"").err(), Some(ImportError::Empty));
        assert_eq!(Source::parse(b"Date;Km\n").err(), Some(ImportError::Empty));
    }
}
