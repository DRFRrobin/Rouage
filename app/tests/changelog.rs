//! Garde-fou de la release : CHANGELOG.md doit décrire la version construite, car la section
//! de cette version sert de description à la release GitHub (voir .github/workflows/release.yml).
//! La version vient de `[workspace.package] version` (Cargo.toml racine), seul endroit où la changer.

use std::path::{Path, PathBuf};

/// Remonte depuis le crate jusqu'au dossier qui contient CHANGELOG.md (racine du dépôt).
fn chemin_changelog() -> PathBuf {
    let mut dossier = Path::new(env!("CARGO_MANIFEST_DIR"));
    loop {
        let candidat = dossier.join("CHANGELOG.md");
        if candidat.is_file() {
            return candidat;
        }
        dossier = dossier
            .parent()
            .expect("CHANGELOG.md introuvable à la racine du dépôt");
    }
}

/// Sections `## [x.y.z] - AAAA-MM-JJ` dans l'ordre du fichier : (version, date, contenu non vide).
fn sections(texte: &str) -> Vec<(String, Option<String>, bool)> {
    let mut resultat: Vec<(String, Option<String>, bool)> = Vec::new();
    for ligne in texte.lines() {
        if let Some(reste) = ligne.strip_prefix("## [") {
            let Some((version, apres)) = reste.split_once(']') else {
                continue;
            };
            let date = apres
                .trim()
                .strip_prefix("- ")
                .map(str::trim)
                .filter(|d| est_date(d))
                .map(String::from);
            resultat.push((version.to_string(), date, false));
        } else if let Some(derniere) = resultat.last_mut()
            && !ligne.trim().is_empty()
        {
            derniere.2 = true;
        }
    }
    // « Non publié » n'est pas une version.
    resultat.retain(|(v, _, _)| v.chars().next().is_some_and(|c| c.is_ascii_digit()));
    resultat
}

fn est_date(d: &str) -> bool {
    let o = d.as_bytes();
    o.len() == 10
        && o[4] == b'-'
        && o[7] == b'-'
        && o.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn numeros(v: &str) -> Vec<u64> {
    v.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

#[test]
fn le_changelog_a_une_section_datee_pour_la_version_construite() {
    let version = env!("CARGO_PKG_VERSION");
    let texte = std::fs::read_to_string(chemin_changelog()).expect("lecture de CHANGELOG.md");
    let journal = sections(&texte);

    let entree = journal
        .iter()
        .find(|(v, _, _)| v == version)
        .unwrap_or_else(|| {
            panic!("CHANGELOG.md n'a pas de section « ## [{version}] - AAAA-MM-JJ »")
        });
    assert!(
        entree.1.is_some(),
        "la section {version} du CHANGELOG doit être datée (AAAA-MM-JJ)"
    );
    assert!(entree.2, "la section {version} du CHANGELOG est vide");
    assert_eq!(
        journal[0].0, version,
        "la version de Cargo.toml doit être la plus récente du CHANGELOG"
    );

    for paire in journal.windows(2) {
        assert!(
            numeros(&paire[0].0) > numeros(&paire[1].0),
            "ordre : {} doit être au-dessus de {} (et sans doublon)",
            paire[0].0,
            paire[1].0
        );
    }
    for (v, date, _) in &journal {
        assert!(date.is_some(), "la version {v} n'a pas de date");
    }
}
