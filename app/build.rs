use slint_build::DefaultTranslationContext;

fn main() {
    // Style des quelques widgets standard encore utilisés (barres de défilement, menus) :
    // le même sur tous les systèmes, le reste de l'interface est dessiné par Rouage.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations(concat!(env!("CARGO_MANIFEST_DIR"), "/../lang"))
        // Sans cela, Slint cherche chaque texte avec le nom du composant comme `msgctxt`,
        // et les entrées de rouage.po (sans contexte) ne seraient jamais trouvées.
        .with_default_translation_context(DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config)
        .expect("compilation de l'interface Slint");
}
