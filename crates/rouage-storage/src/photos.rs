use rusqlite::params;

use crate::{Result, Store};

/// Une photo de la galerie d'un véhicule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VehiclePhoto {
    pub id: i64,
    pub vehicle_id: i64,
    pub attachment_id: i64,
    pub caption: Option<String>,
    pub position: i64,
}

impl Store {
    /// Ajoute une photo en fin de galerie. La première devient la photo principale.
    pub fn add_vehicle_photo(
        &self,
        vehicle_id: i64,
        attachment_id: i64,
        caption: Option<&str>,
    ) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO vehicle_photo (vehicle_id, attachment_id, caption, position)
             VALUES (?1, ?2, ?3,
                     (SELECT coalesce(max(position), -1) + 1 FROM vehicle_photo WHERE vehicle_id = ?1))",
            params![vehicle_id, attachment_id, caption],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE vehicle SET main_photo_id = ?2 WHERE id = ?1 AND main_photo_id IS NULL",
            params![vehicle_id, attachment_id],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Galerie dans l'ordre choisi par l'utilisateur.
    pub fn list_vehicle_photos(&self, vehicle_id: i64) -> Result<Vec<VehiclePhoto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, vehicle_id, attachment_id, caption, position FROM vehicle_photo
             WHERE vehicle_id = ?1 ORDER BY position, id",
        )?;
        let rows = stmt.query_map([vehicle_id], |r| {
            Ok(VehiclePhoto {
                id: r.get(0)?,
                vehicle_id: r.get(1)?,
                attachment_id: r.get(2)?,
                caption: r.get(3)?,
                position: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_photo_caption(&self, photo_id: i64, caption: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE vehicle_photo SET caption = ?2 WHERE id = ?1",
            params![photo_id, caption],
        )?;
        Ok(())
    }

    /// Définit la photo affichée dans la liste des véhicules.
    pub fn set_main_photo(&self, vehicle_id: i64, attachment_id: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE vehicle SET main_photo_id = ?2 WHERE id = ?1",
            params![vehicle_id, attachment_id],
        )?;
        Ok(())
    }

    /// Déplace une photo d'un cran vers le début (`-1`) ou la fin (`+1`) de la galerie.
    pub fn move_vehicle_photo(&self, photo_id: i64, delta: i32) -> Result<()> {
        let vehicle_id: i64 = self.conn.query_row(
            "SELECT vehicle_id FROM vehicle_photo WHERE id = ?1",
            [photo_id],
            |r| r.get(0),
        )?;
        let photos = self.list_vehicle_photos(vehicle_id)?;
        let Some(from) = photos.iter().position(|p| p.id == photo_id) else {
            return Ok(());
        };
        let to = from as i64 + i64::from(delta);
        if to < 0 || to >= photos.len() as i64 {
            return Ok(());
        }
        let mut ids: Vec<i64> = photos.iter().map(|p| p.id).collect();
        ids.swap(from, to as usize);
        let tx = self.conn.unchecked_transaction()?;
        for (pos, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE vehicle_photo SET position = ?2 WHERE id = ?1",
                params![id, pos as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Retire une photo de la galerie. Si c'était la photo principale, la suivante prend sa place.
    pub fn delete_vehicle_photo(&self, photo_id: i64) -> Result<()> {
        let (vehicle_id, attachment_id): (i64, i64) = self.conn.query_row(
            "SELECT vehicle_id, attachment_id FROM vehicle_photo WHERE id = ?1",
            [photo_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM vehicle_photo WHERE id = ?1", [photo_id])?;
        tx.execute(
            "UPDATE vehicle SET main_photo_id =
                 (SELECT attachment_id FROM vehicle_photo WHERE vehicle_id = ?1
                  ORDER BY position, id LIMIT 1)
             WHERE id = ?1 AND main_photo_id = ?2",
            params![vehicle_id, attachment_id],
        )?;
        tx.commit()?;
        self.purge_orphan_attachments()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{NewAttachment, Store};
    use rouage_core::{Vehicle, VehicleKind};

    fn photo(store: &Store, name: &'static str) -> i64 {
        store
            .add_attachment(&NewAttachment {
                file_name: name,
                mime_type: "image/jpeg",
                data: name.as_bytes(),
                thumbnail: None,
            })
            .unwrap()
    }

    #[test]
    fn gallery_order_main_photo_and_deletion() {
        let store = Store::open_in_memory().unwrap();
        let vid = store
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let a = photo(&store, "a.jpg");
        let b = photo(&store, "b.jpg");
        let c = photo(&store, "c.jpg");
        let pa = store.add_vehicle_photo(vid, a, Some("Avant")).unwrap();
        let pb = store.add_vehicle_photo(vid, b, None).unwrap();
        store.add_vehicle_photo(vid, c, None).unwrap();
        assert_eq!(store.get_vehicle(vid).unwrap().main_photo_id, Some(a));

        store.move_vehicle_photo(pb, -1).unwrap();
        store.move_vehicle_photo(pb, -1).unwrap(); // déjà en tête : rien ne bouge
        let order: Vec<i64> = store
            .list_vehicle_photos(vid)
            .unwrap()
            .iter()
            .map(|p| p.attachment_id)
            .collect();
        assert_eq!(order, [b, a, c]);

        store.set_photo_caption(pb, Some("Profil")).unwrap();
        assert_eq!(
            store.list_vehicle_photos(vid).unwrap()[0]
                .caption
                .as_deref(),
            Some("Profil")
        );

        // Supprimer la photo principale : la première restante la remplace.
        store.delete_vehicle_photo(pa).unwrap();
        assert_eq!(store.get_vehicle(vid).unwrap().main_photo_id, Some(b));
        assert!(
            store.attachment_info(a).is_err(),
            "pièce jointe orpheline effacée"
        );
    }
}
