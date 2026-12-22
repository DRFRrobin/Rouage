// Pas de fenêtre console sous Windows en version release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Exécutable Rouage : fenêtre Slint branchée sur le fichier Rouage (`.rge`).

mod autostart;
mod backups;
mod controller;
mod files;
mod i18n;
mod instance;
mod journal;
mod lock;
mod notify;
mod ocr;
mod pdf;
mod settings;
mod update;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use controller::{Start, StartState};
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

/// Ouvre le fichier du lancement : celui passé en argument, sinon le dernier ouvert, sinon le
/// fichier par défaut (créé s'il n'existe pas). S'il ne s'ouvre pas, la fenêtre dit pourquoi et
/// laisse choisir : ouvrir un autre fichier à la place ferait saisir au mauvais endroit.
fn open_start_file(settings: &Settings) -> Result<Start, StorageError> {
    let chosen = file_argument().or_else(|| settings.recent.first().cloned());
    let must_exist = chosen.is_some();
    let path = chosen.unwrap_or_else(default_file);
    let name = files::file_name(&path);
    let (store, state) = if must_exist && !path.is_file() {
        let text = i18n::trf(
            "« {} » est introuvable. S'il est sur une clé USB ou un disque externe, branchez-le puis réessayez.",
            &[&name],
        );
        (None, StartState::Failed(text))
    } else {
        match lock::FileLock::acquire(&path) {
            Err(lock::Locked) => {
                let text = i18n::trf(
                    "« {} » est déjà ouvert dans une autre fenêtre de Rouage. Fermez-la, puis réessayez.",
                    &[&name],
                );
                (None, StartState::Failed(text))
            }
            Ok(lock) => match Store::open(&path) {
                Ok(store) => (Some(store), StartState::Ready(lock)),
                Err(StorageError::PasswordRequired) => (None, StartState::Protected),
                Err(e) => {
                    let text =
                        i18n::trf("Impossible d'ouvrir « {} » : {}", &[&name, &e.to_string()]);
                    (None, StartState::Failed(text))
                }
            },
        }
    };
    let store = match store {
        Some(store) => store,
        None => Store::open_in_memory()?,
    };
    Ok(Start { store, path, state })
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
    journal::init();
    let settings = Settings::load();
    if std::env::args_os().any(|a| a == autostart::FLAG) {
        // Lancement au démarrage de l'ordinateur : notification des échéances, sans fenêtre.
        let lang = std::env::var("ROUAGE_LANG").unwrap_or_else(|_| settings.language.clone());
        i18n::set_rust_language(&lang);
        controller::notify_only(&settings);
        return Ok(());
    }
    autostart::refresh();
    // Rouage est déjà ouvert : sa fenêtre passe devant et ouvre le fichier double-cliqué.
    if instance::hand_over(file_argument().as_deref()) {
        return Ok(());
    }
    files::cleanup_old_temp();
    let lang = std::env::var("ROUAGE_LANG").unwrap_or_else(|_| settings.language.clone());
    i18n::set_rust_language(&lang);
    let start = open_start_file(&settings)?;

    let ui = AppWindow::new()?;
    // Après la création de la fenêtre seulement (exigence de Slint). Sans cet appel, Slint suit
    // la langue du système. `ROUAGE_LANG` remplace le réglage (captures d'écran, tests).
    i18n::set_language(&lang);
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    let closing = controller::install(&ui, start, settings);

    // Fichiers double-cliqués pendant que cette fenêtre est ouverte.
    let weak = ui.as_weak();
    instance::listen(move |file| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if let Some(file) = file {
                ui.invoke_open_recent(file.to_string_lossy().as_ref().into());
            }
            bring_to_front(&ui);
        });
    });

    start_update_check(&ui);

    let result = ui.run();
    closing.run();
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
        Err(e) => journal::note(&format!("vérification des mises à jour impossible : {e}")),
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
