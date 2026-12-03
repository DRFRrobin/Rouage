//! Le fichier unique `.rouage` : une base SQLite qui contient tout,
//! pièces jointes comprises (PDF, photos, scans de carte grise).
//!
//! Tout accès au fichier passe par [`Store`], ce qui permettra d'ajouter
//! le chiffrement SQLCipher à un seul endroit.

mod attachments;
mod vehicles;

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

pub use attachments::NewAttachment;

/// « ROUG » en ASCII : identifie nos fichiers dans l'en-tête SQLite.
pub const APPLICATION_ID: i32 = 0x524F_5547;

/// Migrations numérotées ; l'index + 1 est la valeur de `user_version`.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/001_initial.sql")];

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("ce fichier n'est pas un fichier Rouage")]
    NotARouageFile,
    #[error(
        "ce fichier a été créé par une version plus récente de Rouage (schéma {found}, maximum {supported})"
    )]
    TooNew { found: i64, supported: i64 },
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Ouvre un fichier existant ou en crée un nouveau.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        Self::init(conn)
    }

    /// Base en mémoire, pour les tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let app_id: i32 = conn.pragma_query_value(None, "application_id", |r| r.get(0))?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let is_new = app_id == 0 && version == 0 && table_count(&conn)? == 0;

        if is_new {
            conn.pragma_update(None, "application_id", APPLICATION_ID)?;
        } else if app_id != APPLICATION_ID {
            return Err(StorageError::NotARouageFile);
        }
        // WAL n'a de sens que sur disque ; ignoré en mémoire.
        let _: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;

        let mut store = Self { conn };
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

    /// Copie de sécurité cohérente du fichier (utilisée avant chaque migration future).
    pub fn backup_to(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref().to_string_lossy();
        self.conn.execute("VACUUM INTO ?1", [path.as_ref()])?;
        Ok(())
    }

    pub fn integrity_ok(&self) -> Result<bool> {
        let res: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(res == "ok")
    }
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
