//! Règles d'alerte (table `reminder_rule`) et dernier entretien de chaque catégorie.

use jiff::civil::Date;
use rouage_core::alert::{LastEvent, ReminderRule};
use rouage_core::reminders::StoredRule;
use rouage_core::{ItemCategory, Km};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, StorageError, Store};

const COLUMNS: &str =
    "id, vehicle_id, category, label, interval_days, interval_km, warn_days, warn_km, active";

impl Store {
    /// Règles du véhicule, dans l'ordre de création.
    pub fn list_rules(&self, vehicle_id: i64) -> Result<Vec<StoredRule>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM reminder_rule WHERE vehicle_id = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_rule)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_rule(&self, id: i64) -> Result<StoredRule> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM reminder_rule WHERE id = ?1"),
            [id],
            row_to_rule,
        )?)
    }

    pub fn insert_rule(&self, r: &StoredRule) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO reminder_rule (vehicle_id, category, label, interval_days, interval_km,
                                        warn_days, warn_km, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                r.vehicle_id,
                r.category.as_str(),
                r.label,
                r.rule.interval_days,
                r.rule.interval_km,
                r.rule.warn_days,
                r.rule.warn_km,
                r.active
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_rule(&self, r: &StoredRule) -> Result<()> {
        let id = r.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE reminder_rule SET category = ?2, label = ?3, interval_days = ?4,
                    interval_km = ?5, warn_days = ?6, warn_km = ?7, active = ?8
             WHERE id = ?1",
            params![
                id,
                r.category.as_str(),
                r.label,
                r.rule.interval_days,
                r.rule.interval_km,
                r.rule.warn_days,
                r.rule.warn_km,
                r.active
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    pub fn delete_rule(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM reminder_rule WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Dernier entretien du véhicule comportant une ligne de la catégorie (date et compteur).
    pub fn last_item_event(
        &self,
        vehicle_id: i64,
        category: ItemCategory,
    ) -> Result<Option<LastEvent>> {
        let row: Option<(String, Option<Km>)> = self
            .conn
            .query_row(
                "SELECT m.date, m.km FROM maintenance m
                 WHERE m.vehicle_id = ?1 AND EXISTS (
                     SELECT 1 FROM maintenance_item i
                     WHERE i.maintenance_id = m.id AND i.category = ?2)
                 ORDER BY m.date DESC, m.km DESC LIMIT 1",
                params![vehicle_id, category.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(d, km)| d.parse::<Date>().ok().map(|date| LastEvent { date, km })))
    }
}

fn row_to_rule(r: &Row<'_>) -> rusqlite::Result<StoredRule> {
    let category: String = r.get(2)?;
    Ok(StoredRule {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        category: ItemCategory::parse(&category).unwrap_or(ItemCategory::Other),
        label: r.get(3)?,
        rule: ReminderRule {
            interval_days: r.get(4)?,
            interval_km: r.get(5)?,
            warn_days: r.get(6)?,
            warn_km: r.get(7)?,
        },
        active: r.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::reminders::{StoredRule, TEMPLATES};
    use rouage_core::{
        ItemCategory, Maintenance, MaintenanceItem, MaintenanceKind, Vehicle, VehicleKind,
    };

    use crate::Store;

    #[test]
    fn rules_crud_and_last_event() {
        let store = Store::open_in_memory().unwrap();
        let v = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let mut rule = StoredRule {
            id: None,
            vehicle_id: v,
            category: ItemCategory::OilChange,
            label: None,
            rule: TEMPLATES[0].rule(),
            active: true,
        };
        let id = store.insert_rule(&rule).unwrap();
        rule.id = Some(id);
        assert_eq!(store.get_rule(id).unwrap(), rule);
        rule.rule.interval_km = None;
        rule.label = Some("Vidange (huile longue durée)".into());
        store.update_rule(&rule).unwrap();
        assert_eq!(store.list_rules(v).unwrap(), [rule.clone()]);

        assert_eq!(
            store.last_item_event(v, ItemCategory::OilChange).unwrap(),
            None
        );
        for (d, km) in [(date(2025, 1, 5), 40_000), (date(2026, 2, 1), 52_000)] {
            let mut m = Maintenance::new(v, d, MaintenanceKind::Service);
            m.km = Some(km);
            m.items.push(MaintenanceItem {
                category: ItemCategory::OilChange,
                part: None,
                quantity: None,
                price: None,
            });
            store.insert_maintenance(&m).unwrap();
        }
        let last = store
            .last_item_event(v, ItemCategory::OilChange)
            .unwrap()
            .unwrap();
        assert_eq!((last.date, last.km), (date(2026, 2, 1), Some(52_000)));
        assert_eq!(
            store.last_item_event(v, ItemCategory::Brakes).unwrap(),
            None
        );

        store.delete_rule(id).unwrap();
        assert!(store.list_rules(v).unwrap().is_empty());
    }
}
