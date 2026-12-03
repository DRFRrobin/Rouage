//! Contrats d'assurance (table `insurance_policy`).

use rouage_core::InsurancePolicy;
use rusqlite::{Row, params};

use crate::{Result, StorageError, Store};

const COLUMNS: &str = "id, vehicle_id, provider_id, contract_no, coverage, start_date, end_date, \
                       premium, deductible, certificate_id";

impl Store {
    pub fn insert_insurance(&self, p: &InsurancePolicy) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO insurance_policy (vehicle_id, provider_id, contract_no, coverage,
                                           start_date, end_date, premium, deductible, certificate_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                p.vehicle_id,
                p.provider_id,
                p.contract_no,
                p.coverage,
                p.start_date.to_string(),
                p.end_date.map(|d| d.to_string()),
                p.premium,
                p.deductible,
                p.certificate_id,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_insurance(&self, p: &InsurancePolicy) -> Result<()> {
        let id = p.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE insurance_policy SET provider_id = ?2, contract_no = ?3, coverage = ?4,
                    start_date = ?5, end_date = ?6, premium = ?7, deductible = ?8,
                    certificate_id = ?9
             WHERE id = ?1",
            params![
                id,
                p.provider_id,
                p.contract_no,
                p.coverage,
                p.start_date.to_string(),
                p.end_date.map(|d| d.to_string()),
                p.premium,
                p.deductible,
                p.certificate_id,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn delete_insurance(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM insurance_policy WHERE id = ?1", [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn get_insurance(&self, id: i64) -> Result<InsurancePolicy> {
        Ok(self.conn.query_row(
            &format!("SELECT {COLUMNS} FROM insurance_policy WHERE id = ?1"),
            [id],
            row_to_policy,
        )?)
    }

    /// Contrats du véhicule, le plus récent d'abord.
    pub fn list_insurance(&self, vehicle_id: i64) -> Result<Vec<InsurancePolicy>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM insurance_policy WHERE vehicle_id = ?1
             ORDER BY start_date DESC, id DESC"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_policy)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn row_to_policy(r: &Row<'_>) -> rusqlite::Result<InsurancePolicy> {
    let start: String = r.get(5)?;
    let end: Option<String> = r.get(6)?;
    let start = start.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(InsurancePolicy {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        provider_id: r.get(2)?,
        contract_no: r.get(3)?,
        coverage: r.get(4)?,
        start_date: start,
        end_date: end.and_then(|s| s.parse().ok()),
        premium: r.get(7)?,
        deductible: r.get(8)?,
        certificate_id: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{InsurancePolicy, ProviderKind, Vehicle, VehicleKind};

    use crate::{NewAttachment, Store};

    #[test]
    fn crud_with_certificate() {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let cert = s
            .add_attachment(&NewAttachment {
                file_name: "attestation.pdf",
                mime_type: "application/pdf",
                data: b"%PDF att",
                thumbnail: None,
            })
            .unwrap();
        let mut p = InsurancePolicy::new(v, date(2026, 1, 1));
        p.end_date = Some(date(2026, 12, 31));
        p.provider_id = Some(
            s.find_or_create_provider(ProviderKind::Insurer, "MAIF")
                .unwrap(),
        );
        p.contract_no = Some("AB 1234".into());
        p.coverage = Some("Tous risques".into());
        p.premium = Some(54_000);
        p.deductible = Some(30_000);
        p.certificate_id = Some(cert);
        p.id = Some(s.insert_insurance(&p).unwrap());
        assert_eq!(s.get_insurance(p.id.unwrap()).unwrap(), p);

        p.certificate_id = None;
        s.update_insurance(&p).unwrap();
        assert!(s.attachment_info(cert).is_err(), "attestation retirée");
        assert_eq!(s.list_insurance(v).unwrap().len(), 1);
        s.delete_insurance(p.id.unwrap()).unwrap();
        assert!(s.list_insurance(v).unwrap().is_empty());
    }
}
