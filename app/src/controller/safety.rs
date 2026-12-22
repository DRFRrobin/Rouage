//! Sécurité du fichier : vérification d'intégrité à l'ouverture, copie de sécurité quotidienne,
//! restauration de la dernière copie, compactage.

use std::path::PathBuf;

use slint::SharedString;

use super::{Ctx, Msg, Notice, Outcome, State, done, file_label, open_path, today};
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

/// Au lancement, le fichier n'a pas pu être ouvert : dit pourquoi et propose la suite.
pub(super) fn show_start_problem(st: &State, ui: &AppWindow, problem: &str) {
    let backup = backups_dir(st).is_some_and(|d| !backups::list(&d).is_empty());
    ui.set_has_backup(backup);
    ui.set_start_problem(problem.into());
}

fn backups_dir(st: &State) -> Option<PathBuf> {
    backups::root().map(|r| backups::dir_for(&r, &st.path))
}

/// Vérifie le fichier ouvert ; s'il est sain, fait la copie de sécurité du jour.
/// Renvoie vrai si le fichier est sain. Sinon, la fenêtre d'alerte est affichée.
pub(super) fn check(st: &State, ui: &AppWindow) -> bool {
    let problems = match st.store.integrity_problems() {
        Ok(p) => p,
        Err(e) => vec![e.to_string()],
    };
    if problems.is_empty() {
        ui.set_integrity_problems(SharedString::default());
        if let Some(root) = backups::root() {
            // Une copie impossible (disque plein…) ne doit pas empêcher de travailler.
            if let Err(e) = backups::daily(&st.store, &st.path, &root, today()) {
                eprintln!("copie de sécurité impossible : {e}");
            }
        }
        return true;
    }
    let latest = backups_dir(st)
        .map(|d| backups::list(&d))
        .and_then(|l| l.into_iter().next());
    ui.set_has_backup(latest.is_some());
    ui.set_integrity_problems(problems.join("\n").into());
    false
}

/// Recopie la dernière copie de sécurité à côté du fichier abîmé, sous le nom
/// `<nom> (restauré).rge`, puis l'ouvre. Le fichier abîmé n'est pas modifié.
fn restore_latest(st: &mut State, ui: &AppWindow) -> Outcome {
    let latest = backups_dir(st)
        .map(|d| backups::list(&d))
        .and_then(|l| l.into_iter().next())
        .ok_or_else(|| Notice::new(Msg::Error, "aucune copie de sécurité"))?;
    let stem = st
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "rouage".into());
    let dir = st.path.parent().map(PathBuf::from).unwrap_or_default();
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
