//! Mise en page PDF simple : un en-tête, des blocs d'informations et des tableaux, en A4, avec
//! les polices de l'application (Inter) embarquées. Le texte arrive déjà traduit et formaté.

use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};

const REGULAR: &[u8] = include_bytes!("../ui/fonts/Inter-400.ttf");
const BOLD: &[u8] = include_bytes!("../ui/fonts/Inter-600.ttf");

const PAGE_W: f32 = 595.0;
const PAGE_H: f32 = 842.0;
const MARGIN: f32 = 48.0;
const BODY: f32 = 9.0;
const ROW_H: f32 = 17.0;

const INK: (u8, u8, u8) = (0x1F, 0x23, 0x29);
const MUTED: (u8, u8, u8) = (0x6B, 0x70, 0x78);
const LINE: (u8, u8, u8) = (0xDD, 0xD8, 0xD2);
const ACCENT: (u8, u8, u8) = (0xC8, 0x44, 0x2E);
const CHROME: (u8, u8, u8) = (0xF3, 0xF0, 0xEC);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
}

pub struct Column {
    pub title: String,
    /// Part de la largeur utile.
    pub width: f32,
    pub align: Align,
}

pub struct Table {
    pub title: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    /// Ligne de total en pied (vide : aucune).
    pub footer: Vec<String>,
    /// Texte affiché quand il n'y a aucune ligne.
    pub empty: String,
}

pub struct Report {
    pub title: String,
    pub subtitle: String,
    /// Couples libellé / valeur sous le titre.
    pub facts: Vec<(String, String)>,
    pub tables: Vec<Table>,
    /// Pied de page (gauche) ; le numéro de page est ajouté à droite.
    pub footer: String,
    /// « Page {} sur {} » déjà traduit, avec deux `{}`.
    pub page_label: String,
}

struct Fonts {
    regular: Font,
    bold: Font,
}

/// Glyphes d'un texte, avec leur avance (en em). Pas de crénage : suffisant pour des tableaux
/// en alphabet latin, et sans moteur de mise en forme à embarquer.
fn glyphs(data: &[u8], text: &str) -> Vec<KrillaGlyph> {
    let Ok(font) = skrifa::FontRef::new(data) else {
        return Vec::new();
    };
    let charmap = font.charmap();
    let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let upem = f32::from(
        font.metrics(Size::unscaled(), LocationRef::default())
            .units_per_em,
    )
    .max(1.0);
    text.char_indices()
        .map(|(i, c)| {
            let gid = charmap.map(c).unwrap_or_default();
            KrillaGlyph {
                glyph_id: GlyphId::new(gid.to_u32()),
                text_range: i..i + c.len_utf8(),
                x_advance: metrics.advance_width(gid).unwrap_or(0.0) / upem,
                x_offset: 0.0,
                y_offset: 0.0,
                y_advance: 0.0,
                location: None,
            }
        })
        .collect()
}

fn data(bold: bool) -> &'static [u8] {
    if bold { BOLD } else { REGULAR }
}

impl Fonts {
    fn load() -> Option<Self> {
        Some(Self {
            regular: Font::new(REGULAR.to_vec().into(), 0)?,
            bold: Font::new(BOLD.to_vec().into(), 0)?,
        })
    }

    fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        glyphs(data(bold), text)
            .iter()
            .map(|g| g.x_advance)
            .sum::<f32>()
            * size
    }

    /// Coupe le texte pour qu'il tienne dans `max` (points), avec « … ».
    fn fit(&self, text: &str, size: f32, bold: bool, max: f32) -> String {
        if self.width(text, size, bold) <= max {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(&candidate, size, bold) <= max {
                return candidate;
            }
        }
        String::new()
    }
}

fn fill(color: (u8, u8, u8)) -> Option<Fill> {
    Some(Fill {
        paint: rgb::Color::new(color.0, color.1, color.2).into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    })
}

fn rect(s: &mut Surface<'_>, x: f32, y: f32, w: f32, h: f32, color: (u8, u8, u8)) {
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, y + h);
    pb.line_to(x, y + h);
    pb.close();
    if let Some(path) = pb.finish() {
        s.set_fill(fill(color));
        s.draw_path(&path);
    }
}

/// Un texte à la position de sa ligne de base.
struct Text<'a> {
    x: f32,
    y: f32,
    size: f32,
    bold: bool,
    color: (u8, u8, u8),
    text: &'a str,
}

fn text(s: &mut Surface<'_>, f: &Fonts, t: Text<'_>) {
    if t.text.is_empty() {
        return;
    }
    s.set_fill(fill(t.color));
    let font = if t.bold { &f.bold } else { &f.regular };
    let g = glyphs(data(t.bold), t.text);
    s.draw_glyphs(
        Point::from_xy(t.x, t.y),
        &g,
        font.clone(),
        t.text,
        t.size,
        false,
    );
}

/// Une ligne de tableau mise en page (cellules déjà ajustées).
enum Block {
    Heading(String),
    Header(Vec<String>),
    Row(Vec<String>),
    Footer(Vec<String>),
    Empty(String),
    Gap,
}

/// Rend le rapport en PDF.
pub fn render(r: &Report) -> Result<Vec<u8>, String> {
    let fonts = Fonts::load().ok_or("police illisible")?;
    let width = PAGE_W - 2.0 * MARGIN;

    // Mise en page en blocs, puis répartition sur les pages.
    let mut blocks: Vec<(Block, Option<usize>)> = Vec::new();
    for (ti, t) in r.tables.iter().enumerate() {
        blocks.push((Block::Heading(t.title.clone()), Some(ti)));
        if t.rows.is_empty() {
            blocks.push((Block::Empty(t.empty.clone()), Some(ti)));
        } else {
            blocks.push((
                Block::Header(t.columns.iter().map(|c| c.title.clone()).collect()),
                Some(ti),
            ));
            for row in &t.rows {
                blocks.push((Block::Row(row.clone()), Some(ti)));
            }
            if !t.footer.is_empty() {
                blocks.push((Block::Footer(t.footer.clone()), Some(ti)));
            }
        }
        blocks.push((Block::Gap, None));
    }

    let mut pages: Vec<Vec<usize>> = vec![Vec::new()];
    // Première page : titre et faits.
    let facts_rows = r.facts.len().div_ceil(2) as f32;
    let first_top = MARGIN + 62.0 + facts_rows * 30.0 + 10.0;
    let bottom = PAGE_H - MARGIN - 20.0;
    let mut y = first_top;
    for (i, (b, _)) in blocks.iter().enumerate() {
        let h = block_height(b);
        // Un titre de tableau ne reste pas seul en bas de page.
        let needed = if matches!(b, Block::Heading(_)) {
            h + 2.0 * ROW_H
        } else {
            h
        };
        if y + needed > bottom && !pages.last().is_some_and(Vec::is_empty) {
            pages.push(Vec::new());
            y = MARGIN;
            // En haut d'une nouvelle page, on reprend l'en-tête du tableau en cours.
            if let (Block::Row(_) | Block::Footer(_), Some(ti)) = (b, blocks[i].1) {
                if let Some(p) = pages.last_mut() {
                    p.push(usize::MAX - ti);
                }
                y += ROW_H + 6.0;
            }
        }
        if matches!(b, Block::Gap) && y == MARGIN {
            continue;
        }
        if let Some(p) = pages.last_mut() {
            p.push(i);
        }
        y += h;
    }

    let mut doc = Document::new();
    let total = pages.len();
    for (pi, page_blocks) in pages.iter().enumerate() {
        let settings = PageSettings::from_wh(PAGE_W, PAGE_H).ok_or("format de page")?;
        let mut page = doc.start_page_with(settings);
        let mut s = page.surface();
        let mut y = MARGIN;
        if pi == 0 {
            rect(&mut s, MARGIN, y, 36.0, 4.0, ACCENT);
            y += 30.0;
            text(
                &mut s,
                &fonts,
                Text {
                    x: MARGIN,
                    y,
                    size: 20.0,
                    bold: true,
                    color: INK,
                    text: &r.title,
                },
            );
            y += 18.0;
            text(
                &mut s,
                &fonts,
                Text {
                    x: MARGIN,
                    y,
                    size: 10.0,
                    bold: false,
                    color: MUTED,
                    text: &r.subtitle,
                },
            );
            y += 14.0;
            for pair in r.facts.chunks(2) {
                y += 12.0;
                for (k, (label, value)) in pair.iter().enumerate() {
                    let x = MARGIN + k as f32 * width / 2.0;
                    text(
                        &mut s,
                        &fonts,
                        Text {
                            x,
                            y,
                            size: 7.5,
                            bold: false,
                            color: MUTED,
                            text: &label.to_uppercase(),
                        },
                    );
                    let v = fonts.fit(value, 10.5, true, width / 2.0 - 12.0);
                    text(
                        &mut s,
                        &fonts,
                        Text {
                            x,
                            y: y + 13.0,
                            size: 10.5,
                            bold: true,
                            color: INK,
                            text: &v,
                        },
                    );
                }
                y += 18.0;
            }
            y = first_top;
        }
        for &bi in page_blocks {
            if bi > blocks.len() {
                // En-tête répété d'un tableau coupé.
                let t = &r.tables[usize::MAX - bi];
                let cells: Vec<String> = t.columns.iter().map(|c| c.title.clone()).collect();
                draw_cells(&mut s, &fonts, t, &cells, y, CellStyle::Header);
                y += ROW_H + 6.0;
                continue;
            }
            let (b, ti) = &blocks[bi];
            let t = ti.map(|i| &r.tables[i]);
            match (b, t) {
                (Block::Heading(title), _) => {
                    y += 12.0;
                    text(
                        &mut s,
                        &fonts,
                        Text {
                            x: MARGIN,
                            y,
                            size: 12.0,
                            bold: true,
                            color: INK,
                            text: title,
                        },
                    );
                    y += 10.0;
                }
                (Block::Header(cells), Some(t)) => {
                    draw_cells(&mut s, &fonts, t, cells, y, CellStyle::Header);
                    y += ROW_H + 6.0;
                }
                (Block::Row(cells), Some(t)) => {
                    draw_cells(&mut s, &fonts, t, cells, y, CellStyle::Body);
                    y += ROW_H;
                }
                (Block::Footer(cells), Some(t)) => {
                    draw_cells(&mut s, &fonts, t, cells, y, CellStyle::Footer);
                    y += ROW_H + 4.0;
                }
                (Block::Empty(msg), _) => {
                    text(
                        &mut s,
                        &fonts,
                        Text {
                            x: MARGIN,
                            y: y + 12.0,
                            size: BODY,
                            bold: false,
                            color: MUTED,
                            text: msg,
                        },
                    );
                    y += ROW_H;
                }
                _ => y += block_height(b),
            }
        }
        // Pied de page.
        let fy = PAGE_H - MARGIN + 14.0;
        rect(&mut s, MARGIN, fy - 12.0, width, 0.6, LINE);
        text(
            &mut s,
            &fonts,
            Text {
                x: MARGIN,
                y: fy,
                size: 7.5,
                bold: false,
                color: MUTED,
                text: &r.footer,
            },
        );
        let n = r
            .page_label
            .replacen("{}", &(pi + 1).to_string(), 1)
            .replacen("{}", &total.to_string(), 1);
        let w = fonts.width(&n, 7.5, false);
        text(
            &mut s,
            &fonts,
            Text {
                x: MARGIN + width - w,
                y: fy,
                size: 7.5,
                bold: false,
                color: MUTED,
                text: &n,
            },
        );
        s.finish();
        page.finish();
    }
    doc.finish().map_err(|e| format!("{e:?}"))
}

fn block_height(b: &Block) -> f32 {
    match b {
        Block::Heading(_) => 22.0,
        Block::Header(_) => ROW_H + 6.0,
        Block::Row(_) => ROW_H,
        Block::Footer(_) => ROW_H + 4.0,
        Block::Empty(_) => ROW_H,
        Block::Gap => 10.0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellStyle {
    Header,
    Body,
    Footer,
}

fn draw_cells(
    s: &mut Surface<'_>,
    f: &Fonts,
    t: &Table,
    cells: &[String],
    y: f32,
    style: CellStyle,
) {
    let width = PAGE_W - 2.0 * MARGIN;
    let total: f32 = t.columns.iter().map(|c| c.width).sum::<f32>().max(0.01);
    match style {
        CellStyle::Header => rect(s, MARGIN, y + 2.0, width, ROW_H + 2.0, CHROME),
        CellStyle::Body => rect(s, MARGIN, y + ROW_H - 0.5, width, 0.5, LINE),
        CellStyle::Footer => rect(s, MARGIN, y + 1.0, width, 0.8, INK),
    }
    let (size, bold, color) = match style {
        CellStyle::Header => (7.5, true, MUTED),
        CellStyle::Body => (BODY, false, INK),
        CellStyle::Footer => (BODY, true, INK),
    };
    let pad = 5.0;
    let mut x = MARGIN;
    for (c, cell) in t.columns.iter().zip(cells) {
        let w = width * c.width / total;
        let label = if style == CellStyle::Header {
            cell.to_uppercase()
        } else {
            cell.clone()
        };
        let fitted = f.fit(&label, size, bold, w - 2.0 * pad);
        let tx = match c.align {
            Align::Left => x + pad,
            Align::Right => x + w - pad - f.width(&fitted, size, bold),
        };
        text(
            s,
            f,
            Text {
                x: tx,
                y: y + 13.0,
                size,
                bold,
                color,
                text: &fitted,
            },
        );
        x += w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: usize) -> Table {
        Table {
            title: "Entretiens".into(),
            columns: vec![
                Column { title: "Date".into(), width: 1.0, align: Align::Left },
                Column { title: "Intervention".into(), width: 4.0, align: Align::Left },
                Column { title: "Montant".into(), width: 1.2, align: Align::Right },
            ],
            rows: (0..rows)
                .map(|i| {
                    vec![
                        format!("{:02}/03/2024", i % 28 + 1),
                        "Révision · Vidange, Filtre à huile (Huile 5W30), plaquettes avant, très longue description".into(),
                        "189,50 €".into(),
                    ]
                })
                .collect(),
            footer: vec!["Total".into(), String::new(), "1 234,00 €".into()],
            empty: "Aucun".into(),
        }
    }

    #[test]
    fn renders_a_multi_page_report() {
        let r = Report {
            title: "Clio de Julie".into(),
            subtitle: "Carnet du véhicule".into(),
            facts: vec![
                ("Immatriculation".into(), "AB-123-CD".into()),
                ("Kilométrage actuel".into(), "98 010 km".into()),
                ("Numéro VIN".into(), "VF1RFB00X12345678".into()),
            ],
            tables: vec![table(70), table(0)],
            footer: "Clio de Julie · Rouage".into(),
            page_label: "Page {} sur {}".into(),
        };
        let bytes = render(&r).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        if let Ok(path) = std::env::var("ROUAGE_PDF_OUT") {
            std::fs::write(path, &bytes).unwrap();
        }
    }

    #[test]
    fn long_text_is_cut_to_fit() {
        let f = Fonts::load().unwrap();
        let cut = f.fit(
            "Une intervention très longue qui ne tient pas",
            9.0,
            false,
            60.0,
        );
        assert!(cut.ends_with('…'));
        assert!(f.width(&cut, 9.0, false) <= 60.0);
    }
}
