//! Pleins et recharges (table `fuel_entry`) et leur relevé de compteur.

use rouage_core::{FuelEntry, FuelUnit};
use rusqlite::{Connection, Row, params};

use crate::odometer::ReadingOwner;
use crate::{Result, StorageError, Store};

const COLUMNS: &str = "id, vehicle_id, date, km, quantity, unit, price, full_tank, station";

impl Store {
    /// Enregistre un plein et son relevé ; refusé si le km fait reculer le compteur.
    pub fn insert_fuel(&self, f: &FuelEntry) -> Result<i64> {
        self.check_odometer(f.vehicle_id, f.date, f.km, None)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO fuel_entry (vehicle_id, date, km, quantity, unit, price, full_tank, station)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                f.vehicle_id,
                f.date.to_string(),
                f.km,
                f.quantity,
                f.unit.as_str(),
                f.price,
                f.full_tank,
                f.station,
            ],
        )?;
        let id = tx.last_insert_rowid();
        write_reading(&tx, id, f)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn update_fuel(&self, f: &FuelEntry) -> Result<()> {
        let id = f.id.ok_or(StorageError::NotFound)?;
        self.check_odometer(f.vehicle_id, f.date, f.km, Some(ReadingOwner::Fuel(id)))?;
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            "UPDATE fuel_entry SET date = ?2, km = ?3, quantity = ?4, unit = ?5, price = ?6,
                    full_tank = ?7, station = ?8
             WHERE id = ?1",
            params![
                id,
                f.date.to_string(),
                f.km,
                f.quantity,
                f.unit.as_str(),
                f.price,
                f.full_tank,
                f.station,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        tx.execute("DELETE FROM odometer_reading WHERE fuel_id = ?1", [id])?;
        write_reading(&tx, id, f)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_fuel(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM fuel_entry WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn get_fuel(&self, id: i64) -> Result<FuelEntry> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM fuel_entry WHERE id = ?1"),
            [id],
            row_to_fuel,
        )?)
    }

    /// Pleins du véhicule, le plus récent d'abord.
    pub fn list_fuel(&self, vehicle_id: i64) -> Result<Vec<FuelEntry>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM fuel_entry WHERE vehicle_id = ?1
             ORDER BY date DESC, km DESC, id DESC"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_fuel)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stations déjà saisies, pour les suggestions.
    pub fn fuel_stations(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT station FROM fuel_entry WHERE station IS NOT NULL AND station <> ''
             GROUP BY station ORDER BY MAX(date) DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn write_reading(conn: &Connection, id: i64, f: &FuelEntry) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO odometer_reading (vehicle_id, date, km, source, fuel_id)
         VALUES (?1, ?2, ?3, 'fuel', ?4)",
        params![f.vehicle_id, f.date.to_string(), f.km, id],
    )?;
    Ok(())
}

fn row_to_fuel(r: &Row<'_>) -> rusqlite::Result<FuelEntry> {
    let date: String = r.get(2)?;
    let unit: String = r.get(5)?;
    let date = date.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(FuelEntry {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        date,
        km: r.get(3)?,
        quantity: r.get(4)?,
        unit: FuelUnit::parse(&unit).unwrap_or_default(),
        price: r.get(6)?,
        full_tank: r.get(7)?,
        station: r.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{FuelEntry, OdometerConflict, OdometerSource, Vehicle, VehicleKind};

    use crate::{StorageError, Store};

    #[test]
    fn crud_with_reading() {
        let store = Store::open_in_memory().unwrap();
        let v = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let mut f = FuelEntry::new(v, date(2026, 3, 1), 42_000, 41.5);
        f.price = Some(7_450);
        f.station = Some("Total Lyon".into());
        let id = store.insert_fuel(&f).unwrap();
        f.id = Some(id);
        assert_eq!(store.get_fuel(id).unwrap(), f);
        let r = store.list_odometer_readings(v).unwrap();
        assert_eq!((r.len(), r[0].source), (1, OdometerSource::Fuel));

        f.km = 41_900;
        f.full_tank = false;
        store.update_fuel(&f).unwrap();
        assert_eq!(store.list_odometer_readings(v).unwrap()[0].km, 41_900);
        assert!(!store.list_fuel(v).unwrap()[0].full_tank);
        assert_eq!(store.fuel_stations().unwrap(), vec!["Total Lyon"]);

        let later = FuelEntry::new(v, date(2026, 4, 1), 10_000, 30.0);
        assert!(matches!(
            store.insert_fuel(&later),
            Err(StorageError::Odometer(
                OdometerConflict::LowerThanEarlier { .. }
            ))
        ));

        store.delete_fuel(id).unwrap();
        assert!(store.list_fuel(v).unwrap().is_empty());
        assert!(store.list_odometer_readings(v).unwrap().is_empty());
    }
}
