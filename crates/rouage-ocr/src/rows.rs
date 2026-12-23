//! Remet des morceaux de texte placés sur une page dans l'ordre de lecture : une ligne par
//! rangée, les colonnes séparées par une tabulation. Sert aux PDF comme aux photos.

/// Morceau de texte et sa place, l'ordonnée croissant vers le bas.
#[derive(Debug, Clone)]
pub struct Piece {
    pub x0: f32,
    pub x1: f32,
    /// Ligne de base, ou milieu : la même référence pour tous les morceaux d'une page.
    pub y: f32,
    /// Hauteur du texte.
    pub size: f32,
    pub text: String,
}

/// Écart qui vaut une espace, et écart qui sépare deux colonnes, en hauteurs de texte.
const SPACE: f32 = 0.14;
const COLUMN: f32 = 1.1;

pub fn rows(mut pieces: Vec<Piece>) -> String {
    pieces.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<(f32, f32, Vec<Piece>)> = Vec::new();
    for p in pieces {
        match rows.last_mut() {
            Some((y, size, row)) if p.y - *y < 0.5 * size.min(p.size) => row.push(p),
            _ => rows.push((p.y, p.size, vec![p])),
        }
    }
    let mut out = String::new();
    for (_, _, mut row) in rows {
        row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut end: Option<(f32, f32)> = None;
        for p in &row {
            if let Some((x0, x1)) = end {
                // Même lettre redessinée au même endroit pour paraître grasse.
                if (p.x0 - x0).abs() < 0.08 * p.size && out.ends_with(p.text.as_str()) {
                    continue;
                }
                let gap = p.x0 - x1;
                if gap > COLUMN * p.size {
                    out.push('\t');
                } else if gap > SPACE * p.size {
                    out.push(' ');
                }
            }
            out.push_str(&p.text);
            end = Some((p.x0, p.x1));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x0: f32, x1: f32, y: f32, text: &str) -> Piece {
        Piece {
            x0,
            x1,
            y,
            size: 10.0,
            text: text.into(),
        }
    }

    #[test]
    fn rows_and_columns() {
        let text = rows(vec![
            p(200.0, 230.0, 101.0, "120,00"),
            p(10.0, 30.0, 100.0, "Total"),
            p(33.0, 50.0, 100.5, "TTC"),
            p(10.0, 30.0, 80.0, "Vidange"),
            p(10.3, 30.3, 80.0, "Vidange"),
        ]);
        assert_eq!(text, "Vidange\nTotal TTC\t120,00\n");
    }
}
