use rouage_core::{ItemCategory, Maintenance, MaintenanceItem, MaintenanceKind};
use rusqlite::{Connection, Row, params};

use crate::odometer::ReadingOwner;
use crate::{Result, StorageError, Store};

impl Store {
    /// Enregistre un nouvel entretien, ses lignes et le relevé de compteur associé.
    /// Refusé si son kilométrage fait reculer le compteur.
    pub fn insert_maintenance(&self, m: &Maintenance) -> Result<i64> {
        if let Some(km) = m.km {
            self.check_odometer(m.vehicle_id, m.date, km, None)?;
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO maintenance (vehicle_id, date, km, provider_id, kind, total_price,
                                      invoice_id, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                m.vehicle_id,
                m.date.to_string(),
                m.km,
                m.provider_id,
                m.kind.as_str(),
                m.total_price,
                m.invoice_id,
                m.notes,
            ],
        )?;
        let id = tx.last_insert_rowid();
        write_children(&tx, id, m)?;
        tx.commit()?;
        Ok(id)
    }

    /// Remplace l'entretien `m.id` (lignes et relevé compris).
    pub fn update_maintenance(&self, m: &Maintenance) -> Result<()> {
        let id = m.id.ok_or(StorageError::NotFound)?;
        if let Some(km) = m.km {
            self.check_odometer(
                m.vehicle_id,
                m.date,
                km,
                Some(ReadingOwner::Maintenance(id)),
            )?;
        }
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            "UPDATE maintenance SET date = ?2, km = ?3, provider_id = ?4, kind = ?5,
                    total_price = ?6, invoice_id = ?7, notes = ?8
             WHERE id = ?1",
            params![
                id,
                m.date.to_string(),
                m.km,
                m.provider_id,
                m.kind.as_str(),
                m.total_price,
                m.invoice_id,
                m.notes,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        tx.execute(
            "DELETE FROM maintenance_item WHERE maintenance_id = ?1",
            [id],
        )?;
        tx.execute(
            "DELETE FROM odometer_reading WHERE maintenance_id = ?1",
            [id],
        )?;
        write_children(&tx, id, m)?;
        tx.commit()?;
        // Une facture remplacée ne sert peut-être plus.
        self.purge_orphan_attachments()?;
        Ok(())
    }

    /// Supprime l'entretien, ses lignes, son relevé, et sa facture si elle ne sert plus.
    pub fn delete_maintenance(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM maintenance WHERE id = ?1", [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn get_maintenance(&self, id: i64) -> Result<Maintenance> {
        let mut m = self.conn.query_row(
            "SELECT id, vehicle_id, date, km, provider_id, kind, total_price, invoice_id, notes
             FROM maintenance WHERE id = ?1",
            [id],
            row_to_maintenance,
        )?;
        m.items = items_of(&self.conn, id)?;
        Ok(m)
    }

    /// Historique du véhicule, le plus récent d'abord.
    pub fn list_maintenance(&self, vehicle_id: i64) -> Result<Vec<Maintenance>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, vehicle_id, date, km, provider_id, kind, total_price, invoice_id, notes
             FROM maintenance WHERE vehicle_id = ?1 ORDER BY date DESC, km DESC, id DESC",
        )?;
        let list: Vec<Maintenance> = stmt
            .query_map([vehicle_id], row_to_maintenance)?
            .collect::<rusqlite::Result<_>>()?;
        list.into_iter()
            .map(|mut m| {
                m.items = items_of(&self.conn, m.id.unwrap_or_default())?;
                Ok(m)
            })
            .collect()
    }
}

fn write_children(conn: &Connection, id: i64, m: &Maintenance) -> rusqlite::Result<()> {
    for it in &m.items {
        conn.execute(
            "INSERT INTO maintenance_item (maintenance_id, category, part, quantity, price)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, it.category.as_str(), it.part, it.quantity, it.price],
        )?;
    }
    if let Some(km) = m.km {
        conn.execute(
            "INSERT INTO odometer_reading (vehicle_id, date, km, source, maintenance_id)
             VALUES (?1, ?2, ?3, 'maintenance', ?4)",
            params![m.vehicle_id, m.date.to_string(), km, id],
        )?;
    }
    Ok(())
}

fn items_of(conn: &Connection, maintenance_id: i64) -> rusqlite::Result<Vec<MaintenanceItem>> {
    let mut stmt = conn.prepare_cached(
        "SELECT category, part, quantity, price FROM maintenance_item
         WHERE maintenance_id = ?1 ORDER BY id",
    )?;
    stmt.query_map([maintenance_id], |r| {
        let cat: String = r.get(0)?;
        Ok(MaintenanceItem {
            category: ItemCategory::parse(&cat).unwrap_or(ItemCategory::Other),
            part: r.get(1)?,
            quantity: r.get(2)?,
            price: r.get(3)?,
        })
    })?
    .collect()
}

fn row_to_maintenance(r: &Row<'_>) -> rusqlite::Result<Maintenance> {
    let date: String = r.get(2)?;
    let kind: String = r.get(5)?;
    let date = date.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Maintenance {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        date,
        km: r.get(3)?,
        provider_id: r.get(4)?,
        kind: MaintenanceKind::parse(&kind).unwrap_or(MaintenanceKind::Other),
        total_price: r.get(6)?,
        invoice_id: r.get(7)?,
        notes: r.get(8)?,
        items: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewAttachment;
    use jiff::civil::date;
    use rouage_core::{OdometerConflict, OdometerSource, Vehicle, VehicleKind};

    fn setup() -> (Store, i64) {
        let store = Store::open_in_memory().unwrap();
        let vid = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        (store, vid)
    }

    fn oil_change(vid: i64, d: jiff::civil::Date, km: u32) -> Maintenance {
        let mut m = Maintenance::new(vid, d, MaintenanceKind::Service);
        m.km = Some(km);
        m.items.push(MaintenanceItem {
            category: ItemCategory::OilChange,
            part: Some("Huile 5W30".into()),
            quantity: Some(4.5),
            price: Some(5_400),
        });
        m
    }

    #[test]
    fn history_with_items_invoice_and_reading() {
        let (store, vid) = setup();
        let invoice = store
            .add_attachment(&NewAttachment {
                file_name: "facture.pdf",
                mime_type: "application/pdf",
                data: b"%PDF-1.7",
                thumbnail: None,
            })
            .unwrap();
        let mut m = oil_change(vid, date(2025, 5, 10), 60_000);
        m.provider_id = Some(store.find_or_create_garage("Garage Martin").unwrap());
        m.invoice_id = Some(invoice);
        m.notes = Some("RAS".into());
        let id = store.insert_maintenance(&m).unwrap();
        m.id = Some(id);
        assert_eq!(store.get_maintenance(id).unwrap(), m);

        store
            .insert_maintenance(&oil_change(vid, date(2026, 5, 2), 75_000))
            .unwrap();
        let list = store.list_maintenance(vid).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].km, Some(75_000), "le plus récent d'abord");
        assert_eq!(list[1].items.len(), 1);

        let readings = store.list_odometer_readings(vid).unwrap();
        assert_eq!(readings.len(), 2);
        assert!(
            readings
                .iter()
                .all(|r| r.source == OdometerSource::Maintenance)
        );
        assert_eq!(store.current_km(vid).unwrap(), Some(75_000));

        // Corriger le km d'un entretien déplace son relevé, sans doublon.
        m.km = Some(61_000);
        m.items.clear();
        m.invoice_id = None;
        store.update_maintenance(&m).unwrap();
        let readings = store.list_odometer_readings(vid).unwrap();
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].km, 61_000);
        assert!(store.get_maintenance(id).unwrap().items.is_empty());
        assert!(
            store.attachment_info(invoice).is_err(),
            "facture orpheline effacée"
        );

        store.delete_maintenance(id).unwrap();
        assert_eq!(store.list_odometer_readings(vid).unwrap().len(), 1);
    }

    #[test]
    fn km_going_backwards_is_refused() {
        let (store, vid) = setup();
        store
            .insert_maintenance(&oil_change(vid, date(2026, 1, 1), 80_000))
            .unwrap();
        let err = store
            .insert_maintenance(&oil_change(vid, date(2026, 6, 1), 70_000))
            .unwrap_err();
        assert!(matches!(
            err,
            StorageError::Odometer(OdometerConflict::LowerThanEarlier { km: 80_000, .. })
        ));
        assert_eq!(store.list_maintenance(vid).unwrap().len(), 1);
    }

    #[test]
    fn deleting_vehicle_removes_history() {
        let (store, vid) = setup();
        store
            .insert_maintenance(&oil_change(vid, date(2026, 1, 1), 80_000))
            .unwrap();
        store.delete_vehicle(vid).unwrap();
        assert!(store.list_maintenance(vid).unwrap().is_empty());
        assert!(store.list_odometer_readings(vid).unwrap().is_empty());
    }
}
