//! Carnet d'adresses (table `provider`) : garages, centres de contrôle technique, assureurs.

use rouage_core::{Provider, ProviderKind};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, StorageError, Store};

const COLUMNS: &str = "id, kind, name, address, phone, email, notes";

impl Store {
    /// Contacts du carnet, par nom ; `kind` limite à une catégorie.
    pub fn list_providers(&self, kind: Option<ProviderKind>) -> Result<Vec<Provider>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM provider
             WHERE ?1 IS NULL OR kind = ?1
             ORDER BY name COLLATE NOCASE, id"
        ))?;
        let rows = stmt.query_map([kind.map(ProviderKind::as_str)], row_to_provider)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_provider(&self, id: i64) -> Result<Provider> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM provider WHERE id = ?1"),
            [id],
            row_to_provider,
        )?)
    }

    pub fn insert_provider(&self, p: &Provider) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO provider (kind, name, address, phone, email, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                p.kind.as_str(),
                p.name.trim(),
                p.address,
                p.phone,
                p.email,
                p.notes
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_provider(&self, p: &Provider) -> Result<()> {
        let id = p.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE provider SET kind = ?2, name = ?3, address = ?4, phone = ?5, email = ?6,
                    notes = ?7
             WHERE id = ?1",
            params![
                id,
                p.kind.as_str(),
                p.name.trim(),
                p.address,
                p.phone,
                p.email,
                p.notes
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    /// Supprime le contact ; les entretiens, contrôles et contrats qui le citaient le perdent.
    pub fn delete_provider(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM provider WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Nombre de fiches (entretiens, contrôles techniques, contrats d'assurance) qui citent ce contact.
    pub fn provider_usage(&self, id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT (SELECT count(*) FROM maintenance WHERE provider_id = ?1)
                  + (SELECT count(*) FROM inspection WHERE provider_id = ?1)
                  + (SELECT count(*) FROM insurance_policy WHERE provider_id = ?1)",
            [id],
            |r| r.get(0),
        )?)
    }

    /// Renvoie le contact nommé `name` (sans tenir compte de la casse), de préférence de la
    /// catégorie `kind`, sinon de n'importe quelle catégorie ; le crée dans `kind` s'il n'existe pas.
    pub fn find_or_create_provider(&self, kind: ProviderKind, name: &str) -> Result<i64> {
        let name = name.trim();
        if let Some(id) = self
            .conn
            .query_row(
                "SELECT id FROM provider WHERE name = ?1 COLLATE NOCASE
                 ORDER BY kind = ?2 DESC, id LIMIT 1",
                params![name, kind.as_str()],
                |r| r.get(0),
            )
            .optional()?
        {
            return Ok(id);
        }
        self.insert_provider(&Provider::new(kind, name))
    }

    /// Renvoie le garage nommé `name` (sans tenir compte de la casse), en le créant s'il n'existe pas.
    pub fn find_or_create_garage(&self, name: &str) -> Result<i64> {
        self.find_or_create_provider(ProviderKind::Garage, name)
    }

    pub fn provider_name(&self, id: i64) -> Result<String> {
        Ok(self
            .conn
            .query_row("SELECT name FROM provider WHERE id = ?1", [id], |r| {
                r.get(0)
            })?)
    }

    /// Noms des contacts d'une catégorie, par ordre alphabétique (suggestions de saisie).
    pub fn provider_names(&self, kind: ProviderKind) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT name FROM provider WHERE kind = ?1 ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([kind.as_str()], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Noms des garages connus, par ordre alphabétique (suggestions de saisie).
    pub fn garage_names(&self) -> Result<Vec<String>> {
        self.provider_names(ProviderKind::Garage)
    }
}

fn row_to_provider(r: &Row<'_>) -> rusqlite::Result<Provider> {
    let kind: String = r.get(1)?;
    Ok(Provider {
        id: Some(r.get(0)?),
        kind: ProviderKind::parse(&kind).unwrap_or(ProviderKind::Other),
        name: r.get(2)?,
        address: r.get(3)?,
        phone: r.get(4)?,
        email: r.get(5)?,
        notes: r.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use rouage_core::{Maintenance, MaintenanceKind, Provider, ProviderKind, Vehicle, VehicleKind};

    use crate::{StorageError, Store};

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

    #[test]
    fn crud_and_filter() {
        let store = Store::open_in_memory().unwrap();
        let mut ct = Provider::new(ProviderKind::InspectionCenter, "Autosur Évreux");
        ct.phone = Some("02 32 00 00 00".into());
        let id = store.insert_provider(&ct).unwrap();
        store
            .insert_provider(&Provider::new(ProviderKind::Insurer, "MAIF"))
            .unwrap();
        assert_eq!(store.list_providers(None).unwrap().len(), 2);
        let only_ct = store
            .list_providers(Some(ProviderKind::InspectionCenter))
            .unwrap();
        assert_eq!(only_ct.len(), 1);
        assert_eq!(only_ct[0].phone.as_deref(), Some("02 32 00 00 00"));

        ct.id = Some(id);
        ct.name = "Autosur".into();
        ct.kind = ProviderKind::Garage;
        store.update_provider(&ct).unwrap();
        assert_eq!(store.get_provider(id).unwrap(), ct);

        store.delete_provider(id).unwrap();
        assert!(matches!(
            store.get_provider(id),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn existing_contact_of_another_kind_is_reused() {
        let store = Store::open_in_memory().unwrap();
        let other = store
            .insert_provider(&Provider::new(ProviderKind::Other, "Norauto"))
            .unwrap();
        assert_eq!(store.find_or_create_garage("norauto").unwrap(), other);
    }

    #[test]
    fn usage_counts_and_delete_keeps_maintenance() {
        let store = Store::open_in_memory().unwrap();
        let v = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let g = store.find_or_create_garage("Garage Martin").unwrap();
        let mut m = Maintenance::new(v, jiff::civil::date(2026, 3, 1), MaintenanceKind::Service);
        m.provider_id = Some(g);
        let mid = store.insert_maintenance(&m).unwrap();
        assert_eq!(store.provider_usage(g).unwrap(), 1);
        store.delete_provider(g).unwrap();
        assert_eq!(store.get_maintenance(mid).unwrap().provider_id, None);
    }
}
