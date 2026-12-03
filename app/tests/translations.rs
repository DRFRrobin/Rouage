//! Chaque texte `@tr("…")` de l'interface doit avoir sa traduction anglaise dans
//! `lang/en/LC_MESSAGES/rouage.po` ; sinon l'interface anglaise mélangerait les langues.

use std::collections::HashSet;

const UI: &[&str] = &[
    include_str!("../ui/app.slint"),
    include_str!("../ui/splash.slint"),
];
const PO_EN: &str = include_str!("../../lang/en/LC_MESSAGES/rouage.po");

/// Chaînes `@tr("…")` des fichiers Slint (les guillemets échappés ne sont pas utilisés).
fn ui_strings() -> Vec<&'static str> {
    UI.iter()
        .flat_map(|ui| ui.split("@tr(\"").skip(1))
        .filter_map(|rest| rest.split_once('"').map(|(s, _)| s))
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
    let missing: Vec<&str> = ui_strings()
        .into_iter()
        .filter(|s| !translated.contains(s))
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
