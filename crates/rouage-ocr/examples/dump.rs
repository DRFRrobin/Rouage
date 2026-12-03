//! Affiche le texte reconnu d'une image : `… --example dump -- <dossier-modèles> <image>`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let e = rouage_ocr::engine::Engine::load(std::path::Path::new(&a[1])).unwrap();
    let r = e.read_registration(&std::fs::read(&a[2]).unwrap()).unwrap();
    println!("{}\n--- {} quart(s) de tour", r.text, r.turns);
    for (k, f) in &r.fields {
        println!("{k:6} {:30} {:.2}", f.value, f.confidence);
    }
}
