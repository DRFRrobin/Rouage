//! Jeux de pneus (table `tire_set`).

use rouage_core::{TireSeason, TireSet};
use rusqlite::{Row, params};

use crate::{Result, StorageError, Store};

const COLUMNS: &str = "id, vehicle_id, size, brand, model, season, dot, mounted_date, \
                       mounted_km, removed_date, removed_km, tread_mm, tread_date, price, notes";

fn date_col(r: &Row<'_>, i: usize) -> rusqlite::Result<jiff::civil::Date> {
    let s: String = r.get(i)?;
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn opt_date(r: &Row<'_>, i: usize) -> rusqlite::Result<Option<jiff::civil::Date>> {
    let s: Option<String> = r.get(i)?;
    Ok(s.and_then(|s| s.parse().ok()))
}

impl Store {
    pub fn insert_tire_set(&self, t: &TireSet) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO tire_set (vehicle_id, size, brand, model, season, dot, mounted_date,
                                   mounted_km, removed_date, removed_km, tread_mm, tread_date,
                                   price, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                t.vehicle_id,
                t.dimension,
                t.brand,
                t.model,
                t.season.as_str(),
                t.dot,
                t.mounted_date.to_string(),
                t.mounted_km,
                t.removed_date.map(|d| d.to_string()),
                t.removed_km,
                t.tread_mm,
                t.tread_date.map(|d| d.to_string()),
                t.price,
                t.notes,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_tire_set(&self, t: &TireSet) -> Result<()> {
        let id = t.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE tire_set SET size = ?2, brand = ?3, model = ?4, season = ?5, dot = ?6,
                    mounted_date = ?7, mounted_km = ?8, removed_date = ?9, removed_km = ?10,
                    tread_mm = ?11, tread_date = ?12, price = ?13, notes = ?14
             WHERE id = ?1",
            params![
                id,
                t.dimension,
                t.brand,
                t.model,
                t.season.as_str(),
                t.dot,
                t.mounted_date.to_string(),
                t.mounted_km,
                t.removed_date.map(|d| d.to_string()),
                t.removed_km,
                t.tread_mm,
                t.tread_date.map(|d| d.to_string()),
                t.price,
                t.notes,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    pub fn delete_tire_set(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM tire_set WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn get_tire_set(&self, id: i64) -> Result<TireSet> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM tire_set WHERE id = ?1"),
            [id],
            row_to_tire_set,
        )?)
    }

    /// Jeux du véhicule : montés d'abord, puis du plus récent au plus ancien.
    pub fn list_tire_sets(&self, vehicle_id: i64) -> Result<Vec<TireSet>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM tire_set WHERE vehicle_id = ?1
             ORDER BY removed_date IS NOT NULL, mounted_date DESC, id DESC"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_tire_set)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Dimensions et marques déjà saisies, pour les suggestions.
    pub fn tire_suggestions(&self) -> Result<(Vec<String>, Vec<String>)> {
        let list = |col: &str| -> Result<Vec<String>> {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT DISTINCT {col} FROM tire_set WHERE {col} IS NOT NULL AND {col} != ''
                 ORDER BY {col} COLLATE NOCASE"
            ))?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        Ok((list("size")?, list("brand")?))
    }
}

fn row_to_tire_set(r: &Row<'_>) -> rusqlite::Result<TireSet> {
    let season: Option<String> = r.get(5)?;
    Ok(TireSet {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        dimension: r.get(2)?,
        brand: r.get(3)?,
        model: r.get(4)?,
        season: season
            .as_deref()
            .and_then(TireSeason::parse)
            .unwrap_or_default(),
        dot: r.get(6)?,
        mounted_date: date_col(r, 7)?,
        mounted_km: r.get(8)?,
        removed_date: opt_date(r, 9)?,
        removed_km: r.get(10)?,
        tread_mm: r.get(11)?,
        tread_date: opt_date(r, 12)?,
        price: r.get(13)?,
        notes: r.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{TireSeason, TireSet, Vehicle, VehicleKind};

    use crate::Store;

    #[test]
    fn tire_sets() {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let mut summer = TireSet::new(v, date(2024, 4, 1));
        summer.dimension = Some("205/55 R16 91V".into());
        summer.brand = Some("Michelin".into());
        summer.dot = Some("0824".into());
        summer.mounted_km = Some(50_000);
        summer.removed_date = Some(date(2024, 11, 1));
        summer.removed_km = Some(58_000);
        summer.tread_mm = Some(5.5);
        summer.tread_date = Some(date(2024, 11, 1));
        summer.price = Some(52_000);
        summer.id = Some(s.insert_tire_set(&summer).unwrap());
        assert_eq!(s.get_tire_set(summer.id.unwrap()).unwrap(), summer);

        let mut winter = TireSet::new(v, date(2024, 11, 1));
        winter.season = TireSeason::Winter;
        winter.brand = Some("Nokian".into());
        winter.id = Some(s.insert_tire_set(&winter).unwrap());
        // Le jeu monté passe en premier.
        let list = s.list_tire_sets(v).unwrap();
        assert_eq!(list[0].id, winter.id);
        winter.tread_mm = Some(7.0);
        s.update_tire_set(&winter).unwrap();
        assert_eq!(
            s.get_tire_set(winter.id.unwrap()).unwrap().tread_mm,
            Some(7.0)
        );
        let (dims, brands) = s.tire_suggestions().unwrap();
        assert_eq!(dims, vec!["205/55 R16 91V"]);
        assert_eq!(brands, vec!["Michelin", "Nokian"]);
        s.delete_tire_set(summer.id.unwrap()).unwrap();
        assert_eq!(s.list_tire_sets(v).unwrap().len(), 1);
    }
}
