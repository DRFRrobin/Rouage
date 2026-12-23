//! Chaque texte `@tr("…")` de l'interface doit avoir sa traduction anglaise dans
//! `lang/en/LC_MESSAGES/rouage.po` ; sinon l'interface anglaise mélangerait les langues.

use std::collections::HashSet;
use std::path::Path;

const PO_EN: &str = include_str!("../../lang/en/LC_MESSAGES/rouage.po");

/// Contenu de tous les fichiers `.slint` de `dir` et de ses sous-dossiers.
fn slint_sources(dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("lecture de app/ui") {
        let path = entry.expect("entrée de app/ui").path();
        if path.is_dir() {
            slint_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "slint") {
            out.push(std::fs::read_to_string(&path).expect("lecture d'un fichier .slint"));
        }
    }
}

/// Chaînes `@tr("…")` des fichiers Slint (les guillemets échappés ne sont pas utilisés).
fn ui_strings() -> Vec<String> {
    let mut sources = Vec::new();
    slint_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("ui"),
        &mut sources,
    );
    assert!(sources.len() > 2, "fichiers .slint introuvables");
    sources
        .iter()
        .flat_map(|ui| ui.split("@tr(\"").skip(1))
        .filter_map(|rest| rest.split_once('"').map(|(s, _)| s.to_string()))
        .collect()
}

/// msgid → msgstr du fichier .po (entrées sur une ligne).
fn po_entries() -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let mut id = None;
    for line in PO_EN.lines() {
        if let Some(rest) = line.strip_prefix("msgid \"") {
            id = rest.strip_suffix('"');
        } else if let Some(rest) = line.strip_prefix("msgstr \"")
            && let (Some(id), Some(s)) = (id.take(), rest.strip_suffix('"'))
            && !id.is_empty()
        {
            out.push((id, s));
        }
    }
    out
}

#[test]
fn every_label_is_translated() {
    let entries = po_entries();
    let translated: HashSet<&str> = entries
        .iter()
        .filter(|(_, s)| !s.is_empty())
        .map(|(id, _)| *id)
        .collect();
    let missing: Vec<String> = ui_strings()
        .into_iter()
        .filter(|s| !translated.contains(s.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "textes sans traduction anglaise dans rouage.po : {missing:#?}"
    );
}

#[test]
fn placeholders_match() {
    for (id, s) in po_entries() {
        assert_eq!(
            id.matches("{}").count(),
            s.matches("{}").count(),
            "nombre de {{}} différent pour « {id} »"
        );
    }
}

/// Contenu des fichiers Rust de `app/src`.
fn rust_sources(dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("lecture de app/src") {
        let path = entry.expect("entrée de app/src").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("i18n.rs") {
            out.push(std::fs::read_to_string(&path).expect("lecture d'un fichier .rs"));
        }
    }
}

#[test]
fn every_rust_text_is_translated() {
    let mut sources = Vec::new();
    rust_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    let entries = po_entries();
    let translated: HashSet<&str> = entries
        .iter()
        .filter(|(_, s)| !s.is_empty())
        .map(|(id, _)| *id)
        .collect();
    let missing: Vec<String> = sources
        .iter()
        .flat_map(|src| {
            // Le texte peut être à la ligne après la parenthèse.
            // `push_str(` et les autres mots qui finissent par « tr( » ne comptent pas.
            let calls: Vec<&str> = src.split("tr(").collect();
            calls
                .windows(2)
                .filter(|w| !w[0].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
                .map(|w| w[1])
                .chain(src.split("trf(").skip(1))
                .filter_map(|rest| rest.trim_start().strip_prefix('"')?.split_once('"'))
                .map(|(s, _)| s.to_string())
                .collect::<Vec<_>>()
        })
        .filter(|s| !translated.contains(s.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "textes Rust sans traduction anglaise dans rouage.po : {missing:#?}"
    );
}
