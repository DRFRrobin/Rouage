use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

impl Store {
    /// Renvoie le garage nommé `name` (sans tenir compte de la casse), en le créant s'il n'existe pas.
    pub fn find_or_create_garage(&self, name: &str) -> Result<i64> {
        let name = name.trim();
        if let Some(id) = self
            .conn
            .query_row(
                "SELECT id FROM provider WHERE kind = 'garage' AND name = ?1 COLLATE NOCASE",
                [name],
                |r| r.get(0),
            )
            .optional()?
        {
            return Ok(id);
        }
        self.conn.execute(
            "INSERT INTO provider (kind, name) VALUES ('garage', ?1)",
            params![name],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn provider_name(&self, id: i64) -> Result<String> {
        Ok(self
            .conn
            .query_row("SELECT name FROM provider WHERE id = ?1", [id], |r| {
                r.get(0)
            })?)
    }

    /// Noms des garages connus, par ordre alphabétique (suggestions de saisie).
    pub fn garage_names(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT name FROM provider WHERE kind = 'garage' ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;

    #[test]
    fn garages_are_reused_case_insensitively() {
        let store = Store::open_in_memory().unwrap();
        let a = store.find_or_create_garage("Garage Martin").unwrap();
        let b = store.find_or_create_garage(" garage martin ").unwrap();
        assert_eq!(a, b);
        store.find_or_create_garage("Atelier du Pont").unwrap();
        assert_eq!(
            store.garage_names().unwrap(),
            ["Atelier du Pont", "Garage Martin"]
        );
        assert_eq!(store.provider_name(a).unwrap(), "Garage Martin");
    }
}
