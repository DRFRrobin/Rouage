//! Autres dépenses : péages, stationnement, lavage, taxes, accessoires…

use jiff::civil::Date;

use crate::Cents;

/// Catégorie ; la valeur texte est celle stockée dans le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ExpenseCategory {
    Toll,
    Parking,
    Wash,
    Tax,
    Accessories,
    #[default]
    Other,
}

impl ExpenseCategory {
    pub const ALL: [ExpenseCategory; 6] = [
        Self::Toll,
        Self::Parking,
        Self::Wash,
        Self::Tax,
        Self::Accessories,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toll => "toll",
            Self::Parking => "parking",
            Self::Wash => "wash",
            Self::Tax => "tax",
            Self::Accessories => "accessories",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expense {
    pub id: Option<i64>,
    pub vehicle_id: i64,
    pub date: Date,
    pub category: ExpenseCategory,
    pub amount: Cents,
    pub notes: Option<String>,
    /// Justificatif (pièce jointe).
    pub receipt_id: Option<i64>,
}

impl Expense {
    pub fn new(vehicle_id: i64, date: Date, category: ExpenseCategory, amount: Cents) -> Self {
        Self {
            id: None,
            vehicle_id,
            date,
            category,
            amount,
            notes: None,
            receipt_id: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_round_trip() {
        for c in ExpenseCategory::ALL {
            assert_eq!(ExpenseCategory::parse(c.as_str()), Some(c));
            assert_eq!(ExpenseCategory::from_index(c.index()), c);
        }
    }
}
