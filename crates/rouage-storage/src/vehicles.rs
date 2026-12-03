use rouage_core::{Vehicle, VehicleKind};
use rusqlite::{Row, params};

use crate::{Result, Store, now_iso};

impl Store {
    pub fn insert_vehicle(&self, v: &Vehicle) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO vehicle (kind, name, make, model, plate, vin, purchase_date,
                                  purchase_price, purchase_km, archived, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                v.kind.as_str(),
                v.name,
                v.make,
                v.model,
                v.plate,
                v.vin,
                v.purchase_date.map(|d| d.to_string()),
                v.purchase_price,
                v.purchase_km,
                v.archived,
                now_iso(),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Véhicules actifs, par nom.
    pub fn list_vehicles(&self) -> Result<Vec<Vehicle>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, name, make, model, plate, vin, purchase_date,
                    purchase_price, purchase_km, archived
             FROM vehicle WHERE archived = 0 ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], row_to_vehicle)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn row_to_vehicle(r: &Row<'_>) -> rusqlite::Result<Vehicle> {
    let kind: String = r.get(1)?;
    let purchase_date: Option<String> = r.get(7)?;
    Ok(Vehicle {
        id: Some(r.get(0)?),
        kind: VehicleKind::parse(&kind).unwrap_or(VehicleKind::Other),
        name: r.get(2)?,
        make: r.get(3)?,
        model: r.get(4)?,
        plate: r.get(5)?,
        vin: r.get(6)?,
        purchase_date: purchase_date.and_then(|s| s.parse().ok()),
        purchase_price: r.get(8)?,
        purchase_km: r.get(9)?,
        archived: r.get(10)?,
    })
}
