//! Lecture d'un PDF : son texte quand il en contient (facture envoyée par courriel), sinon ses
//! pages en image pour la reconnaissance (document scanné).

use hayro::hayro_interpret::font::Glyph;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::hayro_syntax::Pdf;
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache,
    InterpreterSettings, Paint, PathDrawMode, SoftMask, interpret_page,
};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::kurbo::{Affine, BezPath, Point, Rect};
use hayro::{RenderCache, RenderSettings, render};
use image::RgbImage;

use crate::OcrError;
use crate::rows::{Piece, rows};

/// Une facture tient en quelques pages ; au-delà, ce sont des conditions générales.
const MAX_PAGES: usize = 5;

pub fn is_pdf(bytes: &[u8]) -> bool {
    // L'en-tête peut être précédé de quelques octets parasites.
    bytes[..bytes.len().min(1024)]
        .windows(5)
        .any(|w| w == b"%PDF-")
}

fn open(bytes: &[u8]) -> Result<Pdf, OcrError> {
    Pdf::new(bytes.to_vec()).map_err(|_| OcrError::BadImage("PDF illisible ou protégé".into()))
}

/// Texte des premières pages, une ligne par rangée ; vide pour un document scanné.
pub fn text(bytes: &[u8]) -> Result<String, OcrError> {
    let pdf = open(bytes)?;
    Ok(pdf.pages().iter().take(MAX_PAGES).map(page_text).collect())
}

/// Première page en image, son plus grand côté faisant `side` pixels.
pub fn first_page(bytes: &[u8], side: u16) -> Result<RgbImage, OcrError> {
    let pdf = open(bytes)?;
    let pages = pdf.pages();
    let page = pages
        .first()
        .ok_or_else(|| OcrError::BadImage("PDF sans page".into()))?;
    let (w, h) = page.render_dimensions();
    let long = w.max(h);
    if !long.is_finite() || long < 1.0 {
        return Err(OcrError::BadImage("page vide".into()));
    }
    let scale = f32::from(side) / long;
    let pixmap = render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
            ..Default::default()
        },
    );
    let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    // Fond blanc opaque : les couleurs prémultipliées sont les couleurs mêmes.
    let rgb = pixmap.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    RgbImage::from_raw(w, h, rgb).ok_or_else(|| OcrError::BadImage("page vide".into()))
}

fn page_text(page: &Page<'_>) -> String {
    let cache = InterpreterCache::new();
    let (w, h) = page.render_dimensions();
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, f64::from(w), f64::from(h)),
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut reader = TextReader::default();
    interpret_page(page, &mut context, &mut reader);
    rows(reader.pieces)
}

/// Relève les lettres dessinées, sans rien dessiner.
#[derive(Default)]
struct TextReader {
    pieces: Vec<Piece>,
}

impl Device<'_> for TextReader {
    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'_>,
        transform: Affine,
        glyph_transform: Affine,
        _: &Paint<'_>,
        _: &GlyphDrawMode,
    ) {
        let text = match glyph.as_unicode() {
            Some(BfString::Char(c)) => c.to_string(),
            Some(BfString::String(s)) => s,
            None => return,
        };
        if text.chars().all(|c| c.is_whitespace() || c.is_control()) {
            return;
        }
        let advance = match glyph {
            Glyph::Outline(g) => g.advance_width(),
            Glyph::Type3(_) => None,
        };
        // Repère des lettres : 1000 unités pour la taille du texte.
        let t = transform * glyph_transform;
        let origin = t * Point::ORIGIN;
        let end = t * Point::new(f64::from(advance.unwrap_or(500.0)), 0.0);
        let size = (t * Point::new(0.0, 1000.0) - origin).hypot();
        // Texte vertical ou en travers (filigrane, mention en marge) : hors des rangées.
        if (end.y - origin.y).abs() > 0.2 * size || end.x < origin.x || !size.is_finite() {
            return;
        }
        self.pieces.push(Piece {
            x0: origin.x as f32,
            x1: end.x as f32,
            y: origin.y as f32,
            size: size as f32,
            text,
        });
    }

    fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'_>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn draw_image(&mut self, _: Image<'_, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PDF d'une page écrit à la main, avec la police Helvetica standard.
    pub(crate) fn sample(content: &str) -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_string(),
        ];
        let mut out = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for o in offsets {
            out += &format!("{o:010} 00000 n \n");
        }
        out += &format!(
            "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
            objects.len() + 1
        );
        out.into_bytes()
    }

    #[test]
    fn text_keeps_rows_and_columns() {
        let pdf = sample(
            "BT /F1 12 Tf 50 700 Td (Vidange moteur) Tj 300 0 Td (89,90) Tj ET\n\
             BT /F1 12 Tf 50 750 Td (Garage du Centre) Tj ET",
        );
        assert!(is_pdf(&pdf));
        assert_eq!(
            text(&pdf).unwrap(),
            "Garage du Centre\nVidange moteur\t89,90\n"
        );
    }

    #[test]
    fn first_page_as_an_image() {
        let img = first_page(&sample("0 0 595 421 re f"), 842).unwrap();
        assert_eq!(img.dimensions(), (595, 842));
        assert_eq!(img.get_pixel(300, 100).0, [255, 255, 255]);
        assert_eq!(img.get_pixel(300, 800).0, [0, 0, 0]);
    }

    #[test]
    fn broken_file_is_refused() {
        assert!(text(b"%PDF-rien").is_err());
        assert!(!is_pdf(b"autre chose"));
    }
}
