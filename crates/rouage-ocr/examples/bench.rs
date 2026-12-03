//! Mesure de la lecture des cartes grises : `cargo run --release -p rouage-ocr --example bench --
//! <dossier-modèles> [--tesseract] <images…>`. Chaque image `x.png` est accompagnée de `x.png.json`
//! (rubriques attendues, `{"A": "AB-123-CD", …}`). Affiche le taux de rubriques exactes par moteur.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use rouage_core::registration::{clean, field};
use rouage_ocr::engine::Engine;
use rouage_ocr::preprocess::prepare;
use rouage_ocr::{RegistrationFields, parse_registration};

fn truth(path: &str) -> BTreeMap<String, String> {
    let raw = std::fs::read_to_string(format!("{path}.json")).expect("vérité terrain");
    // JSON plat de chaînes : un analyseur minimal suffit pour l'outil de mesure.
    raw.trim()
        .trim_matches(['{', '}'])
        .split("\", \"")
        .filter_map(|kv| {
            let (k, v) = kv.split_once("\": \"")?;
            Some((
                k.trim_matches('"').to_string(),
                v.trim_matches('"').to_string(),
            ))
        })
        .collect()
}

fn tesseract(bytes: &[u8]) -> Option<String> {
    let img = prepare(bytes).ok()?;
    let tmp = std::env::temp_dir().join("rouage-bench.png");
    img.save(&tmp).ok()?;
    let out = Command::new("tesseract")
        .args([tmp.to_str()?, "-", "-l", "fra", "--psm", "11"])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Default)]
struct Score {
    ok: usize,
    total: usize,
    secs: f64,
    flagged_wrong: usize,
    wrong: usize,
}

fn compare(found: &RegistrationFields, expected: &BTreeMap<String, String>, s: &mut Score) {
    for (code, want) in expected {
        let Some(def) = field(code) else { continue };
        s.total += 1;
        let want = clean(def.kind, want);
        match found.get(def.code) {
            Some(f) if f.value == want => s.ok += 1,
            Some(f) => {
                if std::env::var_os("BENCH_DEBUG").is_some() {
                    eprintln!(
                        "  {code}: attendu {want:?}, lu {:?} ({:.2})",
                        f.value, f.confidence
                    );
                }
                s.wrong += 1;
                if f.confidence < 0.8 {
                    s.flagged_wrong += 1;
                }
            }
            None => {
                if std::env::var_os("BENCH_DEBUG").is_some() {
                    eprintln!("  {code}: attendu {want:?}, absent");
                }
            }
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let models = args.remove(0);
    let with_tess = args.first().is_some_and(|a| a == "--tesseract");
    if with_tess {
        args.remove(0);
    }
    let engine = Engine::load(Path::new(&models)).expect("modèles");
    let (mut a, mut b) = (Score::default(), Score::default());
    for img in &args {
        let bytes = std::fs::read(img).unwrap();
        let expected = truth(img);
        let t = Instant::now();
        let r = engine.read_registration(&bytes).unwrap();
        a.secs += t.elapsed().as_secs_f64();
        compare(&r.fields, &expected, &mut a);
        if with_tess {
            let t = Instant::now();
            if let Some(text) = tesseract(&bytes) {
                b.secs += t.elapsed().as_secs_f64();
                compare(&parse_registration(&text), &expected, &mut b);
            }
        }
    }
    let show = |name: &str, s: &Score| {
        println!(
            "{name}: {}/{} rubriques exactes ({:.1} %), {} fausses dont {} signalées « à vérifier », {:.2} s par carte",
            s.ok,
            s.total,
            100.0 * s.ok as f64 / s.total.max(1) as f64,
            s.wrong,
            s.flagged_wrong,
            s.secs / args.len().max(1) as f64
        );
    };
    show("ocrs", &a);
    if with_tess {
        show("tesseract", &b);
    }
}
