//! Un fichier `.rge` n'est ouvert que par une fenêtre à la fois.
//!
//! Un petit fichier caché `.~lock.<nom>` est posé à côté du fichier ouvert et verrouillé auprès
//! du système : le verrou tombe tout seul si Rouage plante. Sur un dossier synchronisé (cloud,
//! NAS), le verrou ne passe pas toujours d'un ordinateur à l'autre, mais le fichier y arrive : le
//! nom qu'il contient permet alors de prévenir, sans bloquer.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

/// Le fichier est déjà ouvert par une autre fenêtre de Rouage.
#[derive(Debug)]
pub struct Locked;

/// Verrou tenu tant que la valeur existe.
#[derive(Debug)]
pub struct FileLock {
    /// `None` : dossier en lecture seule ou disque sans verrou ; on travaille sans protection.
    held: Option<(File, PathBuf)>,
    /// Autre ordinateur qui semble avoir encore le fichier ouvert.
    pub other: Option<String>,
}

fn lock_path(file: &Path) -> PathBuf {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    file.with_file_name(format!(".~lock.{name}"))
}

/// Nom de cet ordinateur.
fn computer() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

impl FileLock {
    pub fn acquire(file: &Path) -> Result<Self, Locked> {
        Self::acquire_as(file, &computer())
    }

    fn acquire_as(file: &Path, me: &str) -> Result<Self, Locked> {
        let path = lock_path(file);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
            options.attributes(FILE_ATTRIBUTE_HIDDEN);
        }
        let without = Self {
            held: None,
            other: None,
        };
        let Ok(mut f) = options.open(&path) else {
            return Ok(without);
        };
        match f.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Locked),
            Err(TryLockError::Error(_)) => return Ok(without),
        }
        let mut owner = String::new();
        let _ = f.read_to_string(&mut owner);
        let owner = owner.trim();
        // Laissé par cet ordinateur : reste d'un plantage, sans importance.
        let other = (!owner.is_empty() && owner != me).then(|| owner.to_string());
        let _ = f
            .rewind()
            .and_then(|()| f.set_len(0))
            .and_then(|()| f.write_all(me.as_bytes()));
        Ok(Self {
            held: Some((f, path)),
            other,
        })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // Effacé avant d'être déverrouillé : personne ne peut le prendre entre les deux.
        if let Some((_file, path)) = self.held.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_window_per_file() {
        let dir = std::env::temp_dir().join(format!("rouage-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("garage.rge");
        let first = FileLock::acquire(&file).unwrap();
        assert!(first.other.is_none());
        assert!(FileLock::acquire(&file).is_err());
        // Un autre fichier du même dossier n'est pas concerné.
        assert!(FileLock::acquire(&dir.join("autre.rge")).is_ok());
        drop(first);
        assert!(!lock_path(&file).exists());

        // Fichier laissé par cet ordinateur (plantage) ou par un autre (dossier synchronisé).
        std::fs::write(lock_path(&file), "PC-A").unwrap();
        assert_eq!(FileLock::acquire_as(&file, "PC-A").unwrap().other, None);
        std::fs::write(lock_path(&file), "PC-A").unwrap();
        assert_eq!(
            FileLock::acquire_as(&file, "PC-B")
                .unwrap()
                .other
                .as_deref(),
            Some("PC-A")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
