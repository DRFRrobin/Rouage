use jiff::civil::Date;
use rouage_core::odometer::{check_reading, current_km};
use rouage_core::{Km, OdometerReading, OdometerSource};
use rusqlite::params;

use crate::{Result, StorageError, Store};

/// Fiche qui a créé un relevé : modifier la fiche remplace son relevé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadingOwner {
    Maintenance(i64),
    Inspection(i64),
    Fuel(i64),
    /// Trajet ou état des lieux : colonne de liaison (`RecordKind::reading_link`) et fiche.
    Record(&'static str, i64),
}

impl ReadingOwner {
    /// Colonne de `odometer_reading` qui relie un relevé à sa fiche, et l'id de la fiche.
    fn link(self) -> (&'static str, i64) {
        match self {
            Self::Maintenance(id) => ("maintenance_id", id),
            Self::Inspection(id) => ("inspection_id", id),
            Self::Fuel(id) => ("fuel_id", id),
            Self::Record(column, id) => (column, id),
        }
    }
}

impl Store {
    /// Relevés du véhicule, du plus ancien au plus récent.
    pub fn list_odometer_readings(&self, vehicle_id: i64) -> Result<Vec<OdometerReading>> {
        self.readings_except(vehicle_id, None)
    }

    /// Relevés du véhicule sauf celui créé par la fiche `owner`.
    pub(crate) fn readings_except(
        &self,
        vehicle_id: i64,
        owner: Option<ReadingOwner>,
    ) -> Result<Vec<OdometerReading>> {
        let (column, id) = owner.map_or(("id", -1), ReadingOwner::link);
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, date, km, source FROM odometer_reading
             WHERE vehicle_id = ?1 AND {column} IS NOT ?2
             ORDER BY date, km, id"
        ))?;
        let rows = stmt.query_map(params![vehicle_id, id], |r| {
            let date: String = r.get(1)?;
            let source: String = r.get(3)?;
            Ok((r.get::<_, i64>(0)?, date, r.get::<_, Km>(2)?, source))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, date, km, source) = row?;
            let Ok(date) = date.parse() else { continue };
            out.push(OdometerReading {
                id: Some(id),
                date,
                km,
                source: OdometerSource::parse(&source).unwrap_or(OdometerSource::Manual),
            });
        }
        Ok(out)
    }

    /// Vérifie qu'un relevé `km` au `date` ne fait pas reculer le compteur.
    pub(crate) fn check_odometer(
        &self,
        vehicle_id: i64,
        date: Date,
        km: Km,
        ignore: Option<ReadingOwner>,
    ) -> Result<()> {
        if date > jiff::ZonedDateTime::now().date() {
            return Err(StorageError::FutureReading(date));
        }
        let mut readings = self.readings_except(vehicle_id, ignore)?;
        // Le compteur à l'achat compte comme un relevé.
        let v = self.get_vehicle(vehicle_id)?;
        if let (Some(date), Some(km)) = (v.purchase_date, v.purchase_km) {
            readings.push(OdometerReading {
                id: None,
                date,
                km,
                source: OdometerSource::Manual,
            });
        }
        check_reading(&readings, date, km, None).map_err(StorageError::Odometer)
    }

    /// Saisie rapide « km actuel ». Refusée si elle contredit l'historique.
    pub fn add_manual_reading(&self, vehicle_id: i64, date: Date, km: Km) -> Result<i64> {
        self.check_odometer(vehicle_id, date, km, None)?;
        self.conn.execute(
            "INSERT INTO odometer_reading (vehicle_id, date, km, source) VALUES (?1, ?2, ?3, 'manual')",
            params![vehicle_id, date.to_string(), km],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Supprime un relevé saisi à la main (ceux des entretiens suivent leur entretien).
    pub fn delete_manual_reading(&self, reading_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM odometer_reading WHERE id = ?1 AND source = 'manual'",
            [reading_id],
        )?;
        Ok(())
    }

    /// Kilométrage actuel : le plus grand relevé, ou le km à l'achat.
    pub fn current_km(&self, vehicle_id: i64) -> Result<Option<Km>> {
        let purchase_km: Option<Km> = self.conn.query_row(
            "SELECT purchase_km FROM vehicle WHERE id = ?1",
            [vehicle_id],
            |r| r.get(0),
        )?;
        Ok(current_km(
            &self.list_odometer_readings(vehicle_id)?,
            purchase_km,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use rouage_core::{OdometerConflict, Vehicle, VehicleKind};

    #[test]
    fn future_and_below_purchase_are_refused() {
        let store = Store::open_in_memory().unwrap();
        let mut v = Vehicle::new(VehicleKind::Car, "Clio");
        v.purchase_date = Some(date(2025, 6, 1));
        v.purchase_km = Some(80_000);
        let vid = store.insert_vehicle(&v).unwrap();
        assert!(matches!(
            store.add_manual_reading(vid, date(2962, 1, 1), 90_000),
            Err(StorageError::FutureReading(_))
        ));
        assert!(matches!(
            store.add_manual_reading(vid, date(2025, 7, 1), 8_000),
            Err(StorageError::Odometer(OdometerConflict::LowerThanEarlier {
                km: 80_000,
                ..
            }))
        ));
        store
            .add_manual_reading(vid, date(2025, 7, 1), 81_000)
            .unwrap();
        // Avant l'achat : carnet repris du propriétaire précédent.
        store
            .add_manual_reading(vid, date(2024, 7, 1), 70_000)
            .unwrap();
    }

    #[test]
    fn manual_readings_are_checked() {
        let store = Store::open_in_memory().unwrap();
        let mut v = Vehicle::new(VehicleKind::Car, "Clio");
        v.purchase_km = Some(10_000);
        let vid = store.insert_vehicle(&v).unwrap();
        assert_eq!(store.current_km(vid).unwrap(), Some(10_000));

        store
            .add_manual_reading(vid, date(2026, 1, 1), 20_000)
            .unwrap();
        let err = store
            .add_manual_reading(vid, date(2026, 2, 1), 19_000)
            .unwrap_err();
        assert!(matches!(
            err,
            StorageError::Odometer(OdometerConflict::LowerThanEarlier { km: 20_000, .. })
        ));
        let id = store
            .add_manual_reading(vid, date(2026, 3, 1), 25_000)
            .unwrap();
        assert_eq!(store.current_km(vid).unwrap(), Some(25_000));
        store.delete_manual_reading(id).unwrap();
        assert_eq!(store.current_km(vid).unwrap(), Some(20_000));
    }
}
