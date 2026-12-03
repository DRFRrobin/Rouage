//! Amendes (table `fine`) et autres dépenses (table `expense`).

use rouage_core::{Expense, ExpenseCategory, Fine, FineStatus};
use rusqlite::{Row, params};

use crate::{Result, StorageError, Store};

const FINE_COLUMNS: &str =
    "id, vehicle_id, date, place, reason, amount, points, driver, status, pay_before, notice_id";
const EXPENSE_COLUMNS: &str = "id, vehicle_id, date, category, amount, notes, receipt_id";

fn date_col(r: &Row<'_>, i: usize) -> rusqlite::Result<jiff::civil::Date> {
    let s: String = r.get(i)?;
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

impl Store {
    pub fn insert_fine(&self, f: &Fine) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO fine (vehicle_id, date, place, reason, amount, points, driver, status,
                               pay_before, notice_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                f.vehicle_id,
                f.date.to_string(),
                f.place,
                f.reason,
                f.amount,
                f.points,
                f.driver,
                f.status.as_str(),
                f.pay_before.map(|d| d.to_string()),
                f.notice_id,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_fine(&self, f: &Fine) -> Result<()> {
        let id = f.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE fine SET date = ?2, place = ?3, reason = ?4, amount = ?5, points = ?6,
                    driver = ?7, status = ?8, pay_before = ?9, notice_id = ?10
             WHERE id = ?1",
            params![
                id,
                f.date.to_string(),
                f.place,
                f.reason,
                f.amount,
                f.points,
                f.driver,
                f.status.as_str(),
                f.pay_before.map(|d| d.to_string()),
                f.notice_id,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn delete_fine(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM fine WHERE id = ?1", [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn get_fine(&self, id: i64) -> Result<Fine> {
        Ok(self.conn.query_row(
            &format!("SELECT {FINE_COLUMNS} FROM fine WHERE id = ?1"),
            [id],
            row_to_fine,
        )?)
    }

    /// Amendes du véhicule, la plus récente d'abord.
    pub fn list_fines(&self, vehicle_id: i64) -> Result<Vec<Fine>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {FINE_COLUMNS} FROM fine WHERE vehicle_id = ?1 ORDER BY date DESC, id DESC"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_fine)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Conducteurs déjà saisis, pour les suggestions.
    pub fn fine_drivers(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT driver FROM fine WHERE driver IS NOT NULL AND driver <> ''
             GROUP BY driver ORDER BY count(*) DESC LIMIT 20",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn insert_expense(&self, e: &Expense) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO expense (vehicle_id, date, category, amount, notes, receipt_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                e.vehicle_id,
                e.date.to_string(),
                e.category.as_str(),
                e.amount,
                e.notes,
                e.receipt_id,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_expense(&self, e: &Expense) -> Result<()> {
        let id = e.id.ok_or(StorageError::NotFound)?;
        let n = self.conn.execute(
            "UPDATE expense SET date = ?2, category = ?3, amount = ?4, notes = ?5, receipt_id = ?6
             WHERE id = ?1",
            params![
                id,
                e.date.to_string(),
                e.category.as_str(),
                e.amount,
                e.notes,
                e.receipt_id,
            ],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound);
        }
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn delete_expense(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM expense WHERE id = ?1", [id])?;
        self.purge_orphan_attachments()?;
        Ok(())
    }

    pub fn get_expense(&self, id: i64) -> Result<Expense> {
        Ok(self.conn.query_row(
            &format!("SELECT {EXPENSE_COLUMNS} FROM expense WHERE id = ?1"),
            [id],
            row_to_expense,
        )?)
    }

    /// Dépenses du véhicule, la plus récente d'abord.
    pub fn list_expenses(&self, vehicle_id: i64) -> Result<Vec<Expense>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {EXPENSE_COLUMNS} FROM expense WHERE vehicle_id = ?1
             ORDER BY date DESC, id DESC"
        ))?;
        let rows = stmt.query_map([vehicle_id], row_to_expense)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn row_to_fine(r: &Row<'_>) -> rusqlite::Result<Fine> {
    let status: String = r.get(8)?;
    let pay_before: Option<String> = r.get(9)?;
    Ok(Fine {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        date: date_col(r, 2)?,
        place: r.get(3)?,
        reason: r.get(4)?,
        amount: r.get(5)?,
        points: r.get(6)?,
        driver: r.get(7)?,
        status: FineStatus::parse(&status).unwrap_or_default(),
        pay_before: pay_before.and_then(|s| s.parse().ok()),
        notice_id: r.get(10)?,
    })
}

fn row_to_expense(r: &Row<'_>) -> rusqlite::Result<Expense> {
    let category: String = r.get(3)?;
    Ok(Expense {
        id: Some(r.get(0)?),
        vehicle_id: r.get(1)?,
        date: date_col(r, 2)?,
        category: ExpenseCategory::parse(&category).unwrap_or_default(),
        amount: r.get(4)?,
        notes: r.get(5)?,
        receipt_id: r.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::{Expense, ExpenseCategory, Fine, FineStatus, Vehicle, VehicleKind};

    use crate::{NewAttachment, Store};

    #[test]
    fn fines_and_expenses() {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let notice = s
            .add_attachment(&NewAttachment {
                file_name: "avis.pdf",
                mime_type: "application/pdf",
                data: b"%PDF avis",
                thumbnail: None,
            })
            .unwrap();
        let mut f = Fine::new(v, date(2026, 3, 1));
        f.reason = Some("Excès de vitesse < 20 km/h".into());
        f.amount = Some(6_800);
        f.points = Some(1);
        f.driver = Some("Julie".into());
        f.pay_before = Some(date(2026, 4, 15));
        f.notice_id = Some(notice);
        f.id = Some(s.insert_fine(&f).unwrap());
        assert_eq!(s.get_fine(f.id.unwrap()).unwrap(), f);
        f.status = FineStatus::Paid;
        s.update_fine(&f).unwrap();
        assert_eq!(s.list_fines(v).unwrap()[0].status, FineStatus::Paid);
        assert_eq!(s.fine_drivers().unwrap(), vec!["Julie"]);
        s.delete_fine(f.id.unwrap()).unwrap();
        assert!(s.attachment_info(notice).is_err());

        let mut e = Expense::new(v, date(2026, 5, 2), ExpenseCategory::Toll, 1_240);
        e.notes = Some("A7 Lyon-Valence".into());
        e.id = Some(s.insert_expense(&e).unwrap());
        assert_eq!(s.get_expense(e.id.unwrap()).unwrap(), e);
        e.amount = 1_300;
        s.update_expense(&e).unwrap();
        assert_eq!(s.list_expenses(v).unwrap()[0].amount, 1_300);
        s.delete_expense(e.id.unwrap()).unwrap();
        assert!(s.list_expenses(v).unwrap().is_empty());
    }
}
