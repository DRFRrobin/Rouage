//! Copies de sécurité automatiques : une par jour et par fichier à l'ouverture, et une à la
//! fermeture si le fichier a changé, dans `<dossier des réglages>/sauvegardes/<nom>-<empreinte>/`
//! et, si l'utilisateur en a choisi un, dans un second dossier (autre disque, cloud). Les copies
//! s'espacent avec le temps : voir [`to_delete`]. L'empreinte (chemin complet du fichier) évite de
//! mélanger deux fichiers de même nom rangés dans des dossiers différents.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use rouage_storage::Store;

use crate::settings;

/// Copies gardées : une par jour, puis une par semaine, puis une par mois.
const DAYS: usize = 4;
const WEEKS: usize = 3;
const MONTHS: usize = 3;

/// Marque de la copie faite à la fermeture. `_` se classe après `.` : elle suit celle de
/// l'ouverture du même jour.
const CLOSING: &str = "_fin";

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

/// Fait la copie du jour si elle n'existe pas encore, puis efface les copies en trop.
/// Renvoie le chemin de la copie créée, `None` si celle du jour existait déjà.
pub fn daily(
    store: &Store,
    file: &Path,
    root: &Path,
    today: Date,
) -> std::io::Result<Option<PathBuf>> {
    let target = target(file, root, today, "");
    if target.exists() {
        return Ok(None);
    }
    write(store, &target)?;
    Ok(Some(target))
}

/// Copie faite à la fermeture : elle remplace celle d'une fermeture précédente du même jour.
pub fn closing(store: &Store, file: &Path, root: &Path, today: Date) -> std::io::Result<()> {
    write(store, &target(file, root, today, CLOSING))
}

fn target(file: &Path, root: &Path, day: Date, mark: &str) -> PathBuf {
    dir_for(root, file).join(format!(
        "{} {day}{mark}.{}",
        stem(file),
        settings::EXTENSION
    ))
}

fn write(store: &Store, target: &Path) -> std::io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    store
        .backup_to(target)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    for old in to_delete(&list(dir)) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Date d'une copie, lue dans son nom.
fn day_of(copy: &Path) -> Option<Date> {
    let stem = copy.file_stem()?.to_str()?;
    let stem = stem.strip_suffix(CLOSING).unwrap_or(stem);
    stem.rsplit(' ').next()?.parse().ok()
}

/// Copies en trop parmi `copies` (la plus récente en premier). On garde toutes celles du dernier
/// jour, puis la dernière de chacun des [`DAYS`] derniers jours, [`WEEKS`] dernières semaines et
/// [`MONTHS`] derniers mois où il y en a une. Un nom sans date n'est pas une copie de Rouage : il
/// n'est jamais effacé.
fn to_delete(copies: &[PathBuf]) -> Vec<&PathBuf> {
    let dated: Vec<(&PathBuf, Date)> = copies
        .iter()
        .filter_map(|c| day_of(c).map(|d| (c, d)))
        .collect();
    let newest = dated.first().map(|(_, d)| *d);
    let mut keep: Vec<&PathBuf> = dated
        .iter()
        .filter(|(_, d)| Some(*d) == newest)
        .map(|(c, _)| *c)
        .collect();
    let mut keep_last_of = |period: fn(Date) -> (i16, i16), count: usize| {
        let mut seen = Vec::new();
        for (c, d) in &dated {
            let p = period(*d);
            if seen.contains(&p) {
                continue;
            }
            if seen.len() == count {
                break;
            }
            seen.push(p);
            keep.push(c);
        }
    };
    keep_last_of(|d| (d.year(), d.day_of_year()), DAYS);
    keep_last_of(
        |d| {
            let w = d.iso_week_date();
            (w.year(), i16::from(w.week()))
        },
        WEEKS,
    );
    keep_last_of(|d| (d.year(), i16::from(d.month())), MONTHS);
    dated
        .iter()
        .map(|(c, _)| *c)
        .filter(|c| !keep.contains(c))
        .collect()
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
        // 15, 14, 13, 12 (jours), 11 et 4 (dimanches des deux semaines précédentes). Un seul mois.
        let days: Vec<i8> = copies.iter().map(|c| day_of(c).unwrap().day()).collect();
        assert_eq!(days, [15, 14, 13, 12, 11, 4]);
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
    fn old_copies_are_spaced_out() {
        // Un an de copies, ouverture et fermeture.
        let mut copies = Vec::new();
        let mut day = jiff::civil::date(2026, 1, 1);
        while day.year() == 2026 {
            copies.push(PathBuf::from(format!("mon garage {day}.rge")));
            copies.push(PathBuf::from(format!("mon garage {day}_fin.rge")));
            day = day.tomorrow().unwrap();
        }
        copies.push(PathBuf::from("rangée à la main.rge"));
        copies.sort();
        copies.reverse();
        let gone = to_delete(&copies);
        let kept: Vec<String> = copies
            .iter()
            .filter(|c| !gone.contains(c))
            .map(|c| c.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            kept,
            [
                "rangée à la main",
                "mon garage 2026-12-31_fin",
                "mon garage 2026-12-31",
                "mon garage 2026-12-30_fin",
                "mon garage 2026-12-29_fin",
                "mon garage 2026-12-28_fin",
                "mon garage 2026-12-27_fin",
                "mon garage 2026-12-20_fin",
                "mon garage 2026-11-30_fin",
                "mon garage 2026-10-31_fin",
            ]
        );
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
