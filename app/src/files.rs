//! Échanges avec le disque : choix de fichiers, miniatures, ouverture et export des pièces jointes.
//!
//! Le fichier `.rouage` garde les originaux intacts. Pour ouvrir un original avec l'application
//! par défaut du système, il est copié dans un dossier temporaire propre à ce lancement,
//! effacé à la fermeture de Rouage.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::ImageReader;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::settings::{EXTENSION, OLD_EXTENSION, with_rouage_extension};

/// Côté le plus long des miniatures enregistrées dans le fichier.
const THUMBNAIL_SIZE: u32 = 320;

pub fn pick_images() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Rouage")
        .add_filter("Images", &["jpg", "jpeg", "png", "webp"])
        .pick_files()
        .unwrap_or_default()
}

/// Facture : PDF ou photo.
pub fn pick_document() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Rouage")
        .add_filter("PDF, images", &["pdf", "jpg", "jpeg", "png", "webp"])
        .add_filter("*", &["*"])
        .pick_file()
}

/// Choisit un fichier Rouage existant à ouvrir.
pub fn pick_rouage_file(dir: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Rouage")
        .add_filter("Rouage (.rge)", &[EXTENSION, OLD_EXTENSION]);
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}

/// Demande où créer un fichier Rouage ; l'extension `.rge` est ajoutée si besoin.
pub fn pick_new_rouage_file(dir: Option<&Path>, file_name: &str) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Rouage")
        .add_filter("Rouage (.rge)", &[EXTENSION])
        .set_file_name(file_name);
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.save_file().map(with_rouage_extension)
}

/// Demande où copier une pièce jointe ; renvoie le chemin choisi.
pub fn pick_export_path(file_name: &str) -> Option<PathBuf> {
    // Essais automatiques (versions de développement seulement) : pas de fenêtre de choix.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("ROUAGE_EXPORT_DIR") {
        return Some(PathBuf::from(dir).join(file_name));
    }
    rfd::FileDialog::new()
        .set_title("Rouage")
        .set_file_name(file_name)
        .save_file()
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "fichier".into())
}

/// Type MIME d'après l'extension (suffisant pour les fichiers que Rouage importe).
pub fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

pub fn is_image_mime(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// Miniature JPEG d'une image, ou `None` si les octets ne sont pas une image lisible.
pub fn make_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let thumb = img.thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
        .encode_image(&thumb)
        .ok()?;
    Some(out)
}

/// Image affichable par Slint à partir d'octets JPEG, PNG ou WebP.
pub fn to_slint_image(bytes: &[u8]) -> Option<Image> {
    let rgba = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?
        .to_rgba8();
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
    );
    Some(Image::from_rgba8(buffer))
}

/// Taille lisible : « 12,4 Mo », « 830 Ko ».
pub fn human_size(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b >= 1024.0 * 1024.0 {
        let n = rouage_core::input::decimal(format!("{:.1}", b / 1024.0 / 1024.0));
        crate::i18n::trf("{} Mo", &[&n])
    } else {
        let n = ((b / 1024.0).ceil() as i64).to_string();
        crate::i18n::trf("{} Ko", &[&n])
    }
}

/// Dossier temporaire de ce lancement.
fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("rouage-{}", std::process::id()))
}

/// Copie l'original dans le dossier temporaire et l'ouvre avec l'application par défaut.
pub fn open_with_default_app(file_name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let dir = temp_dir();
    std::fs::create_dir_all(&dir)?;
    // Le nom vient du fichier importé : on n'en garde que la dernière composante.
    let safe = Path::new(file_name)
        .file_name()
        .map(|n| n.to_owned())
        .unwrap_or_else(|| "piece-jointe".into());
    let path = dir.join(safe);
    std::fs::write(&path, bytes)?;
    open::that_detached(&path)
}

/// Montre le fichier dans l'explorateur de fichiers du système.
pub fn show_in_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg("/select,")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(windows))]
    {
        open::that_detached(path.parent().unwrap_or(Path::new(".")))
    }
}

/// Efface les copies temporaires (appelé à la fermeture).
pub fn cleanup_temp() {
    let _ = std::fs::remove_dir_all(temp_dir());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_is_small_jpeg() {
        let img = image::RgbImage::from_pixel(1200, 800, image::Rgb([200, 30, 30]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let thumb = make_thumbnail(&png).unwrap();
        let decoded = image::load_from_memory(&thumb).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (320, 213));
        assert!(make_thumbnail(b"%PDF-1.7").is_none());
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(2048), "2 Ko");
        assert_eq!(human_size(13_002_342), "12,4 Mo");
    }

    #[test]
    fn mime_types() {
        assert_eq!(mime_for(Path::new("Facture.PDF")), "application/pdf");
        assert_eq!(mime_for(Path::new("a.jpeg")), "image/jpeg");
        assert_eq!(
            mime_for(Path::new("sans-extension")),
            "application/octet-stream"
        );
    }
}
