//! Contrôles techniques (table `inspection`) et leur relevé de compteur.

use rouage_core::{Inspection, InspectionResult};
use rusqlite::{Connection, Row, params};

use crate::odometer::ReadingOwner;
use crate::{Result, StorageError, Store};

const COLUMNS: &str =
    "id, vehicle_id, date, km, provider_id, result, defects, next_due, report_id, price, pollution";

impl Store {
    /// Enregistre un contrôle et son relevé de compteur ; refusé si le km fait reculer le compteur.
    pub fn insert_inspection(&self, i: &Inspection) -> Result<i64> {
        if let Some(km) = i.km {
            self.check_odometer(i.vehicle_id, i.date, km, None)?;
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO inspection (vehicle_id, date, km, provider_id, result, defects, next_due,
                                     report_id, price, pollution)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                i.vehicle_id,
                i.date.to_string(),
                i.km,
                i.provider_id,
                i.result.as_str(),
                i.defects,
                i.next_due.map(|d| d.to_string()),
                i.report_id,
                i.price,
                i.pollution,
            ],
        )?;
        let id = tx.last_insert_rowid();
        write_reading(&tx, id, i)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn update_inspection(&self, i: &Inspection) -> Result<()> {
        let id = i.id.ok_or(StorageError::NotFound)?;
        if let Some(km) = i.km {
            self.check_odometer(i.vehicle_id, i.date, km, Some(ReadingOwner::Inspection(id)))?;
        }
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            "UPDATE inspection SET date = ?2, km = ?3, provider_id = ?4, result = ?5, defects = ?6,
                    next_due = ?7, report_id = ?8, price = ?9, pollution = ?10
             WHERE id = ?1",
            params![
                id,
                i.date.to_string(),
                i.km,
                i.provider_id,
                i.result.as_str(),
                i.defects,
                i.next_due.map(|d| d.to_string()),
                i.report_id,
                i.price,
                i.pollution,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        tx.execute(
            "DELETE FROM odometer_reading WHERE inspection_id = ?1",
            [id],
        )?;
        write_reading(&tx, id, i)?;
        tx.commit()?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn delete_inspection(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM inspection WHERE id = ?1", [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn get_inspection(&self, id: i64) -> Result<Inspection> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM inspection WHERE id = ?1"),
            [id],
            row_to_inspection,
        )?)
    }

    /// Contrôles du véhicule, le plus récent d'abord.
    pub fn list_inspections(&self, vehicle_id: i64) -> Result<Vec<Inspection>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM inspection WHERE vehicle_id = ?1 ORDER BY date DESC, id DESC"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_inspection)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn write_reading(conn: &Connection, id: i64, i: &Inspection) -> rusqlite::Result<()> {
    if let Some(km) = i.km {
        conn.execute(
            "INSERT INTO odometer_reading (vehicle_id, date, km, source, inspection_id)
             VALUES (?1, ?2, ?3, 'inspection', ?4)",
            params![i.vehicle_id, i.date.to_string(), km, id],
        )?;
    }
    Ok(())
}

fn row_to_inspection(r: &Row<'_>) -> rusqlite::Result<Inspection> {
    let date: String = r.get(2)?;
    let result: String = r.get(5)?;
    let next_due: Option<String> = r.get(7)?;
    let date = date.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Inspection {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        date,
        km: r.get(3)?,
        provider_id: r.get(4)?,
        result: InspectionResult::parse(&result).unwrap_or(InspectionResult::Pass),
        defects: r.get(6)?,
        next_due: next_due.and_then(|s| s.parse().ok()),
        report_id: r.get(8)?,
        price: r.get(9)?,
        pollution: r.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{
        Inspection, InspectionResult, OdometerConflict, OdometerSource, Vehicle, VehicleKind,
    };

    use crate::{NewAttachment, StorageError, Store};

    #[test]
    fn crud_with_reading_and_report() {
        let store = Store::open_in_memory().unwrap();
        let v = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let report = store
            .add_attachment(&NewAttachment {
                file_name: "pv.pdf",
                mime_type: "application/pdf",
                data: b"%PDF-1.7 pv",
                thumbnail: None,
            })
            .unwrap();
        let center = store
            .find_or_create_provider(rouage_core::ProviderKind::InspectionCenter, "Autosur")
            .unwrap();
        let mut ct = Inspection::new(v, date(2026, 5, 14), InspectionResult::Recheck);
        ct.km = Some(80_000);
        ct.provider_id = Some(center);
        ct.defects = Some("Feu de croisement".into());
        ct.report_id = Some(report);
        ct.price = Some(7_900);
        let id = store.insert_inspection(&ct).unwrap();
        ct.id = Some(id);
        assert_eq!(store.get_inspection(id).unwrap(), ct);
        let readings = store.list_odometer_readings(v).unwrap();
        assert_eq!(readings.len(), 1);
        assert_eq!(readings[0].source, OdometerSource::Inspection);

        // Modifier le km remplace le relevé au lieu de se heurter à l'ancien.
        ct.km = Some(79_000);
        ct.result = InspectionResult::Pass;
        store.update_inspection(&ct).unwrap();
        assert_eq!(store.list_odometer_readings(v).unwrap()[0].km, 79_000);

        // Un contrôle plus tard avec moins de km est refusé.
        let mut later = Inspection::new(v, date(2026, 7, 1), InspectionResult::Pass);
        later.km = Some(10_000);
        assert!(matches!(
            store.insert_inspection(&later),
            Err(StorageError::Odometer(
                OdometerConflict::LowerThanEarlier { .. }
            ))
        ));

        store.delete_inspection(id).unwrap();
        assert!(store.list_inspections(v).unwrap().is_empty());
        assert!(store.list_odometer_readings(v).unwrap().is_empty());
        assert!(
            store.attachment_info(report).is_err(),
            "PV supprimé avec le contrôle"
        );
    }
}
