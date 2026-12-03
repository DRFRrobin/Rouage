//! Carte grise (table `registration_card`) : une par véhicule, la plus récente fait foi.

use rouage_core::RegistrationCard;
use rouage_core::input::{format_date, parse_date};
use rouage_core::registration::{FIELDS, FieldKind};
use rusqlite::OptionalExtension;
use rusqlite::types::Value;

use crate::{Result, Store};

/// Valeur d'écran vers valeur stockée : dates en ISO, entiers en INTEGER.
fn to_sql(kind: FieldKind, v: Option<&str>) -> Value {
    let Some(v) = v else { return Value::Null };
    match kind {
        FieldKind::Date => match parse_date(v) {
            Ok(Some(d)) => Value::Text(d.to_string()),
            _ => Value::Text(v.to_string()),
        },
        FieldKind::Int => v
            .parse::<i64>()
            .map_or_else(|_| Value::Text(v.to_string()), Value::Integer),
        _ => Value::Text(v.to_string()),
    }
}

fn from_sql(kind: FieldKind, v: Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Integer(i) => Some(i.to_string()),
        Value::Real(r) => Some(r.to_string()),
        Value::Text(t) if kind == FieldKind::Date => {
            Some(t.parse::<jiff::civil::Date>().map(format_date).unwrap_or(t))
        }
        Value::Text(t) => Some(t),
        Value::Blob(_) => None,
    }
    .filter(|s| !s.is_empty())
}

/// Confiances OCR, stockées en JSON simple `{"A":0.95,"E":0.4}`.
fn confidence_json(card: &RegistrationCard) -> Option<String> {
    if card.confidence.is_empty() {
        return None;
    }
    let body: Vec<String> = card
        .confidence
        .iter()
        .map(|(k, v)| format!("\"{k}\":{v:.2}"))
        .collect();
    Some(format!("{{{}}}", body.join(",")))
}

fn parse_confidence(card: &mut RegistrationCard, json: &str) {
    let body = json.trim().trim_start_matches('{').trim_end_matches('}');
    for pair in body.split(',') {
        let Some((k, v)) = pair.split_once(':') else {
            continue;
        };
        let k = k.trim().trim_matches('"');
        if let (Some(def), Ok(v)) = (FIELDS.iter().find(|f| f.code == k), v.trim().parse()) {
            card.confidence.insert(def.code, v);
        }
    }
}

impl Store {
    /// Carte grise du véhicule, s'il en a une.
    pub fn get_registration(&self, vehicle_id: i64) -> Result<Option<RegistrationCard>> {
        let columns: Vec<&str> = FIELDS.iter().map(|f| f.column).collect();
        let sql = format!(
            "SELECT id, scan_id, ocr_confidence, validated_at, {} FROM registration_card
             WHERE vehicle_id = ?1 ORDER BY id DESC LIMIT 1",
            columns.join(", ")
        );
        let card = self
            .conn
            .query_row(&sql, [vehicle_id], |row| {
                let mut card = RegistrationCard::new(vehicle_id);
                card.id = Some(row.get(0)?);
                card.scan_id = row.get(1)?;
                if let Some(json) = row.get::<_, Option<String>>(2)? {
                    parse_confidence(&mut card, &json);
                }
                card.validated_at = row
                    .get::<_, Option<String>>(3)?
                    .and_then(|s| s.get(..10).and_then(|d| d.parse().ok()));
                for (i, def) in FIELDS.iter().enumerate() {
                    if let Some(v) = from_sql(def.kind, row.get(4 + i)?) {
                        card.values.insert(def.code, v);
                    }
                }
                Ok(card)
            })
            .optional()?;
        Ok(card)
    }

    /// Enregistre la carte grise (création ou mise à jour) et renvoie son identifiant.
    pub fn save_registration(&self, card: &RegistrationCard) -> Result<i64> {
        let mut values: Vec<Value> = vec![
            Value::Integer(card.vehicle_id),
            card.scan_id.map_or(Value::Null, Value::Integer),
            confidence_json(card).map_or(Value::Null, Value::Text),
            card.validated_at
                .map_or(Value::Null, |d| Value::Text(d.to_string())),
        ];
        values.extend(FIELDS.iter().map(|f| to_sql(f.kind, card.get(f.code))));
        let columns: Vec<&str> = ["vehicle_id", "scan_id", "ocr_confidence", "validated_at"]
            .into_iter()
            .chain(FIELDS.iter().map(|f| f.column))
            .collect();

        let id = match card.id {
            Some(id) => {
                let sets: Vec<String> = columns
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{c} = ?{}", i + 1))
                    .collect();
                let sql = format!(
                    "UPDATE registration_card SET {} WHERE id = ?{}",
                    sets.join(", "),
                    columns.len() + 1
                );
                values.push(Value::Integer(id));
                let n = self
                    .conn
                    .execute(&sql, rusqlite::params_from_iter(values))?;
                if n == 0 {
                    return Err(crate::StorageError::NotFound);
                }
                id
            }
            None => {
                let marks: Vec<String> = (1..=columns.len()).map(|i| format!("?{i}")).collect();
                let sql = format!(
                    "INSERT INTO registration_card ({}) VALUES ({})",
                    columns.join(", "),
                    marks.join(", ")
                );
                self.conn
                    .execute(&sql, rusqlite::params_from_iter(values))?;
                self.conn.last_insert_rowid()
            }
        };
        self.purge_orphan_attachments()?;
        Ok(id)
    }

    pub fn delete_registration(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM registration_card WHERE id = ?1", [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rouage_core::{Vehicle, VehicleKind};

    use super::*;
    use crate::NewAttachment;

    #[test]
    fn round_trip() {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        assert!(s.get_registration(v).unwrap().is_none());

        let scan = s
            .add_attachment(&NewAttachment {
                file_name: "cg.jpg",
                mime_type: "image/jpeg",
                data: b"jpeg",
                thumbnail: None,
            })
            .unwrap();
        let mut c = RegistrationCard::new(v);
        c.scan_id = Some(scan);
        c.set("A", "AB-123-CD");
        c.set("B", "15/03/2019");
        c.set("P.6", "5");
        c.set("F.2", "1 520");
        c.confidence.insert("A", 0.95);
        c.id = Some(s.save_registration(&c).unwrap());

        let back = s.get_registration(v).unwrap().unwrap();
        assert_eq!(back, c);

        c.set("P.6", "");
        c.set("D.1", "RENAULT");
        s.save_registration(&c).unwrap();
        let back = s.get_registration(v).unwrap().unwrap();
        assert_eq!(back.get("P.6"), None);
        assert_eq!(back.get("D.1"), Some("RENAULT"));
        assert_eq!(back.get("F.2"), Some("1520"));

        // Le scan est gardé tant que la carte y renvoie.
        assert_eq!(s.attachment_data(scan).unwrap(), b"jpeg");
        s.delete_registration(back.id.unwrap()).unwrap();
        assert!(s.attachment_data(scan).is_err());
    }
}
