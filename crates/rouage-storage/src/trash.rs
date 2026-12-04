//! Corbeille d'un seul élément : de quoi annuler la dernière suppression.
//!
//! Avant de supprimer une ligne, [`Store::snapshot`] relève tout ce que la suppression va
//! effacer ou modifier, en suivant les clés étrangères déclarées dans le schéma (lues par
//! `PRAGMA foreign_key_list`, donc toujours à jour des migrations) :
//! - la ligne elle-même et, récursivement, les lignes supprimées avec elle (`ON DELETE CASCADE`) ;
//! - les colonnes remises à NULL (`ON DELETE SET NULL`), par exemple le garage d'un entretien
//!   quand on supprime un contact ;
//! - les pièces jointes citées, que le ménage des orphelines effacerait.
//!
//! [`Store::restore`] remet le tout en place, avec les mêmes identifiants, dans une transaction.

use rusqlite::types::Value;

use crate::{Result, Store};

/// Une ligne relevée : sa table et ses colonnes.
#[derive(Debug, Clone)]
struct SavedRow {
    table: String,
    columns: Vec<(String, Value)>,
}

/// Une colonne à remettre à sa valeur d'avant la suppression.
#[derive(Debug, Clone)]
struct SavedColumn {
    table: String,
    id: i64,
    column: String,
    value: Value,
}

/// Ce qu'une suppression efface : de quoi l'annuler.
#[derive(Debug, Clone, Default)]
pub struct Trash {
    attachments: Vec<SavedRow>,
    /// Dans l'ordre de réinsertion : chaque ligne avant celles qui la citent.
    rows: Vec<SavedRow>,
    columns: Vec<SavedColumn>,
}

/// Clé étrangère d'une table `child` vers `parent`.
struct ForeignKey {
    child: String,
    from: String,
    parent: String,
    to: String,
    on_delete: String,
}

impl Store {
    /// Relève tout ce que la suppression de la ligne `id` de `table` effacera.
    pub fn snapshot(&self, table: &str, id: i64) -> Result<Trash> {
        let keys = self.foreign_keys()?;
        let mut trash = Trash::default();
        self.collect(&keys, table, "id", &Value::Integer(id), &mut trash, 0)?;
        // Pièces jointes citées par les lignes relevées.
        let mut ids: Vec<i64> = Vec::new();
        for row in &trash.rows {
            for k in keys
                .iter()
                .filter(|k| k.child == row.table && k.parent == "attachment")
            {
                if let Some((_, Value::Integer(a))) = row.columns.iter().find(|(c, _)| *c == k.from)
                    && !ids.contains(a)
                {
                    ids.push(*a);
                }
            }
        }
        for a in ids {
            trash
                .attachments
                .extend(self.rows_where("attachment", "id", &Value::Integer(a))?);
        }
        Ok(trash)
    }

    /// Ajoute à la corbeille la valeur actuelle d'une colonne qu'une suppression va changer
    /// sans clé étrangère (la photo principale du véhicule quand on retire une photo).
    pub fn remember_column(
        &self,
        trash: &mut Trash,
        table: &str,
        id: i64,
        column: &str,
    ) -> Result<()> {
        let value: Value = self.conn.query_row(
            &format!("SELECT \"{column}\" FROM \"{table}\" WHERE id = ?1"),
            [id],
            |r| r.get(0),
        )?;
        trash.columns.push(SavedColumn {
            table: table.into(),
            id,
            column: column.into(),
            value,
        });
        Ok(())
    }

    /// Remet en place ce qu'une suppression avait effacé. Échoue sans rien changer si c'est
    /// impossible (un identifiant a été réutilisé entre-temps, par exemple).
    pub fn restore(&self, trash: &Trash) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        // Les lignes citent parfois une ligne relevée après elles (un relevé et son entretien) :
        // les clés étrangères ne sont vérifiées qu'à la validation de la transaction.
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        for row in &trash.attachments {
            // Le même fichier a pu être joint de nouveau : il est alors déjà là.
            let exists: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM attachment WHERE id = ?1)",
                [row.id()],
                |r| r.get(0),
            )?;
            if !exists {
                insert(&tx, row)?;
            }
        }
        for row in &trash.rows {
            insert(&tx, row)?;
        }
        for c in &trash.columns {
            tx.execute(
                &format!(
                    "UPDATE \"{}\" SET \"{}\" = ?2 WHERE id = ?1",
                    c.table, c.column
                ),
                rusqlite::params![c.id, c.value],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn foreign_keys(&self) -> Result<Vec<ForeignKey>> {
        let mut tables = self.conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let tables: Vec<String> = tables
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut keys = Vec::new();
        for child in tables {
            let mut stmt = self.conn.prepare(
                "SELECT \"table\", \"from\", \"to\", on_delete FROM pragma_foreign_key_list(?1)",
            )?;
            let rows = stmt.query_map([&child], |r| {
                Ok(ForeignKey {
                    child: child.clone(),
                    parent: r.get(0)?,
                    from: r.get(1)?,
                    // `to` est NULL quand la clé vise la clé primaire.
                    to: r
                        .get::<_, Option<String>>(2)?
                        .unwrap_or_else(|| "id".into()),
                    on_delete: r.get(3)?,
                })
            })?;
            keys.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok(keys)
    }

    fn rows_where(&self, table: &str, column: &str, value: &Value) -> Result<Vec<SavedRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT * FROM \"{table}\" WHERE \"{column}\" = ?1"
        ))?;
        let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        let rows = stmt.query_map([value], |r| {
            let mut columns = Vec::with_capacity(names.len());
            for (i, name) in names.iter().enumerate() {
                columns.push((name.clone(), r.get::<_, Value>(i)?));
            }
            Ok(SavedRow {
                table: table.into(),
                columns,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn collect(
        &self,
        keys: &[ForeignKey],
        table: &str,
        column: &str,
        value: &Value,
        trash: &mut Trash,
        depth: usize,
    ) -> Result<()> {
        // Le schéma n'a pas de cycle ; la limite protège d'un fichier modifié à la main.
        if depth > 8 {
            return Ok(());
        }
        for row in self.rows_where(table, column, value)? {
            if trash
                .rows
                .iter()
                .any(|r| r.table == row.table && r.id() == row.id())
            {
                continue;
            }
            trash.rows.push(row.clone());
            for k in keys.iter().filter(|k| k.parent == table) {
                let Some((_, key)) = row.columns.iter().find(|(c, _)| *c == k.to) else {
                    continue;
                };
                match k.on_delete.as_str() {
                    "CASCADE" => self.collect(keys, &k.child, &k.from, key, trash, depth + 1)?,
                    "SET NULL" => {
                        for child in self.rows_where(&k.child, &k.from, key)? {
                            trash.columns.push(SavedColumn {
                                table: k.child.clone(),
                                id: child.id(),
                                column: k.from.clone(),
                                value: key.clone(),
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

impl SavedRow {
    fn id(&self) -> i64 {
        match self.columns.iter().find(|(c, _)| c == "id") {
            Some((_, Value::Integer(i))) => *i,
            _ => 0,
        }
    }
}

fn insert(conn: &rusqlite::Connection, row: &SavedRow) -> rusqlite::Result<usize> {
    let names: Vec<String> = row
        .columns
        .iter()
        .map(|(c, _)| format!("\"{c}\""))
        .collect();
    let marks: Vec<String> = (1..=row.columns.len()).map(|i| format!("?{i}")).collect();
    conn.execute(
        &format!(
            "INSERT INTO \"{}\" ({}) VALUES ({})",
            row.table,
            names.join(", "),
            marks.join(", ")
        ),
        rusqlite::params_from_iter(row.columns.iter().map(|(_, v)| v)),
    )
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{Maintenance, MaintenanceKind, Vehicle, VehicleKind};

    use crate::{NewAttachment, Store};

    fn setup() -> (Store, i64) {
        let store = Store::open_in_memory().unwrap();
        let vid = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        (store, vid)
    }

    fn invoice(store: &Store) -> i64 {
        store
            .add_attachment(&NewAttachment {
                file_name: "facture.pdf",
                mime_type: "application/pdf",
                data: b"%PDF-1.7 facture",
                thumbnail: None,
            })
            .unwrap()
    }

    #[test]
    fn maintenance_comes_back_with_reading_and_invoice() {
        let (store, vid) = setup();
        let mut m = Maintenance::new(vid, date(2025, 5, 10), MaintenanceKind::Service);
        m.km = Some(60_000);
        m.invoice_id = Some(invoice(&store));
        m.provider_id = Some(store.find_or_create_garage("Garage Martin").unwrap());
        let id = store.insert_maintenance(&m).unwrap();
        let before = store.get_maintenance(id).unwrap();

        let trash = store.snapshot("maintenance", id).unwrap();
        store.delete_maintenance(id).unwrap();
        assert!(store.get_maintenance(id).is_err());
        assert_eq!(store.current_km(vid).unwrap(), None);
        assert!(store.attachment_info(m.invoice_id.unwrap()).is_err());

        store.restore(&trash).unwrap();
        assert_eq!(store.get_maintenance(id).unwrap(), before);
        assert_eq!(store.current_km(vid).unwrap(), Some(60_000));
        assert!(store.attachment_info(m.invoice_id.unwrap()).is_ok());
    }

    #[test]
    fn provider_comes_back_and_is_cited_again() {
        let (store, vid) = setup();
        let garage = store.find_or_create_garage("Garage Martin").unwrap();
        let mut m = Maintenance::new(vid, date(2025, 5, 10), MaintenanceKind::Service);
        m.provider_id = Some(garage);
        let mid = store.insert_maintenance(&m).unwrap();

        let trash = store.snapshot("provider", garage).unwrap();
        store.delete_provider(garage).unwrap();
        assert_eq!(store.get_maintenance(mid).unwrap().provider_id, None);

        store.restore(&trash).unwrap();
        assert_eq!(
            store.get_maintenance(mid).unwrap().provider_id,
            Some(garage)
        );
    }

    #[test]
    fn vehicle_comes_back_with_its_history() {
        let (store, vid) = setup();
        let mut m = Maintenance::new(vid, date(2025, 5, 10), MaintenanceKind::Service);
        m.km = Some(60_000);
        m.invoice_id = Some(invoice(&store));
        store.insert_maintenance(&m).unwrap();
        store
            .add_manual_reading(vid, date(2025, 6, 1), 61_000)
            .unwrap();

        let trash = store.snapshot("vehicle", vid).unwrap();
        store.delete_vehicle(vid).unwrap();
        assert!(store.get_vehicle(vid).is_err());

        store.restore(&trash).unwrap();
        assert_eq!(store.get_vehicle(vid).unwrap().name, "Clio");
        assert_eq!(store.list_maintenance(vid).unwrap().len(), 1);
        assert_eq!(store.current_km(vid).unwrap(), Some(61_000));
    }

    #[test]
    fn main_photo_is_restored() {
        let (store, vid) = setup();
        let photo = |data: &[u8]| {
            store
                .add_attachment(&NewAttachment {
                    file_name: "photo.jpg",
                    mime_type: "image/jpeg",
                    data,
                    thumbnail: None,
                })
                .unwrap()
        };
        let (a, b) = (photo(b"a"), photo(b"b"));
        let pa = store.add_vehicle_photo(vid, a, None).unwrap();
        store.add_vehicle_photo(vid, b, None).unwrap();
        assert_eq!(store.get_vehicle(vid).unwrap().main_photo_id, Some(a));

        let mut trash = store.snapshot("vehicle_photo", pa).unwrap();
        store
            .remember_column(&mut trash, "vehicle", vid, "main_photo_id")
            .unwrap();
        store.delete_vehicle_photo(pa).unwrap();
        assert_eq!(store.get_vehicle(vid).unwrap().main_photo_id, Some(b));

        store.restore(&trash).unwrap();
        assert_eq!(store.get_vehicle(vid).unwrap().main_photo_id, Some(a));
        assert_eq!(store.list_vehicle_photos(vid).unwrap().len(), 2);
    }
}
