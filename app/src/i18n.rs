//! Traduction des quelques textes produits côté Rust (notifications…), avec le même fichier
//! `rouage.po` que l'interface Slint. Le français est la langue source.
//!
//! `tr("…")` et `trf("… {} …", &[…])` : chaque texte doit avoir sa traduction dans le `.po`
//! (vérifié par `tests/translations.rs`).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

const PO_EN: &str = include_str!("../../lang/en/LC_MESSAGES/rouage.po");

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Choisit la langue de l'interface (textes Slint et Rust, nombres et montants) : `"en"` pour
/// l'anglais, sinon le français. À appeler après la création de la fenêtre (exigence de Slint).
pub fn set_language(lang: &str) {
    set_rust_language(lang);
    let en = lang.starts_with("en");
    let _ = slint::select_bundled_translation(if en { "en" } else { "" });
}

/// Langue des seuls textes Rust (nombres, montants, notifications), sans toucher à Slint :
/// pour le lancement sans fenêtre.
pub fn set_rust_language(lang: &str) {
    let en = lang.starts_with("en");
    ENGLISH.store(en, Ordering::Relaxed);
    rouage_core::input::set_english(en);
}

/// L'interface est-elle en anglais ?
pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

fn english() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| parse_po(PO_EN))
}

fn unescape(s: &str) -> String {
    s.replace("\\\"", "\"").replace("\\n", "\n")
}

fn parse_po(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut id: Option<String> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("msgid \"") {
            id = rest.strip_suffix('"').map(unescape);
        } else if let Some(rest) = line.strip_prefix("msgstr \"")
            && let (Some(id), Some(s)) = (id.take(), rest.strip_suffix('"'))
            && !id.is_empty()
            && !s.is_empty()
        {
            map.insert(id, unescape(s));
        }
    }
    map
}

/// Texte traduit dans la langue choisie.
pub fn tr(fr: &str) -> String {
    if ENGLISH.load(Ordering::Relaxed)
        && let Some(en) = english().get(fr)
    {
        return en.clone();
    }
    fr.to_string()
}

/// Texte traduit dont chaque `{}` est remplacé, dans l'ordre, par `args`.
pub fn trf(fr: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let text = tr(fr);
    let mut parts = text.split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, part) in parts.enumerate() {
        out.push_str(args.get(i).copied().unwrap_or_default());
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(trf("a {} b {}", &["1", "2"]), "a 1 b 2");
        assert_eq!(trf("sans", &[]), "sans");
    }

    #[test]
    fn po_is_parsed() {
        let map = parse_po("msgid \"Bonjour « {} »\"\nmsgstr \"Hello \\\"{}\\\"\"\n");
        assert_eq!(map.get("Bonjour « {} »").unwrap(), "Hello \"{}\"");
    }
}
