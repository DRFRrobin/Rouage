//! Sécurité du fichier : vérification d'intégrité à l'ouverture, copie de sécurité quotidienne,
//! restauration de la dernière copie, compactage.

use std::path::{Path, PathBuf};

use slint::SharedString;

use super::{Ctx, Msg, Notice, Outcome, State, done, file_label, open_path, today};
use crate::i18n::{tr, trf};
use crate::{AppWindow, backups, files};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_check_file(move || {
        c.run(|st, ui| {
            if check(st, ui) {
                done(Msg::IntegrityOk)
            } else {
                Ok(None)
            }
        })
    });

    let c = ctx.clone();
    ui.on_open_backups(move || {
        c.run(|st, _| {
            let dir = backups_dir(st).ok_or_else(|| Notice::new(Msg::Error, "dossier"))?;
            std::fs::create_dir_all(&dir).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
            open::that_detached(&dir).map_err(|e| Notice::new(Msg::OpenFailed, e.to_string()))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_choose_backup_dir(move || {
        c.run(|st, ui| {
            let Some(dir) = files::pick_folder() else {
                return Ok(None);
            };
            // Essai tout de suite : mieux vaut savoir maintenant que le dossier n'accepte rien.
            backups::daily(&st.store, &st.path, &dir, today())
                .map_err(|e| Notice::new(Msg::BackupFailed, e.to_string()))?;
            let name = dir.display().to_string();
            st.settings.backup_dir = Some(dir);
            st.settings.save();
            ui.set_backup_dir(name.as_str().into());
            Ok(Some(Notice::new(Msg::BackupDirSet, name)))
        })
    });

    let c = ctx.clone();
    ui.on_clear_backup_dir(move || {
        c.run(|st, ui| {
            st.settings.backup_dir = None;
            st.settings.save();
            ui.set_backup_dir(SharedString::default());
            done(Msg::BackupDirCleared)
        })
    });

    let c = ctx.clone();
    ui.on_open_journal(move || {
        c.run(|_, _| {
            let path = crate::journal::path().ok_or_else(|| Notice::new(Msg::Error, "dossier"))?;
            if !path.is_file() {
                return done(Msg::JournalEmpty);
            }
            open::that_detached(&path).map_err(|e| Notice::new(Msg::OpenFailed, e.to_string()))?;
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_restore_backup(move || c.run(restore_latest));

    let c = ctx.clone();
    ui.on_retry_start(move || {
        c.run(|st, ui| {
            let path = st.path.clone();
            if path.is_file() {
                return open_path(st, ui, &path);
            }
            Err(Notice::new(Msg::StillMissing, file_label(&path)))
        })
    });

    let c = ctx.clone();
    ui.on_compact_file(move || {
        c.run(|st, _| {
            let before = st.store.file_size()?;
            st.store.compact()?;
            let after = st.store.file_size()?;
            Ok(Some(Notice(
                Msg::Compacted,
                files::human_size(before),
                files::human_size(after),
            )))
        })
    });
}

/// Le fichier `path` n'a pas pu être ouvert : dit pourquoi et propose la suite.
pub(super) fn show_problem(st: &mut State, ui: &AppWindow, path: &Path, problem: &str) {
    ui.set_has_backup(latest_backup(st, path).is_some());
    ui.set_problem_at_start(st.placeholder);
    ui.set_start_problem(problem.into());
    st.restore_from = Some(path.to_path_buf());
}

fn backups_dir(st: &State) -> Option<PathBuf> {
    backups::root().map(|r| backups::dir_for(&r, &st.path))
}

/// Dernière copie du fichier `path`, dans l'un ou l'autre emplacement.
fn latest_backup(st: &State, path: &Path) -> Option<PathBuf> {
    [backups::root(), st.settings.backup_dir.clone()]
        .into_iter()
        .flatten()
        .filter_map(|r| {
            backups::list(&backups::dir_for(&r, path))
                .into_iter()
                .next()
        })
        .max_by_key(|p| p.file_name().map(|n| n.to_owned()))
}

/// Copie dans le dossier des réglages et dans le second emplacement. Renvoie la première erreur.
fn copy_everywhere(st: &State, copy: impl Fn(&Path) -> std::io::Result<()>) -> Option<String> {
    let mut error = None;
    let mut failed = |text: String| {
        crate::journal::note(&format!("copie de sécurité impossible : {text}"));
        error.get_or_insert(text);
    };
    match backups::root() {
        Some(root) => {
            if let Err(e) = copy(&root) {
                failed(e.to_string());
            }
        }
        None => failed(tr("dossier des réglages introuvable")),
    }
    if let Some(root) = &st.settings.backup_dir {
        // Disque débranché : ne pas recréer le dossier ailleurs à sa place.
        if !root.is_dir() {
            failed(trf(
                "« {} » est introuvable",
                &[&root.display().to_string()],
            ));
        } else if let Err(e) = copy(root) {
            failed(e.to_string());
        }
    }
    error
}

/// À la fermeture de Rouage ou au changement de fichier : copie du fichier s'il a changé.
pub(super) fn closing_copy(st: &State) {
    if !st.placeholder && st.store.changed().unwrap_or(false) {
        copy_everywhere(st, |root| {
            backups::closing(&st.store, &st.path, root, today())
        });
    }
}

/// Vérifie le fichier ouvert ; s'il est sain, fait la copie de sécurité du jour.
/// Renvoie vrai si le fichier est sain. Sinon, la fenêtre d'alerte est affichée.
pub(super) fn check(st: &mut State, ui: &AppWindow) -> bool {
    let problems = match st.store.integrity_problems() {
        Ok(p) => p,
        Err(e) => vec![e.to_string()],
    };
    if problems.is_empty() {
        ui.set_integrity_problems(SharedString::default());
        // Une copie impossible (disque plein…) ne doit pas empêcher de travailler : on prévient.
        st.backup_error = copy_everywhere(st, |root| {
            backups::daily(&st.store, &st.path, root, today()).map(|_| ())
        });
        return true;
    }
    st.restore_from = None;
    ui.set_has_backup(latest_backup(st, &st.path).is_some());
    ui.set_integrity_problems(problems.join("\n").into());
    false
}

/// Recopie la dernière copie de sécurité à côté du fichier abîmé, sous le nom
/// `<nom> (restauré).rge`, puis l'ouvre. Le fichier abîmé n'est pas modifié.
fn restore_latest(st: &mut State, ui: &AppWindow) -> Outcome {
    let damaged = st.restore_from.clone().unwrap_or_else(|| st.path.clone());
    let latest = latest_backup(st, &damaged)
        .ok_or_else(|| Notice::new(Msg::Error, "aucune copie de sécurité"))?;
    let stem = damaged
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "rouage".into());
    let dir = damaged.parent().map(PathBuf::from).unwrap_or_default();
    let mut target = dir.join(format!("{stem} (restauré).rge"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{stem} (restauré {n}).rge"));
        n += 1;
    }
    std::fs::copy(&latest, &target).map_err(|e| Notice::new(Msg::Error, e.to_string()))?;
    ui.set_integrity_problems(SharedString::default());
    open_path(st, ui, &target)?;
    Ok(Some(Notice::new(Msg::BackupRestored, file_label(&target))))
}
