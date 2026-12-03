use slint_build::DefaultTranslationContext;

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations(concat!(env!("CARGO_MANIFEST_DIR"), "/../lang"))
        // Sans cela, Slint cherche chaque texte avec le nom du composant comme `msgctxt`,
        // et les entrées de rouage.po (sans contexte) ne seraient jamais trouvées.
        .with_default_translation_context(DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config)
        .expect("compilation de l'interface Slint");
}
