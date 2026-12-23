//! Le fichier unique `.rouage` : une base SQLite qui contient tout,
//! pièces jointes comprises (PDF, photos, scans de carte grise).
//!
//! Tout accès au fichier passe par [`Store`]. Un fichier peut être protégé par mot de passe :
//! il est alors chiffré en entier par SQLCipher (AES-256, clé dérivée du mot de passe).

mod attachments;
mod costs;
mod fuel;
mod group;
mod inspections;
mod insurance;
mod maintenance;
mod odometer;
mod photos;
mod providers;
mod records;
mod registration;
mod reminders;
mod stats;
mod tires;
mod trash;
mod vehicles;

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension};

pub use attachments::{AttachmentInfo, NewAttachment};
pub use photos::VehiclePhoto;
pub use trash::Trash;

/// « ROUG » en ASCII : identifie nos fichiers dans l'en-tête SQLite.
pub const APPLICATION_ID: i32 = 0x524F_5547;

/// Migrations numérotées ; l'index + 1 est la valeur de `user_version`.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_initial.sql"),
    include_str!("../migrations/002_odometer_maintenance_link.sql"),
    include_str!("../migrations/003_inspection_fuel_links.sql"),
    include_str!("../migrations/004_tire_set.sql"),
    include_str!("../migrations/005_pollution_check.sql"),
    include_str!("../migrations/006_records.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("ce fichier n'est pas un fichier Rouage")]
    NotARouageFile,
    #[error(
        "ce fichier a été créé par une version plus récente de Rouage (schéma {found}, maximum {supported})"
    )]
    TooNew { found: i64, supported: i64 },
    #[error("ce fichier est abîmé, ou n'est pas un fichier Rouage")]
    Damaged,
    #[error("un kilométrage ne peut pas être relevé dans le futur ({0})")]
    FutureReading(jiff::civil::Date),
    #[error("impossible d'écrire la copie de sécurité")]
    BackupFailed,
    #[error("ce fichier est protégé par un mot de passe")]
    PasswordRequired,
    #[error("mot de passe incorrect")]
    WrongPassword,
    #[error("élément introuvable")]
    NotFound,
    #[error("kilométrage incohérent")]
    Odometer(rouage_core::OdometerConflict),
    #[error(transparent)]
    Sqlite(rusqlite::Error),
    #[error(transparent)]
    Io(std::io::Error),
}

impl From<rusqlite::Error> for StorageError {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::QueryReturnedNoRows => Self::NotFound,
            e => Self::Sqlite(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, StorageError>;

pub struct Store {
    conn: Connection,
    /// Mot de passe du fichier, s'il est protégé.
    password: Option<String>,
}

/// En-tête d'un fichier SQLite en clair. Un fichier chiffré par SQLCipher commence par des
/// octets aléatoires.
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// Taille d'une page SQLCipher : un fichier chiffré en contient au moins une.
const PAGE: usize = 4096;

/// Ce que dit le début d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    /// Absent ou vide : à créer.
    Empty,
    Plain,
    Encrypted,
    /// Ni une base en clair, ni une base chiffrée.
    Unknown,
}

fn content(path: &Path) -> Content {
    use std::io::Read;
    let mut head = Vec::with_capacity(PAGE);
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(PAGE as u64).read_to_end(&mut head);
    }
    if head.is_empty() {
        return Content::Empty;
    }
    if head.starts_with(SQLITE_HEADER) {
        return Content::Plain;
    }
    // Des octets chiffrés sont répartis au hasard : chaque valeur revient environ 16 fois par page.
    // La première page d'une base en clair (zéros, texte du schéma) en est très loin.
    let mut counts = [0usize; 256];
    for b in &head {
        counts[usize::from(*b)] += 1;
    }
    if head.len() == PAGE && counts.iter().all(|n| *n < 64) {
        Content::Encrypted
    } else {
        Content::Unknown
    }
}

/// Le fichier est-il chiffré (protégé par mot de passe) ? Un fichier absent, vide ou abîmé ne
/// l'est pas.
pub fn is_encrypted(path: impl AsRef<Path>) -> bool {
    content(path.as_ref()) == Content::Encrypted
}

/// Longueur minimale d'un mot de passe.
pub const MIN_PASSWORD_LEN: usize = 8;

impl Store {
    /// Ouvre un fichier existant ou en crée un nouveau.
    /// Avant de migrer un fichier existant vers un schéma plus récent, une copie
    /// `<nom>.avant-schema-<n>.rouage` est écrite à côté de lui.
    /// Un fichier protégé donne [`StorageError::PasswordRequired`] : voir [`Store::open_with_password`].
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        match content(path) {
            Content::Encrypted => return Err(StorageError::PasswordRequired),
            Content::Unknown => return Err(StorageError::Damaged),
            Content::Empty | Content::Plain => {}
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        Self::init(conn, Some(path), None)
    }

    /// Ouvre un fichier protégé par mot de passe (un fichier en clair s'ouvre aussi).
    pub fn open_with_password(path: impl AsRef<Path>, password: &str) -> Result<Self> {
        let path = path.as_ref();
        if !is_encrypted(path) {
            return Self::open(path);
        }
        // CREATE : sans lui, ATTACH (changement de mot de passe) ne pourrait pas créer de fichier.
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        conn.pragma_update(None, "key", password)?;
        // La clé n'est vérifiée qu'à la première lecture.
        if conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
                r.get::<_, i64>(0)
            })
            .is_err()
        {
            return Err(StorageError::WrongPassword);
        }
        Self::init(conn, Some(path), Some(password.to_string()))
    }

    /// Base en mémoire, pour les tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, None, None)
    }

    /// Le fichier est-il protégé par mot de passe ?
    pub fn is_protected(&self) -> bool {
        self.password.is_some()
    }

    /// Mot de passe du fichier, s'il est protégé.
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Le mot de passe donné est-il celui du fichier ?
    pub fn password_matches(&self, password: &str) -> bool {
        self.password.as_deref() == Some(password)
    }

    /// Protège le fichier par un nouveau mot de passe, ou retire la protection (`None`).
    ///
    /// Le fichier est réécrit entièrement dans un fichier temporaire voisin, vérifié, puis mis à
    /// la place de l'original : en cas d'échec, l'original reste intact. Aucune copie en clair
    /// n'est laissée sur le disque.
    pub fn set_password(&mut self, path: &Path, password: Option<&str>) -> Result<()> {
        let key = password.unwrap_or("");
        let tmp = sibling(path, "chiffrement");
        let _ = std::fs::remove_file(&tmp);
        let result = self.export_to(&tmp, key).and_then(|()| {
            // Le nouveau fichier doit s'ouvrir et être sain avant de remplacer l'original.
            let check = match password {
                Some(p) => Self::open_with_password(&tmp, p)?,
                None => Self::open(&tmp)?,
            };
            if !check.integrity_ok()? {
                return Err(StorageError::BackupFailed);
            }
            Ok(())
        });
        if let Err(e) = result {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        // Ferme l'original (le journal WAL est vidé dans le fichier) avant de le remplacer.
        let old_password = self.password.take();
        self.conn = Connection::open_in_memory()?;
        let replaced = std::fs::rename(&tmp, path);
        let reopen = |p: Option<&str>| match p {
            Some(p) => Self::open_with_password(path, p),
            None => Self::open(path),
        };
        match replaced {
            Ok(()) => {
                *self = reopen(password)?;
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                *self = reopen(old_password.as_deref())?;
                Err(StorageError::Io(e))
            }
        }
    }

    /// Copie complète de la base dans `dest`, chiffrée avec `key` (en clair si `key` est vide).
    fn export_to(&self, dest: &Path, key: &str) -> Result<()> {
        let dest = dest.to_string_lossy();
        self.conn.execute_batch(&format!(
            "ATTACH DATABASE {} AS export KEY {}",
            sql_text(&dest),
            sql_text(key)
        ))?;
        let version = self.schema_version()?;
        let result = self
            .conn
            .query_row("SELECT sqlcipher_export('export')", [], |_| Ok(()))
            .and_then(|()| {
                self.conn.execute_batch(&format!(
                    "PRAGMA export.user_version = {version};
                     PRAGMA export.application_id = {APPLICATION_ID};"
                ))
            });
        let detach = self.conn.execute_batch("DETACH DATABASE export");
        result?;
        detach?;
        Ok(())
    }

    fn init(conn: Connection, path: Option<&Path>, password: Option<String>) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let app_id: i32 = conn.pragma_query_value(None, "application_id", |r| r.get(0))?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let is_new = app_id == 0 && version == 0 && table_count(&conn)? == 0;

        if is_new {
            conn.pragma_update(None, "application_id", APPLICATION_ID)?;
        } else if app_id != APPLICATION_ID {
            return Err(StorageError::NotARouageFile);
        }
        // Pas de WAL : les dernières saisies y restent dans un fichier voisin (`-wal`), absent d'une
        // copie du seul `.rge` (cloud, clé USB). Un ancien fichier en WAL est converti ici. S'il
        // est ouvert ailleurs, la conversion se fera à une prochaine ouverture.
        let _ =
            conn.pragma_update_and_check(None, "journal_mode", "DELETE", |r| r.get::<_, String>(0));

        let mut store = Self { conn, password };
        if let Some(path) = path
            && !is_new
            && (1..MIGRATIONS.len() as i64).contains(&version)
        {
            store.backup_to(backup_path(path, version))?;
        }
        store.migrate()?;
        Ok(store)
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    fn migrate(&mut self) -> Result<()> {
        let current = self.schema_version()?;
        let latest = MIGRATIONS.len() as i64;
        if current > latest {
            return Err(StorageError::TooNew {
                found: current,
                supported: latest,
            });
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Copie de sécurité cohérente du fichier (faite avant chaque migration).
    /// Un fichier précédent au même endroit n'est remplacé qu'une fois la copie écrite en entier
    /// et vérifiée : si le disque est plein, il reste intact.
    pub fn backup_to(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let tmp = sibling(path, "copie");
        let _ = std::fs::remove_file(&tmp);
        let result = self
            .conn
            .execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()])
            .map_err(StorageError::from)
            .and_then(|_| self.check_copy(&tmp))
            .and_then(|()| replace_database(&tmp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    /// Relit une copie, sans la migrer.
    fn check_copy(&self, copy: &Path) -> Result<()> {
        let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if let Some(p) = &self.password {
            conn.pragma_update(None, "key", p)?;
        }
        let state: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if state == "ok" {
            Ok(())
        } else {
            Err(StorageError::BackupFailed)
        }
    }

    /// Crée un fichier vide à `path`. Un fichier existant n'est remplacé qu'une fois le nouveau
    /// écrit.
    pub fn create(path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let tmp = sibling(path, "nouveau");
        let _ = std::fs::remove_file(&tmp);
        drop(Self::open(&tmp)?);
        replace_database(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    pub fn integrity_ok(&self) -> Result<bool> {
        Ok(self.integrity_problems()?.is_empty())
    }

    /// Vérification complète du fichier : structure SQLite (`integrity_check`) et liens entre
    /// tables (`foreign_key_check`). Renvoie la liste des problèmes, vide si tout va bien.
    pub fn integrity_problems(&self) -> Result<Vec<String>> {
        let mut problems = Vec::new();
        let mut stmt = self.conn.prepare("PRAGMA integrity_check(20)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in rows {
            let row = row?;
            if row != "ok" {
                problems.push(row);
            }
        }
        let mut stmt = self.conn.prepare("PRAGMA foreign_key_check")?;
        let rows = stmt.query_map([], |r| {
            Ok(format!(
                "lien rompu : {} n° {} → {}",
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?.unwrap_or_default(),
                r.get::<_, String>(2)?
            ))
        })?;
        for row in rows.take(20) {
            problems.push(row?);
        }
        Ok(problems)
    }

    /// Des lignes ont-elles été ajoutées, modifiées ou supprimées depuis l'ouverture ?
    pub fn changed(&self) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT total_changes() > 0", [], |r| r.get(0))?)
    }

    /// Réglage enregistré dans le fichier (table `setting`).
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn remove_setting(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM setting WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Réglages dont la clé commence par `prefix`.
    pub fn settings_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM setting WHERE substr(key, 1, length(?1)) = ?1")?;
        let rows = stmt.query_map([prefix], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Compacte le fichier (récupère la place laissée par les photos et pièces jointes supprimées).
    pub fn compact(&self) -> Result<()> {
        self.purge_orphan_attachments()?;
        self.conn.execute_batch("VACUUM")?;
        Ok(())
    }

    /// Taille du fichier en octets (pages utilisées et libres).
    pub fn file_size(&self) -> Result<i64> {
        let count: i64 = self
            .conn
            .pragma_query_value(None, "page_count", |r| r.get(0))?;
        let size: i64 = self
            .conn
            .pragma_query_value(None, "page_size", |r| r.get(0))?;
        Ok(count * size)
    }
}

/// Littéral SQL entre apostrophes (pour `ATTACH … KEY`, qui n'accepte pas de paramètre).
fn sql_text(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Fichier de travail à côté de `path` : `garage.rge` → `garage.<tag>.tmp`.
fn sibling(path: &Path, tag: &str) -> std::path::PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{stem}.{tag}.tmp"))
}

/// Met la base `tmp` à la place de `dest`, puis efface les journaux de l'ancien fichier : SQLite
/// ne doit pas les appliquer au nouveau.
fn replace_database(tmp: &Path, dest: &Path) -> Result<()> {
    std::fs::rename(tmp, dest).map_err(StorageError::Io)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut p = dest.as_os_str().to_owned();
        p.push(suffix);
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

/// `garage.rouage` en schéma 1 → `garage.avant-schema-1.rouage`.
fn backup_path(path: &Path, version: i64) -> std::path::PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "rouage".into());
    path.with_file_name(format!("{stem}.avant-schema-{version}.rouage"))
}

fn table_count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type = 'table'",
        [],
        |r| r.get(0),
    )
}

fn now_iso() -> String {
    jiff::ZonedDateTime::now()
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_file_is_migrated_and_tagged() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as i64);
        assert!(store.integrity_ok().unwrap());
    }

    #[test]
    fn reopening_a_file_keeps_data() {
        let dir = std::env::temp_dir().join(format!("rouage-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.rouage");
        let _ = std::fs::remove_file(&path);
        {
            let store = Store::open(&path).unwrap();
            store
                .insert_vehicle(&rouage_core::Vehicle::new(
                    rouage_core::VehicleKind::Car,
                    "Clio",
                ))
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.list_vehicles().unwrap().len(), 1);
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_file_is_backed_up_before_migration() {
        let dir = std::env::temp_dir().join(format!("rouage-migr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ancien.rouage");
        let _ = std::fs::remove_file(&path);
        {
            // Fichier tel que l'écrivait la v0.1.0 : schéma 1 seulement.
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "application_id", APPLICATION_ID)
                .unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            conn.execute(
                "INSERT INTO vehicle (kind, name, created_at) VALUES ('car', 'Clio', '2026-01-01')",
                [],
            )
            .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as i64);
        assert_eq!(store.list_vehicles().unwrap().len(), 1);
        drop(store);

        let backup = dir.join("ancien.avant-schema-1.rouage");
        let conn = Connection::open(&backup).unwrap();
        let v: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, 1);
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_link_is_reported() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.integrity_problems().unwrap().is_empty());
        store
            .conn
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO maintenance (vehicle_id, date, kind) VALUES (99, '2026-01-01', 'service')",
                [],
            )
            .unwrap();
        let problems = store.integrity_problems().unwrap();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("maintenance"), "{problems:?}");
    }

    #[test]
    fn corrupted_file_is_detected() {
        let dir = std::env::temp_dir().join(format!("rouage-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("abime.rge");
        let _ = std::fs::remove_file(&path);
        {
            let store = Store::open(&path).unwrap();
            for i in 0..200 {
                store
                    .insert_vehicle(&rouage_core::Vehicle::new(
                        rouage_core::VehicleKind::Car,
                        format!("Véhicule {i} {}", "x".repeat(200)),
                    ))
                    .unwrap();
            }
            store
                .conn
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;")
                .unwrap();
        }
        // Abîme le milieu du fichier (pages de la table des véhicules).
        let mut bytes = std::fs::read(&path).unwrap();
        let len = bytes.len();
        for b in &mut bytes[len / 2..len / 2 + 4096] {
            *b = 0xA5;
        }
        std::fs::write(&path, &bytes).unwrap();
        let healthy = match Store::open(&path) {
            Ok(store) => store.integrity_ok().unwrap_or(false),
            Err(_) => false,
        };
        assert!(!healthy);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copying_the_open_file_keeps_everything() {
        let dir = std::env::temp_dir().join(format!("rouage-copie-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("garage.rge");
        let _ = std::fs::remove_file(&path);
        let car = |n: &str| rouage_core::Vehicle::new(rouage_core::VehicleKind::Car, n);
        // Fichier d'une ancienne version, resté en WAL.
        let store = Store::open(&path).unwrap();
        store
            .conn
            .execute_batch("PRAGMA journal_mode = WAL")
            .unwrap();
        store.insert_vehicle(&car("Clio")).unwrap();
        drop(store);

        let store = Store::open(&path).unwrap();
        store.insert_vehicle(&car("Zoe")).unwrap();
        // Copie du seul `.rge`, Rouage ouvert.
        let copy = dir.join("cle-usb.rge");
        std::fs::copy(&path, &copy).unwrap();
        assert_eq!(
            Store::open(&copy).unwrap().list_vehicles().unwrap().len(),
            2
        );
        assert!(!dir.join("garage.rge-wal").exists());
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_copy_leaves_the_previous_file() {
        let dir = std::env::temp_dir().join(format!("rouage-remplace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("copie.rge");
        std::fs::write(&dest, b"ancien contenu").unwrap();
        let store = Store::open_in_memory().unwrap();
        // Un dossier à la place du fichier de travail : l'écriture échoue.
        let tmp = sibling(&dest, "copie");
        std::fs::create_dir(&tmp).unwrap();
        assert!(store.backup_to(&dest).is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"ancien contenu");
        std::fs::remove_dir(&tmp).unwrap();

        store.backup_to(&dest).unwrap();
        assert!(Store::open(&dest).unwrap().integrity_ok().unwrap());
        assert!(!tmp.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn damaged_file_does_not_ask_for_a_password() {
        let dir = std::env::temp_dir().join(format!("rouage-entete-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("garage.rge");
        let _ = std::fs::remove_file(&path);
        drop(Store::open(&path).unwrap());
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[..16].fill(0xA5);
        std::fs::write(&path, &bytes).unwrap();
        assert!(!is_encrypted(&path));
        assert!(matches!(Store::open(&path), Err(StorageError::Damaged)));
        // Un fichier texte non plus.
        std::fs::write(&path, "Liste de courses. ".repeat(400)).unwrap();
        assert!(matches!(Store::open(&path), Err(StorageError::Damaged)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn settings_round_trip() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.setting("language").unwrap().as_deref(), Some("fr"));
        store.set_setting("snooze:1:2", "2026-12-10").unwrap();
        store.set_setting("snooze:1:2", "2026-12-11").unwrap();
        store.set_setting("snooze:3:0", "2026-12-12").unwrap();
        assert_eq!(store.settings_with_prefix("snooze:").unwrap().len(), 2);
        assert_eq!(
            store.setting("snooze:1:2").unwrap().as_deref(),
            Some("2026-12-11")
        );
        store.remove_setting("snooze:1:2").unwrap();
        assert_eq!(store.setting("snooze:1:2").unwrap(), None);
    }

    #[test]
    fn compact_keeps_data() {
        let store = Store::open_in_memory().unwrap();
        store
            .insert_vehicle(&rouage_core::Vehicle::new(
                rouage_core::VehicleKind::Car,
                "Clio",
            ))
            .unwrap();
        store.compact().unwrap();
        assert_eq!(store.list_vehicles().unwrap().len(), 1);
        assert!(store.file_size().unwrap() > 0);
    }

    #[test]
    fn password_protects_the_whole_file() {
        let dir = std::env::temp_dir().join(format!("rouage-pw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("garage.rge");
        let _ = std::fs::remove_file(&path);
        let mut store = Store::open(&path).unwrap();
        store
            .insert_vehicle(&rouage_core::Vehicle::new(
                rouage_core::VehicleKind::Car,
                "Clio secrète",
            ))
            .unwrap();
        assert!(!store.is_protected());

        store.set_password(&path, Some("cheval-batterie")).unwrap();
        assert!(store.is_protected());
        assert!(store.password_matches("cheval-batterie"));
        assert_eq!(store.list_vehicles().unwrap().len(), 1);
        drop(store);
        assert!(is_encrypted(&path));
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            !bytes
                .windows(12)
                .any(|w| w == b"Clio secr\xc3\xa8te"[..12].as_ref())
        );
        assert!(matches!(
            Store::open(&path),
            Err(StorageError::PasswordRequired)
        ));
        assert!(matches!(
            Store::open_with_password(&path, "mauvais"),
            Err(StorageError::WrongPassword)
        ));

        // Copie de sécurité d'un fichier protégé : chiffrée elle aussi.
        let store = Store::open_with_password(&path, "cheval-batterie").unwrap();
        let backup = dir.join("copie.rge");
        store.backup_to(&backup).unwrap();
        assert!(is_encrypted(&backup));
        assert_eq!(
            Store::open_with_password(&backup, "cheval-batterie")
                .unwrap()
                .list_vehicles()
                .unwrap()
                .len(),
            1
        );
        drop(store);

        // Changement puis retrait du mot de passe.
        let mut store = Store::open_with_password(&path, "cheval-batterie").unwrap();
        store.set_password(&path, Some("autre mot")).unwrap();
        drop(store);
        let mut store = Store::open_with_password(&path, "autre mot").unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as i64);
        store.set_password(&path, None).unwrap();
        assert!(!store.is_protected());
        drop(store);
        assert!(!is_encrypted(&path));
        let store = Store::open(&path).unwrap();
        assert_eq!(store.list_vehicles().unwrap()[0].name, "Clio secrète");
        assert!(!dir.join("garage.chiffrement.tmp").exists());
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn foreign_sqlite_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("rouage-foreign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("other.db");
        let _ = std::fs::remove_file(&path);
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE t(x);")
            .unwrap();
        assert!(matches!(
            Store::open(&path),
            Err(StorageError::NotARouageFile)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
