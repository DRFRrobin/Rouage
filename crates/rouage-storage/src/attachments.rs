use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::{Result, Store, now_iso};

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
    }
}
