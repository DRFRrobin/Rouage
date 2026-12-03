//! Copies de sécurité automatiques : une par jour et par fichier, faites à l'ouverture, dans
//! `<dossier des réglages>/sauvegardes/<nom>-<empreinte>/`. Les plus anciennes au-delà de
//! [`KEEP`] sont effacées. L'empreinte (chemin complet du fichier) évite de mélanger deux fichiers
//! de même nom rangés dans des dossiers différents.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use rouage_storage::Store;

use crate::settings;

/// Nombre de copies gardées par fichier.
pub const KEEP: usize = 10;

/// Dossier racine des copies de sécurité.
pub fn root() -> Option<PathBuf> {
    settings::config_dir().map(|d| d.join("sauvegardes"))
}

/// Dossier des copies du fichier `file`.
pub fn dir_for(root: &Path, file: &Path) -> PathBuf {
    let abs = settings::absolute(file);
    let mut h = DefaultHasher::new();
    abs.to_string_lossy().to_lowercase().hash(&mut h);
    let stem = stem(file);
    root.join(format!("{stem}-{:08x}", h.finish() as u32))
}

fn stem(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "rouage".into())
}

/// Copies existantes du fichier, la plus récente en premier.
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == settings::EXTENSION))
                .collect()
        })
        .unwrap_or_default();
    // Le nom se termine par la date ISO : l'ordre alphabétique est l'ordre chronologique.
    out.sort();
    out.reverse();
    out
}

/// Fait la copie du jour si elle n'existe pas encore, puis efface les plus anciennes.
/// Renvoie le chemin de la copie créée, `None` si celle du jour existait déjà.
pub fn daily(
    store: &Store,
    file: &Path,
    root: &Path,
    today: Date,
) -> std::io::Result<Option<PathBuf>> {
    let dir = dir_for(root, file);
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(format!("{} {}.{}", stem(file), today, settings::EXTENSION));
    if target.exists() {
        return Ok(None);
    }
    store
        .backup_to(&target)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    for old in list(&dir).into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(Some(target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_copy_per_day_and_rotation() {
        let root = std::env::temp_dir().join(format!("rouage-bk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let file = root.join("garage.rge");
        std::fs::create_dir_all(&root).unwrap();
        let store = Store::open(&file).unwrap();

        let day = jiff::civil::date(2026, 1, 1);
        assert!(daily(&store, &file, &root, day).unwrap().is_some());
        assert!(daily(&store, &file, &root, day).unwrap().is_none());
        for i in 1..15 {
            let d = day.checked_add(jiff::Span::new().days(i)).unwrap();
            daily(&store, &file, &root, d).unwrap();
        }
        let copies = list(&dir_for(&root, &file));
        assert_eq!(copies.len(), KEEP);
        assert!(
            copies[0]
                .to_string_lossy()
                .ends_with("garage 2026-01-15.rge")
        );
        // Une copie est un fichier Rouage valide.
        let copy = Store::open(&copies[0]).unwrap();
        assert!(copy.integrity_ok().unwrap());
        drop(copy);
        drop(store);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn same_name_in_two_folders_does_not_mix() {
        let root = Path::new("/sauvegardes");
        assert_ne!(
            dir_for(root, Path::new("/a/garage.rge")),
            dir_for(root, Path::new("/b/garage.rge"))
        );
    }
}
