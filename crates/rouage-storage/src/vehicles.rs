use rouage_core::{DistanceUnit, Energy, Vehicle, VehicleKind};
use rusqlite::{Row, params};

use crate::{Result, StorageError, Store, now_iso};

const COLUMNS: &str = "id, kind, name, make, model, plate, vin, energy, distance_unit,
                       purchase_date, purchase_price, purchase_km, main_photo_id, archived,
                       first_registration, monthly_payment, estimated_value, sale_date,
                       sale_price, yearly_budget";

impl Store {
    pub fn insert_vehicle(&self, v: &Vehicle) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO vehicle (kind, name, make, model, plate, vin, energy, distance_unit,
                                  purchase_date, purchase_price, purchase_km, main_photo_id,
                                  archived, created_at, first_registration, monthly_payment,
                                  estimated_value, sale_date, sale_price, yearly_budget)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20)",
            params![
                v.kind.as_str(),
                v.name,
                v.make,
                v.model,
                v.plate,
                v.vin,
                v.energy.map(Energy::as_str),
                v.distance_unit.as_str(),
                v.purchase_date.map(|d| d.to_string()),
                v.purchase_price,
                v.purchase_km,
                v.main_photo_id,
                v.archived,
                now_iso(),
                v.first_registration.map(|d| d.to_string()),
                v.monthly_payment,
                v.estimated_value,
                v.sale_date.map(|d| d.to_string()),
                v.sale_price,
                v.yearly_budget,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Enregistre la fiche `v` (son `id` doit être renseigné).
    pub fn update_vehicle(&self, v: &Vehicle) -> Result<()> {
        let id = v.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE vehicle SET kind = ?2, name = ?3, make = ?4, model = ?5, plate = ?6, vin = ?7,
                    energy = ?8, distance_unit = ?9, purchase_date = ?10, purchase_price = ?11,
                    purchase_km = ?12, main_photo_id = ?13, archived = ?14,
                    first_registration = ?15, monthly_payment = ?16, estimated_value = ?17,
                    sale_date = ?18, sale_price = ?19, yearly_budget = ?20
             WHERE id = ?1",
            params![
                id,
                v.kind.as_str(),
                v.name,
                v.make,
                v.model,
                v.plate,
                v.vin,
                v.energy.map(Energy::as_str),
                v.distance_unit.as_str(),
                v.purchase_date.map(|d| d.to_string()),
                v.purchase_price,
                v.purchase_km,
                v.main_photo_id,
                v.archived,
                v.first_registration.map(|d| d.to_string()),
                v.monthly_payment,
                v.estimated_value,
                v.sale_date.map(|d| d.to_string()),
                v.sale_price,
                v.yearly_budget,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    pub fn get_vehicle(&self, id: i64) -> Result<Vehicle> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM vehicle WHERE id = ?1"),
            [id],
            row_to_vehicle,
        )?)
    }

    /// Véhicules actifs, par nom.
    pub fn list_vehicles(&self) -> Result<Vec<Vehicle>> {
        self.list_vehicles_filtered(false)
    }

    /// Tous les véhicules, actifs d'abord puis archivés, chacun par nom.
    pub fn list_all_vehicles(&self) -> Result<Vec<Vehicle>> {
        self.list_vehicles_filtered(true)
    }

    fn list_vehicles_filtered(&self, include_archived: bool) -> Result<Vec<Vehicle>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM vehicle WHERE archived = 0 OR ?1
             ORDER BY archived, name COLLATE NOCASE"
        ))?;
        let rows = stmt.query_map([include_archived], row_to_vehicle)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_vehicle_archived(&self, id: i64, archived: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE vehicle SET archived = ?2 WHERE id = ?1",
            params![id, archived],
        )?;
        Ok(())
    }

    /// Supprime le véhicule, tout son historique, et les pièces jointes qui ne servent plus.
    pub fn delete_vehicle(&self, id: i64) -> Result<()> {
        let tx = self.write()?;
        tx.execute("DELETE FROM vehicle WHERE id = ?1", [id])?;
        tx.commit()?;
        self.purge_orphan_attachments()?;
        Ok(())
    }
}

fn row_to_vehicle(r: &Row<'_>) -> rusqlite::Result<Vehicle> {
    let kind: String = r.get(1)?;
    let energy: Option<String> = r.get(7)?;
    let unit: String = r.get(8)?;
    let purchase_date: Option<String> = r.get(9)?;
    let first_registration: Option<String> = r.get(14)?;
    let sale_date: Option<String> = r.get(17)?;
    Ok(Vehicle {
        id: Some(r.get(0)?),
        kind: VehicleKind::parse(&kind).unwrap_or(VehicleKind::Other),
        name: r.get(2)?,
        make: r.get(3)?,
        model: r.get(4)?,
        plate: r.get(5)?,
        vin: r.get(6)?,
        energy: energy.and_then(|e| Energy::parse(&e)),
        distance_unit: DistanceUnit::parse(&unit).unwrap_or_default(),
        purchase_date: purchase_date.and_then(|s| s.parse().ok()),
        purchase_price: r.get(10)?,
        purchase_km: r.get(11)?,
        main_photo_id: r.get(12)?,
        archived: r.get(13)?,
        monthly_payment: r.get(15)?,
        estimated_value: r.get(16)?,
        sale_date: sale_date.and_then(|s| s.parse().ok()),
        sale_price: r.get(18)?,
        yearly_budget: r.get(19)?,
        first_registration: first_registration.and_then(|s| s.parse().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn full_record_round_trips_and_archives() {
        let store = Store::open_in_memory().unwrap();
        let mut v = Vehicle::new(VehicleKind::Motorcycle, "MT-07");
        v.make = Some("Yamaha".into());
        v.plate = Some("AB-123-CD".into());
        v.vin = Some("JYARM0000A1234567".into());
        v.energy = Some(Energy::Petrol);
        v.distance_unit = DistanceUnit::Miles;
        v.purchase_date = Some(date(2021, 4, 2));
        v.purchase_price = Some(650_000);
        v.monthly_payment = Some(19_900);
        v.estimated_value = Some(500_000);
        v.sale_date = Some(date(2026, 5, 4));
        v.sale_price = Some(480_000);
        v.yearly_budget = Some(150_000);
        v.purchase_km = Some(1_200);
        v.first_registration = Some(date(2020, 3, 15));
        let id = store.insert_vehicle(&v).unwrap();
        v.id = Some(id);
        assert_eq!(store.get_vehicle(id).unwrap(), v);

        v.name = "La MT".into();
        v.energy = None;
        store.update_vehicle(&v).unwrap();
        assert_eq!(store.get_vehicle(id).unwrap(), v);

        store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        store.set_vehicle_archived(id, true).unwrap();
        assert_eq!(store.list_vehicles().unwrap().len(), 1);
        let all = store.list_all_vehicles().unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[1].archived, "les archivés viennent en dernier");

        store.delete_vehicle(id).unwrap();
        assert!(matches!(store.get_vehicle(id), Err(StorageError::NotFound)));
        let mut ghost = v.clone();
        ghost.id = Some(id);
        assert!(matches!(
            store.update_vehicle(&ghost),
            Err(StorageError::NotFound)
        ));
    }
}
