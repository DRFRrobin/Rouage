use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::{Result, Store, now_iso};

/// Description d'une pièce jointe, sans ses octets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentInfo {
    pub id: i64,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub has_thumbnail: bool,
}

/// Toutes les colonnes qui pointent vers `attachment` : une pièce jointe citée nulle part
/// est orpheline. À compléter quand une migration ajoute une référence.
const ATTACHMENT_REFERENCES: &str = "
    SELECT main_photo_id FROM vehicle WHERE main_photo_id IS NOT NULL
    UNION SELECT attachment_id FROM vehicle_photo
    UNION SELECT scan_id FROM registration_card WHERE scan_id IS NOT NULL
    UNION SELECT invoice_id FROM maintenance WHERE invoice_id IS NOT NULL
    UNION SELECT report_id FROM inspection WHERE report_id IS NOT NULL
    UNION SELECT certificate_id FROM insurance_policy WHERE certificate_id IS NOT NULL
    UNION SELECT notice_id FROM fine WHERE notice_id IS NOT NULL
    UNION SELECT receipt_id FROM expense WHERE receipt_id IS NOT NULL
    UNION SELECT file_id FROM planned_work WHERE file_id IS NOT NULL
    UNION SELECT file_id FROM document WHERE file_id IS NOT NULL
    UNION SELECT file_id FROM trip WHERE file_id IS NOT NULL
    UNION SELECT file_id FROM handover WHERE file_id IS NOT NULL
    UNION SELECT file_id FROM claim WHERE file_id IS NOT NULL
    UNION SELECT file_id FROM driver WHERE file_id IS NOT NULL
    UNION SELECT file_id FROM part WHERE file_id IS NOT NULL";

/// Un fichier à ranger dans le `.rouage` (facture PDF, photo, scan).
pub struct NewAttachment<'a> {
    pub file_name: &'a str,
    pub mime_type: &'a str,
    /// Octets d'origine, conservés tels quels.
    pub data: &'a [u8],
    pub thumbnail: Option<&'a [u8]>,
}

impl Store {
    /// Ajoute une pièce jointe et renvoie son id.
    /// Un fichier identique (même SHA-256) déjà présent est réutilisé.
    pub fn add_attachment(&self, a: &NewAttachment<'_>) -> Result<i64> {
        let hash = format!("{:x}", Sha256::digest(a.data));
        if let Some(id) = self
            .conn
            .query_row(
                "SELECT id FROM attachment WHERE sha256 = ?1",
                [&hash],
                |r| r.get(0),
            )
            .optional()?
        {
            // Le même fichier réimporté peut apporter la miniature qui manquait.
            if let Some(thumb) = a.thumbnail {
                self.conn.execute(
                    "UPDATE attachment SET thumbnail = ?2 WHERE id = ?1 AND thumbnail IS NULL",
                    params![id, thumb],
                )?;
            }
            return Ok(id);
        }
        self.conn.execute(
            "INSERT INTO attachment (file_name, mime_type, sha256, size_bytes, data, thumbnail, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![a.file_name, a.mime_type, hash, a.data.len() as i64, a.data, a.thumbnail, now_iso()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Renvoie les octets d'origine d'une pièce jointe.
    pub fn attachment_data(&self, id: i64) -> Result<Vec<u8>> {
        Ok(self
            .conn
            .query_row("SELECT data FROM attachment WHERE id = ?1", [id], |r| {
                r.get(0)
            })?)
    }

    pub fn attachment_info(&self, id: i64) -> Result<AttachmentInfo> {
        Ok(self.conn.query_row(
            "SELECT id, file_name, mime_type, size_bytes, thumbnail IS NOT NULL
             FROM attachment WHERE id = ?1",
            [id],
            |r| {
                Ok(AttachmentInfo {
                    id: r.get(0)?,
                    file_name: r.get(1)?,
                    mime_type: r.get(2)?,
                    size_bytes: r.get(3)?,
                    has_thumbnail: r.get(4)?,
                })
            },
        )?)
    }

    /// Miniature JPEG enregistrée à l'import, s'il y en a une.
    pub fn attachment_thumbnail(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row(
            "SELECT thumbnail FROM attachment WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?)
    }

    /// Début des images qui ont une miniature (assez pour lire leur orientation).
    pub fn thumbnail_sources(&self) -> Result<Vec<(i64, Vec<u8>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, substr(data, 1, 65536) FROM attachment
             WHERE thumbnail IS NOT NULL AND mime_type = 'image/jpeg'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remplace la miniature d'une image.
    pub fn set_thumbnail(&self, id: i64, thumbnail: &[u8]) -> Result<()> {
        self.conn.execute(
            "UPDATE attachment SET thumbnail = ?2 WHERE id = ?1",
            params![id, thumbnail],
        )?;
        Ok(())
    }

    /// Efface les pièces jointes qui ne sont plus citées nulle part ; renvoie leur nombre.
    pub fn purge_orphan_attachments(&self) -> Result<usize> {
        Ok(self.conn.execute(
            &format!("DELETE FROM attachment WHERE id NOT IN ({ATTACHMENT_REFERENCES})"),
            [],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_bytes_are_kept_and_deduplicated() {
        let store = Store::open_in_memory().unwrap();
        let pdf = b"%PDF-1.7 facture";
        let a = NewAttachment {
            file_name: "facture.pdf",
            mime_type: "application/pdf",
            data: pdf,
            thumbnail: None,
        };
        let id1 = store.add_attachment(&a).unwrap();
        let id2 = store.add_attachment(&a).unwrap();
        assert_eq!(id1, id2);
        assert_eq!(store.attachment_data(id1).unwrap(), pdf);
        let info = store.attachment_info(id1).unwrap();
        assert_eq!(info.file_name, "facture.pdf");
        assert_eq!(info.size_bytes, pdf.len() as i64);
        assert!(!info.has_thumbnail);

        // Réimport avec miniature : elle est ajoutée.
        let with_thumb = NewAttachment {
            thumbnail: Some(b"jpeg"),
            ..a
        };
        assert_eq!(store.add_attachment(&with_thumb).unwrap(), id1);
        assert_eq!(
            store.attachment_thumbnail(id1).unwrap().as_deref(),
            Some(&b"jpeg"[..])
        );
    }

    #[test]
    fn orphans_are_purged_but_referenced_files_kept() {
        let store = Store::open_in_memory().unwrap();
        let file = |name: &'static str| NewAttachment {
            file_name: name,
            mime_type: "image/jpeg",
            data: name.as_bytes(),
            thumbnail: None,
        };
        let kept = store.add_attachment(&file("garde.jpg")).unwrap();
        let orphan = store.add_attachment(&file("orphelin.jpg")).unwrap();
        let vid = store
            .insert_vehicle(&rouage_core::Vehicle::new(
                rouage_core::VehicleKind::Car,
                "Clio",
            ))
            .unwrap();
        store.add_vehicle_photo(vid, kept, None).unwrap();
        assert_eq!(store.purge_orphan_attachments().unwrap(), 1);
        assert!(store.attachment_info(kept).is_ok());
        assert!(store.attachment_info(orphan).is_err());
    }
}
