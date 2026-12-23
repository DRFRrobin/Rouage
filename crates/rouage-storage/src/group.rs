//! Écritures groupées : une transaction qui peut en contenir d'autres.

use std::ops::Deref;

use rusqlite::Connection;

use crate::{Result, StorageError, Store};

/// Écriture en cours, annulée si elle n'est pas validée par [`Write::commit`]. À l'intérieur d'une
/// autre, c'est un point de sauvegarde : l'annuler n'annule que ce qu'elle a fait.
pub(crate) struct Write<'a> {
    conn: &'a Connection,
    nested: bool,
    open: bool,
}

impl Write<'_> {
    pub(crate) fn commit(mut self) -> Result<()> {
        self.conn.execute_batch(if self.nested {
            "RELEASE groupe"
        } else {
            "COMMIT"
        })?;
        self.open = false;
        Ok(())
    }
}

impl Deref for Write<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Drop for Write<'_> {
    fn drop(&mut self) {
        if self.open {
            let _ = self.conn.execute_batch(if self.nested {
                "ROLLBACK TO groupe; RELEASE groupe"
            } else {
                "ROLLBACK"
            });
        }
    }
}

impl Store {
    pub(crate) fn write(&self) -> Result<Write<'_>> {
        let nested = !self.conn.is_autocommit();
        self.conn
            .execute_batch(if nested { "SAVEPOINT groupe" } else { "BEGIN" })?;
        Ok(Write {
            conn: &self.conn,
            nested,
            open: true,
        })
    }

    /// Exécute plusieurs écritures en une fois : bien plus rapide pour un import, et si `f` échoue,
    /// rien n'est enregistré.
    pub fn all_or_nothing<T, E: From<StorageError>>(
        &self,
        f: impl FnOnce() -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let group = self.write()?;
        let out = f()?;
        group.commit()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{FuelEntry, Vehicle, VehicleKind};

    use super::*;

    #[test]
    fn nothing_is_kept_after_a_failure() {
        let store = Store::open_in_memory().unwrap();
        let v = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let fuel = |day, km| FuelEntry::new(v, date(2026, 5, day), km, 40.0);
        let out: Result<()> = store.all_or_nothing(|| {
            store.insert_fuel(&fuel(1, 1_000))?;
            // Refusé, mais le groupe peut continuer…
            assert!(store.insert_fuel(&fuel(2, 900)).is_err());
            store.insert_fuel(&fuel(3, 1_100))?;
            // … ou être abandonné.
            Err(StorageError::NotFound)
        });
        assert!(out.is_err());
        assert!(store.list_fuel(v).unwrap().is_empty());

        let out: Result<()> = store.all_or_nothing(|| {
            store.insert_fuel(&fuel(1, 1_000))?;
            store.insert_fuel(&fuel(3, 1_100))?;
            Ok(())
        });
        out.unwrap();
        assert_eq!(store.list_fuel(v).unwrap().len(), 2);
    }
}
