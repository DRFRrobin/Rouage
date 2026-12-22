//! Dépenses datées d'un véhicule, toutes tables confondues, pour les statistiques.

use rouage_core::stats::{CostCategory, Spend, spread_premium};

use crate::{Result, Store};

impl Store {
    /// Toutes les dépenses du véhicule (prime d'assurance répartie par mois).
    pub fn spends(&self, vehicle_id: i64) -> Result<Vec<Spend>> {
        // Entretien : le total saisi, sinon la somme des lignes (`Maintenance::effective_total`).
        let maintenance_total = "COALESCE(total_price, (SELECT SUM(i.price) FROM maintenance_item i
             WHERE i.maintenance_id = maintenance.id))";
        let sources = [
            ("maintenance", maintenance_total, CostCategory::Maintenance),
            ("inspection", "price", CostCategory::Inspection),
            ("fuel_entry", "price", CostCategory::Fuel),
            ("fine", "amount", CostCategory::Fines),
            ("expense", "amount", CostCategory::Other),
        ];
        let mut out = Vec::new();
        for (table, column, category) in sources {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT date, amount FROM (SELECT date, vehicle_id, {column} AS amount FROM {table})
                 WHERE vehicle_id = ?1 AND amount IS NOT NULL AND amount != 0"
            ))?;
            let rows = stmt.query_map([vehicle_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (date, amount) = row?;
                if let Ok(date) = date.parse() {
                    out.push(Spend {
                        date,
                        category,
                        amount,
                    });
                }
            }
        }
        for p in self.list_insurance(vehicle_id)? {
            out.extend(spread_premium(&p));
        }
        out.sort_by_key(|s| s.date);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rouage_core::stats::{CostCategory, year_stats};
    use rouage_core::{
        Expense, ExpenseCategory, Fine, InsurancePolicy, ItemCategory, Maintenance,
        MaintenanceItem, MaintenanceKind, Vehicle, VehicleKind,
    };

    use crate::Store;

    #[test]
    fn maintenance_without_total_counts_its_lines() {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let mut m = Maintenance::new(v, date(2026, 3, 1), MaintenanceKind::Service);
        for price in [Some(5_000), Some(3_000), None] {
            m.items.push(MaintenanceItem {
                category: ItemCategory::ALL[0],
                part: None,
                quantity: None,
                price,
            });
        }
        s.insert_maintenance(&m).unwrap();
        // Le total saisi l'emporte sur les lignes, même s'il en diffère.
        m.total_price = Some(7_500);
        s.insert_maintenance(&m).unwrap();
        // Aucun prix : aucune dépense.
        m.total_price = None;
        m.items.clear();
        s.insert_maintenance(&m).unwrap();
        let mut amounts: Vec<i64> = s.spends(v).unwrap().iter().map(|s| s.amount).collect();
        amounts.sort_unstable();
        assert_eq!(amounts, [7_500, 8_000]);
    }

    #[test]
    fn spends_from_every_table() {
        let s = Store::open_in_memory().unwrap();
        let v = s
            .insert_vehicle(&Vehicle::new(VehicleKind::Car, "Clio"))
            .unwrap();
        let mut f = Fine::new(v, date(2026, 3, 1));
        f.amount = Some(6_800);
        s.insert_fine(&f).unwrap();
        s.insert_expense(&Expense::new(
            v,
            date(2026, 3, 9),
            ExpenseCategory::Toll,
            2_470,
        ))
        .unwrap();
        let mut p = InsurancePolicy::new(v, date(2026, 1, 1));
        p.end_date = Some(date(2026, 12, 31));
        p.premium = Some(36_500);
        s.insert_insurance(&p).unwrap();
        let st = year_stats(&s.spends(v).unwrap(), 2026);
        assert_eq!(st.by_category[CostCategory::Fines.index()], 6_800);
        assert_eq!(st.by_category[CostCategory::Other.index()], 2_470);
        assert_eq!(st.by_category[CostCategory::Insurance.index()], 36_500);
        assert_eq!(st.months[2], 6_800 + 2_470 + 3_100);
    }
}
