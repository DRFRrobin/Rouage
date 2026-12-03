//! Carnet d'adresses : garages, centres de contrôle technique, assureurs…

use crate::maintenance::fold;

/// Nature du contact. La valeur texte est celle stockée dans le fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    Garage,
    InspectionCenter,
    Insurer,
    Other,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 4] = [
        Self::Garage,
        Self::InspectionCenter,
        Self::Insurer,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Garage => "garage",
            Self::InspectionCenter => "inspection_center",
            Self::Insurer => "insurer",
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
        Self::ALL.get(i).copied().unwrap_or(Self::Other)
    }
}

/// Un contact du carnet d'adresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub id: Option<i64>,
    pub kind: ProviderKind,
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
}

impl Provider {
    pub fn new(kind: ProviderKind, name: impl Into<String>) -> Self {
        Self {
            id: None,
            kind,
            name: name.into(),
            address: None,
            phone: None,
            email: None,
            notes: None,
        }
    }

    /// Vrai si `query` (sans tenir compte des accents ni de la casse) apparaît dans le nom,
    /// l'adresse, le téléphone, l'e-mail ou les notes.
    pub fn matches(&self, query: &str) -> bool {
        let q = fold(query.trim());
        if q.is_empty() {
            return true;
        }
        [
            Some(&self.name),
            self.address.as_ref(),
            self.phone.as_ref(),
            self.email.as_ref(),
            self.notes.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|s| fold(s).contains(&q))
    }
}

/// Contrôle simple d'une adresse e-mail : un `@` entouré de texte et un point dans le domaine.
pub fn is_plausible_email(s: &str) -> bool {
    let s = s.trim();
    match s.split_once('@') {
        Some((user, domain)) => {
            !user.is_empty()
                && !domain.contains('@')
                && !s.contains(char::is_whitespace)
                && domain
                    .split_once('.')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip() {
        for k in ProviderKind::ALL {
            assert_eq!(ProviderKind::parse(k.as_str()), Some(k));
            assert_eq!(ProviderKind::from_index(k.index()), k);
        }
    }

    #[test]
    fn search_ignores_accents_and_case() {
        let mut p = Provider::new(ProviderKind::Garage, "Garage Hélène");
        p.address = Some("12 rue de la Gare, Évreux".into());
        assert!(p.matches("helene"));
        assert!(p.matches("EVREUX"));
        assert!(p.matches(""));
        assert!(!p.matches("Lyon"));
    }

    #[test]
    fn emails() {
        assert!(is_plausible_email("contact@garage.fr"));
        assert!(!is_plausible_email("contact@garage"));
        assert!(!is_plausible_email("contact garage.fr"));
        assert!(!is_plausible_email("a@b@c.fr"));
        assert!(!is_plausible_email("@garage.fr"));
    }
}
