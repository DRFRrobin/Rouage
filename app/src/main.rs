// Pas de fenêtre console sous Windows en version release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Exécutable Rouage : fenêtre Slint branchée sur le fichier Rouage (`.rge`).

mod autostart;
mod backups;
mod controller;
mod files;
mod i18n;
mod instance;
mod notify;
mod ocr;
mod pdf;
mod settings;
mod update;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rouage_storage::{StorageError, Store};
use settings::Settings;

slint::include_modules!();

/// Fichier créé au premier lancement. Celui des versions 0.1.x (`.rouage`) est repris s'il existe.
fn default_file() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let old = home.join("mes-vehicules.rouage");
    if old.is_file() {
        return old;
    }
    home.join("mes-vehicules.rge")
}

/// Fichier passé en argument (double-clic sur un `.rge`, « Ouvrir avec »), options écartées.
fn file_argument() -> Option<PathBuf> {
    std::env::args_os()
        .skip(1)
        .find(|a| !a.to_string_lossy().starts_with("--"))
        .map(PathBuf::from)
}

/// Fichier à ouvrir : celui passé en argument, sinon le dernier ouvert, sinon le fichier par
/// défaut. Si le fichier passé en argument ne s'ouvre pas, Rouage démarre sur le dernier fichier
/// et le dernier élément du résultat dit pourquoi.
///
/// Le booléen dit si le fichier est protégé par mot de passe : il sera demandé dans la fenêtre,
/// et la base renvoyée n'est en attendant qu'une base vide en mémoire.
#[allow(clippy::type_complexity)]
fn open_start_file(
    settings: &Settings,
) -> Result<(Store, PathBuf, bool, Option<String>), rouage_storage::StorageError> {
    let open = |path: PathBuf| match Store::open(&path) {
        Err(StorageError::PasswordRequired) => Ok((Store::open_in_memory()?, path, true)),
        r => r.map(|s| (s, path, false)),
    };
    let mut failure = None;
    if let Some(path) = file_argument() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !path.is_file() {
            failure = Some(i18n::trf(
                "Impossible d'ouvrir « {} » : {}",
                &[&name, &i18n::tr("fichier introuvable")],
            ));
        } else {
            match open(path) {
                Ok((s, p, locked)) => return Ok((s, p, locked, None)),
                Err(e) => {
                    failure = Some(i18n::trf(
                        "Impossible d'ouvrir « {} » : {}",
                        &[&name, &e.to_string()],
                    ))
                }
            }
        }
    }
    if let Some(last) = settings.recent.iter().find(|p| p.is_file())
        && let Ok((s, p, locked)) = open(last.clone())
    {
        return Ok((s, p, locked, failure));
    }
    open(default_file()).map(|(s, p, locked)| (s, p, locked, failure))
}

/// Remet la fenêtre au premier plan (fichier envoyé par un double-clic).
fn bring_to_front(ui: &AppWindow) {
    use slint::ComponentHandle;
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let settings = Settings::load();
    if std::env::args_os().any(|a| a == autostart::FLAG) {
        // Lancement au démarrage de l'ordinateur : notification des échéances, sans fenêtre.
        let lang = std::env::var("ROUAGE_LANG").unwrap_or_else(|_| settings.language.clone());
        i18n::set_rust_language(&lang);
        if let Some(path) = settings.recent.iter().find(|p| p.is_file()).cloned() {
            controller::notify_only(path, settings);
        }
        return Ok(());
    }
    autostart::refresh();
    // Rouage est déjà ouvert : c'est sa fenêtre qui ouvre le fichier double-cliqué.
    if let Some(file) = file_argument()
        && instance::hand_over(&file)
    {
        return Ok(());
    }
    let lang = std::env::var("ROUAGE_LANG").unwrap_or_else(|_| settings.language.clone());
    i18n::set_rust_language(&lang);
    let (store, path, locked, failure) = open_start_file(&settings)?;

    let ui = AppWindow::new()?;
    // Après la création de la fenêtre seulement (exigence de Slint). Sans cet appel, Slint suit
    // la langue du système. `ROUAGE_LANG` remplace le réglage (captures d'écran, tests).
    i18n::set_language(&lang);
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    controller::install(&ui, store, path, settings, locked);
    if let Some(msg) = failure {
        ui.set_status_text(msg.into());
    }

    // Fichiers double-cliqués pendant que cette fenêtre est ouverte.
    let weak = ui.as_weak();
    instance::listen(move |file| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_open_recent(file.to_string_lossy().as_ref().into());
            bring_to_front(&ui);
        });
    });

    start_update_check(&ui);

    let result = ui.run();
    files::cleanup_temp();
    result?;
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
                ui.set_status_text(slint::format!("Impossible d'ouvrir « {} » : {}", url, e));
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
