// Pas de fenêtre console sous Windows en version release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Exécutable Rouage : fenêtre Slint branchée sur le fichier `.rouage`.

mod update;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use rouage_core::{Vehicle, VehicleKind};
use rouage_storage::Store;
use slint::{ModelRc, VecModel};

slint::include_modules!();

fn default_file() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("mes-vehicules.rouage")
}

fn rows(store: &Store) -> Vec<VehicleRow> {
    store
        .list_vehicles()
        .unwrap_or_default()
        .into_iter()
        .map(|v| VehicleRow {
            name: v.name.into(),
            kind: VehicleKind::ALL
                .iter()
                .position(|k| *k == v.kind)
                .unwrap_or(0) as i32,
            plate: v.plate.unwrap_or_default().into(),
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let lang = std::env::var("ROUAGE_LANG").unwrap_or_else(|_| "fr".into());
    if lang != "fr" {
        // Le français est la langue source : rien à charger pour lui.
        let _ = slint::select_bundled_translation(&lang);
    }

    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(default_file);
    let store = Rc::new(Store::open(&path)?);

    let ui = AppWindow::new()?;
    ui.set_file_path(path.display().to_string().into());
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    let model = Rc::new(VecModel::from(rows(&store)));
    ui.set_vehicles(ModelRc::from(model.clone()));

    let weak = ui.as_weak();
    ui.on_add_vehicle(move |name, kind_index| {
        let kind = VehicleKind::ALL
            .get(kind_index as usize)
            .copied()
            .unwrap_or(VehicleKind::Other);
        let msg = match store.insert_vehicle(&Vehicle::new(kind, name.as_str())) {
            Ok(_) => {
                model.set_vec(rows(&store));
                slint::format!("« {} » ajouté.", name)
            }
            Err(e) => slint::format!("Erreur : {}", e),
        };
        if let Some(ui) = weak.upgrade() {
            ui.set_status_text(msg);
        }
    });

    start_update_check(&ui);

    ui.run()?;
    Ok(())
}

/// Vérifie en arrière-plan s'il existe une nouvelle version et affiche le bandeau si oui.
fn start_update_check(ui: &AppWindow) {
    if !update::enabled() {
        return;
    }
    let pending: Arc<Mutex<Option<update::Available>>> = Arc::default();

    let weak = ui.as_weak();
    let found = pending.clone();
    std::thread::spawn(move || match update::check() {
        Ok(Some(available)) => {
            let version = available.version().to_string();
            let manual = matches!(available, update::Available::Download { .. });
            *found.lock().unwrap() = Some(available);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_update_version(version.into());
                ui.set_update_manual(manual);
                ui.set_update_available(true);
            });
        }
        Ok(None) => {}
        // Hors ligne ou pas encore de release : on n'embête pas l'utilisateur.
        Err(e) => eprintln!("vérification des mises à jour impossible : {e}"),
    });

    let weak = ui.as_weak();
    ui.on_install_update(move || match pending.lock().unwrap().take() {
        Some(update::Available::Download { url, .. }) => {
            // Le bandeau reste affiché : l'installation se fait depuis la page ouverte.
            if let Err(e) = open::that_detached(&url)
                && let Some(ui) = weak.upgrade()
            {
                ui.set_status_text(slint::format!("Impossible d'ouvrir {} : {}", url, e));
            }
        }
        Some(update::Available::Install(up)) => {
            if let Some(ui) = weak.upgrade() {
                ui.set_update_busy(true);
            }
            let weak = weak.clone();
            std::thread::spawn(move || {
                // Sous Windows, l'installateur est lancé puis Rouage se ferme ; il se relance après.
                if let Err(e) = up.download_and_install() {
                    let msg = format!("Échec de la mise à jour : {e}");
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        ui.set_update_busy(false);
                        ui.set_update_available(false);
                        ui.set_status_text(msg.into());
                    });
                }
            });
        }
        None => {}
    });
}
