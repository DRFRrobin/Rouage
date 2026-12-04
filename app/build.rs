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
    windows_icon();
}

/// Windows : intègre l'icône du logo (icons/icon.ico, toutes tailles de 16 à 256 px) à rouage.exe,
/// pour l'Explorateur, la barre des tâches et les raccourcis. Les propriétés du fichier (nom,
/// version, description) viennent de Cargo.toml.
#[cfg(windows)]
fn windows_icon() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("icons/icon.ico")
        .set("ProductName", "Rouage")
        .set("FileDescription", "Rouage")
        .set("LegalCopyright", "Damien");
    res.compile()
        .expect("ressources Windows (icône de rouage.exe)");
}

#[cfg(not(windows))]
fn windows_icon() {}
