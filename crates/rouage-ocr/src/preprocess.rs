//! Préparation de l'image avant reconnaissance : orientation EXIF des photos de téléphone,
//! taille ramenée à une plage où le moteur est rapide et précis, contraste étiré.

use std::io::Cursor;

use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};

use crate::OcrError;

/// Plus grand côté visé : au-delà, la reconnaissance ralentit sans gagner en précision.
const MAX_SIDE: u32 = 2200;
/// En dessous, les caractères sont trop petits : l'image est agrandie.
const MIN_SIDE: u32 = 1100;

/// Décode une photo ou un scan (JPEG, PNG, WebP) et le prépare pour l'OCR.
pub fn prepare(bytes: &[u8]) -> Result<RgbImage, OcrError> {
    let bad = |e: image::ImageError| OcrError::BadImage(e.to_string());
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| OcrError::BadImage(e.to_string()))?
        .into_decoder()
        .map_err(bad)?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(bad)?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let img = resize(img.to_rgb8());
    Ok(stretch_contrast(img))
}

fn resize(img: RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let long = w.max(h);
    let scale = if long > MAX_SIDE {
        f64::from(MAX_SIDE) / f64::from(long)
    } else if long < MIN_SIDE {
        f64::from(MIN_SIDE) / f64::from(long)
    } else {
        return img;
    };
    let nw = ((f64::from(w) * scale).round() as u32).max(1);
    let nh = ((f64::from(h) * scale).round() as u32).max(1);
    imageops::resize(&img, nw, nh, FilterType::Triangle)
}

/// Étire les niveaux entre le 1er et le 99e centile de luminance : un scan terne ou une photo
/// sous-exposée retrouve un texte bien noir sur fond clair.
pub fn stretch_contrast(mut img: RgbImage) -> RgbImage {
    let mut hist = [0u32; 256];
    for p in img.pixels() {
        hist[luma(p.0) as usize] += 1;
    }
    let total: u32 = hist.iter().sum();
    let pct = |q: f64| -> u8 {
        let target = (f64::from(total) * q) as u32;
        let mut acc = 0;
        for (v, n) in hist.iter().enumerate() {
            acc += n;
            if acc > target {
                return v as u8;
            }
        }
        255
    };
    let (lo, hi) = (pct(0.01), pct(0.99));
    if hi <= lo.saturating_add(10) {
        return img;
    }
    let (lo, span) = (f32::from(lo), f32::from(hi - lo));
    for p in img.pixels_mut() {
        for c in &mut p.0 {
            *c = (((f32::from(*c) - lo) / span) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    img
}

fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8
}

/// Tourne l'image d'un quart de tour (sens horaire) `turns` fois.
pub fn rotate(img: &RgbImage, turns: u8) -> RgbImage {
    match turns % 4 {
        1 => imageops::rotate90(img),
        2 => imageops::rotate180(img),
        3 => imageops::rotate270(img),
        _ => img.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn contrast_is_stretched() {
        let mut img = RgbImage::from_pixel(100, 100, Rgb([170, 170, 170]));
        for y in 0..5 {
            for x in 0..100 {
                img.put_pixel(x, y, Rgb([90, 90, 90]));
            }
        }
        let out = stretch_contrast(img);
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0]);
        assert_eq!(out.get_pixel(99, 99).0, [255, 255, 255]);
    }

    #[test]
    fn small_and_large_images_are_resized() {
        assert_eq!(resize(RgbImage::new(4000, 3000)).dimensions(), (2200, 1650));
        assert_eq!(resize(RgbImage::new(550, 400)).dimensions(), (1100, 800));
        assert_eq!(resize(RgbImage::new(1600, 1000)).dimensions(), (1600, 1000));
    }

    #[test]
    fn png_is_decoded() {
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(RgbImage::from_pixel(1200, 800, Rgb([10, 200, 10])))
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(prepare(&bytes).unwrap().dimensions(), (1200, 800));
        assert!(prepare(b"pas une image").is_err());
    }
}
