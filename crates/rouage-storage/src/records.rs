//! Fiches simples (voir `rouage_core::record`) : une table par type, les mêmes opérations.

use rouage_core::record::{FieldType, FieldValue, Record, RecordKind};
use rusqlite::types::Value;
use rusqlite::{Connection, Row, params};

use crate::odometer::ReadingOwner;
use crate::{Result, StorageError, Store};

fn columns(kind: RecordKind) -> Vec<&'static str> {
    kind.fields().iter().map(|f| f.key).collect()
}

fn to_sql(v: Option<&FieldValue>) -> Value {
    match v {
        None => Value::Null,
        Some(FieldValue::Text(s)) => Value::Text(s.clone()),
        Some(FieldValue::Int(i)) => Value::Integer(*i),
        Some(FieldValue::Date(d)) => Value::Text(d.to_string()),
    }
}

/// Valeurs à écrire : le véhicule (s'il y en a un), les champs puis le document joint.
fn values(r: &Record) -> Vec<Value> {
    let mut out = Vec::new();
    if r.kind.per_vehicle() {
        out.push(r.vehicle_id.map_or(Value::Null, Value::Integer));
    }
    for f in r.kind.fields() {
        out.push(match (r.values.get(f.key), f.kind) {
            // Un choix a toujours une valeur : la première de la liste par défaut.
            (None, FieldType::Choice(codes)) => Value::Text(codes[0].into()),
            (v, _) => to_sql(v),
        });
    }
    out.push(r.file_id.map_or(Value::Null, Value::Integer));
    out
}

fn written_columns(kind: RecordKind) -> Vec<&'static str> {
    let mut out = Vec::new();
    if kind.per_vehicle() {
        out.push("vehicle_id");
    }
    out.extend(columns(kind));
    out.push("file_id");
    out
}

fn select(kind: RecordKind) -> String {
    let vehicle = if kind.per_vehicle() {
        "vehicle_id"
    } else {
        "NULL"
    };
    format!(
        "SELECT id, {vehicle}, file_id, {} FROM {}",
        columns(kind).join(", "),
        kind.table()
    )
}

fn from_row(kind: RecordKind, row: &Row<'_>) -> rusqlite::Result<Record> {
    let mut r = Record::new(kind, None);
    r.id = Some(row.get(0)?);
    r.vehicle_id = row.get(1)?;
    r.file_id = row.get(2)?;
    for (i, f) in kind.fields().iter().enumerate() {
        let value = match (row.get::<_, Value>(i + 3)?, f.kind) {
            // Une date illisible (fichier modifié à la main) est laissée vide.
            (Value::Text(s), FieldType::Date) => s.parse().ok().map(FieldValue::Date),
            (Value::Text(s), _) => Some(FieldValue::Text(s)),
            (Value::Integer(n), _) => Some(FieldValue::Int(n)),
            _ => None,
        };
        r.set(f.key, value);
    }
    Ok(r)
}

fn write_reading(conn: &Connection, id: i64, r: &Record) -> rusqlite::Result<()> {
    if let (Some(link), Some(vehicle), Some(km), Some(date)) = (
        r.kind.reading_link(),
        r.vehicle_id,
        r.odometer(),
        r.date("date"),
    ) {
        conn.execute(
            &format!(
                "INSERT INTO odometer_reading (vehicle_id, date, km, source, {link})
                 VALUES (?1, ?2, ?3, 'manual', ?4)"
            ),
            params![vehicle, date.to_string(), km, id],
        )?;
    }
    Ok(())
}

impl Store {
    /// Enregistre une fiche, nouvelle ou modifiée, et son relevé de compteur ; refusé si le
    /// kilométrage contredit l'historique.
    pub fn save_record(&self, r: &Record) -> Result<i64> {
        if let (Some(link), Some(vehicle), Some(km), Some(date)) = (
            r.kind.reading_link(),
            r.vehicle_id,
            r.odometer(),
            r.date("date"),
        ) {
            let owner = r.id.map(|id| ReadingOwner::Record(link, id));
            self.check_odometer(vehicle, date, km, owner)?;
        }
        let table = r.kind.table();
        let names = written_columns(r.kind);
        let mut args = values(r);
        let tx = self.conn.unchecked_transaction()?;
        let id = match r.id {
            None => {
                let marks: Vec<String> = (1..=names.len()).map(|i| format!("?{i}")).collect();
                tx.execute(
                    &format!(
                        "INSERT INTO {table} ({}) VALUES ({})",
                        names.join(", "),
                        marks.join(", ")
                    ),
                    rusqlite::params_from_iter(args),
                )?;
                tx.last_insert_rowid()
            }
            Some(id) => {
                let sets: Vec<String> = names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| format!("{n} = ?{}", i + 1))
                    .collect();
                args.push(Value::Integer(id));
                let n = tx.execute(
                    &format!(
                        "UPDATE {table} SET {} WHERE id = ?{}",
                        sets.join(", "),
                        args.len()
                    ),
                    rusqlite::params_from_iter(args),
                )?;
                if n == 0 {
                    return Err(StorageError::NotFound);
                }
                if let Some(link) = r.kind.reading_link() {
                    tx.execute(
                        &format!("DELETE FROM odometer_reading WHERE {link} = ?1"),
                        [id],
                    )?;
                }
                id
            }
        };
        write_reading(&tx, id, r)?;
        tx.commit()?;
        self.purge_orphan_attachments()?;
        Ok(id)
    }

    pub fn delete_record(&self, kind: RecordKind, id: i64) -> Result<()> {
        self.conn
            .execute(&format!("DELETE FROM {} WHERE id = ?1", kind.table()), [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn get_record(&self, kind: RecordKind, id: i64) -> Result<Record> {
        Ok(self
            .conn
            .query_row(&format!("{} WHERE id = ?1", select(kind)), [id], |r| {
                from_row(kind, r)
            })?)
    }

    /// Fiches d'un véhicule, ou de tout le fichier (`None`) : par date, la plus récente d'abord,
    /// ou par nom.
    pub fn list_records(&self, kind: RecordKind, vehicle_id: Option<i64>) -> Result<Vec<Record>> {
        let filter = if kind.per_vehicle() && vehicle_id.is_some() {
            "WHERE vehicle_id = ?1"
        } else {
            "WHERE ?1 IS ?1"
        };
        let order = match kind {
            RecordKind::Driver | RecordKind::Part => "name COLLATE NOCASE",
            _ => "date DESC",
        };
        let mut stmt = self.conn.prepare(&format!(
            "{} {filter} ORDER BY {order}, id DESC",
            select(kind)
        ))?;
        let rows = stmt.query_map([vehicle_id], |r| from_row(kind, r))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Noms de conducteurs connus : fiches, puis noms saisis ailleurs.
    pub fn driver_names(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT n FROM (
                 SELECT name AS n FROM driver
                 UNION SELECT driver FROM fine UNION SELECT driver FROM trip
                 UNION SELECT driver FROM handover UNION SELECT driver FROM claim)
             WHERE n IS NOT NULL AND n <> '' ORDER BY n COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{Vehicle, VehicleKind};

    use super::*;
    use crate::NewAttachment;

    fn setup() -> (Store, i64) {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        (s, v)
    }

    /// Une fiche dont tous les champs sont remplis.
    fn full(kind: RecordKind, vehicle: i64) -> Record {
        let mut r = Record::new(kind, Some(vehicle));
        for (i, f) in kind.fields().iter().enumerate() {
            let v = match f.kind {
                FieldType::Date => FieldValue::Date(date(2026, 3, 1)),
                FieldType::Choice(codes) => FieldValue::Text(codes[codes.len() - 1].into()),
                FieldType::Amount | FieldType::Number | FieldType::Odometer => {
                    FieldValue::Int(1_000 + i as i64)
                }
                _ => FieldValue::Text(format!("texte {i}")),
            };
            r.set(f.key, Some(v));
        }
        r
    }

    #[test]
    fn every_kind_round_trips() {
        let (s, v) = setup();
        for kind in RecordKind::ALL {
            let mut r = full(kind, v);
            r.id = Some(s.save_record(&r).unwrap());
            assert_eq!(s.get_record(kind, r.id.unwrap()).unwrap(), r, "{kind:?}");
            // Champs facultatifs vidés.
            for f in kind.fields().iter().filter(|f| !f.required) {
                if !matches!(f.kind, FieldType::Choice(_)) {
                    r.set(f.key, None);
                }
            }
            s.save_record(&r).unwrap();
            assert_eq!(s.list_records(kind, Some(v)).unwrap(), [r.clone()]);
            assert_eq!(s.list_records(kind, None).unwrap(), [r.clone()]);
            s.delete_record(kind, r.id.unwrap()).unwrap();
            assert!(s.list_records(kind, Some(v)).unwrap().is_empty());
        }
    }

    #[test]
    fn deletion_can_be_undone_with_its_file_and_reading() {
        let (s, v) = setup();
        let mut r = full(RecordKind::Handover, v);
        r.file_id = Some(
            s.add_attachment(&NewAttachment {
                file_name: "etat.pdf",
                mime_type: "application/pdf",
                data: b"%PDF",
                thumbnail: None,
            })
            .unwrap(),
        );
        r.id = Some(s.save_record(&r).unwrap());
        let km = r.odometer();
        assert_eq!(s.current_km(v).unwrap(), km);

        let trash = s.snapshot("handover", r.id.unwrap()).unwrap();
        s.delete_record(RecordKind::Handover, r.id.unwrap())
            .unwrap();
        assert_eq!(s.current_km(v).unwrap(), None);
        assert!(s.attachment_info(r.file_id.unwrap()).is_err());

        s.restore(&trash).unwrap();
        assert_eq!(
            s.get_record(RecordKind::Handover, r.id.unwrap()).unwrap(),
            r
        );
        assert_eq!(s.current_km(v).unwrap(), km);
        assert!(s.attachment_info(r.file_id.unwrap()).is_ok());
    }

    #[test]
    fn a_trip_cannot_turn_the_odometer_back() {
        let (s, v) = setup();
        s.add_manual_reading(v, date(2026, 2, 1), 50_000).unwrap();
        let mut t = Record::new(RecordKind::Trip, Some(v));
        t.set("date", Some(FieldValue::Date(date(2026, 3, 1))));
        t.set("end_km", Some(FieldValue::Int(49_000)));
        assert!(matches!(s.save_record(&t), Err(StorageError::Odometer(_))));
        t.set("end_km", Some(FieldValue::Int(50_200)));
        t.id = Some(s.save_record(&t).unwrap());
        // Une correction à la baisse ne se heurte pas à son propre relevé.
        t.set("end_km", Some(FieldValue::Int(50_100)));
        s.save_record(&t).unwrap();
        assert_eq!(s.current_km(v).unwrap(), Some(50_100));
        assert_eq!(s.list_odometer_readings(v).unwrap().len(), 2);
    }

    #[test]
    fn known_drivers_are_listed_once() {
        let (s, v) = setup();
        for kind in [RecordKind::Trip, RecordKind::Claim] {
            let mut r = Record::new(kind, Some(v));
            r.set("date", Some(FieldValue::Date(date(2026, 3, 1))));
            r.set("driver", Some(FieldValue::Text("Julie".into())));
            s.save_record(&r).unwrap();
        }
        let mut d = Record::new(RecordKind::Driver, None);
        d.set("name", Some(FieldValue::Text("Ali".into())));
        s.save_record(&d).unwrap();
        assert_eq!(s.driver_names().unwrap(), ["Ali", "Julie"]);
    }
}
