//! Mot de passe du fichier : ouverture d'un fichier protégé, protection, changement et retrait.
//! Le chiffrement lui-même (SQLCipher) est dans `rouage-storage`.

use std::path::Path;

use rouage_storage::{MIN_PASSWORD_LEN, StorageError, Store};
use slint::SharedString;

use super::{Ctx, Msg, Notice, State, done, file_label, opened, use_store};
use crate::AppWindow;
use crate::i18n::{tr, trf};

/// Modes de la boîte de dialogue (même ordre que `password-mode` d'app.slint).
const UNLOCK: i32 = 1;
const SET: i32 = 2;
const CHANGE: i32 = 3;
const REMOVE: i32 = 4;

/// Demande le mot de passe du fichier protégé `path`.
pub(super) fn ask(st: &mut State, ui: &AppWindow, path: &Path) {
    st.unlock_path = Some(path.to_path_buf());
    ui.set_password_file(file_label(path).into());
    ui.set_password_error(SharedString::default());
    ui.set_password_startup(st.placeholder);
    ui.set_password_mode(UNLOCK);
}

fn close(st: &mut State, ui: &AppWindow) {
    st.unlock_path = None;
    ui.set_password_error(SharedString::default());
    ui.set_password_mode(0);
}

fn error(ui: &AppWindow, text: String) -> Result<Option<Notice>, Notice> {
    ui.set_password_error(text.into());
    Ok(None)
}

/// Nouveau mot de passe acceptable ? Renvoie le message d'erreur sinon.
fn check_new(new: &str, confirmation: &str) -> Option<String> {
    if new.chars().count() < MIN_PASSWORD_LEN {
        return Some(trf(
            "Le mot de passe doit faire au moins {} caractères.",
            &[&MIN_PASSWORD_LEN.to_string()],
        ));
    }
    if new != confirmation {
        return Some(tr("Les deux saisies ne correspondent pas."));
    }
    None
}

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    let c = ctx.clone();
    ui.on_password_open(move |mode| {
        c.run(|st, ui| {
            st.unlock_path = None;
            ui.set_password_error(SharedString::default());
            ui.set_password_startup(false);
            ui.set_password_mode(mode);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_password_cancel(move || {
        c.run(|st, ui| {
            close(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_password_submit(move |current, new, confirmation| {
        c.run(|st, ui| {
            let mode = ui.get_password_mode();
            match mode {
                UNLOCK => {
                    let Some(path) = st.unlock_path.clone() else {
                        close(st, ui);
                        return Ok(None);
                    };
                    let store = match Store::open_with_password(&path, &current) {
                        Ok(store) => store,
                        Err(StorageError::WrongPassword) => {
                            return error(ui, tr("Mot de passe incorrect."));
                        }
                        Err(e) => {
                            close(st, ui);
                            return Err(Notice(
                                Msg::FileOpenFailed,
                                file_label(&path),
                                e.to_string(),
                            ));
                        }
                    };
                    // Un fichier ouvert ailleurs laisse la demande affichée.
                    if let Err(Notice(..)) = super::lock(&path) {
                        return error(
                            ui,
                            tr("Ce fichier est déjà ouvert dans une autre fenêtre de Rouage."),
                        );
                    }
                    close(st, ui);
                    use_store(st, ui, store, &path)?;
                    Ok(Some(opened(st, &path)))
                }
                SET | CHANGE => {
                    if mode == CHANGE && !st.store.password_matches(&current) {
                        return error(ui, tr("Mot de passe actuel incorrect."));
                    }
                    if let Some(text) = check_new(&new, &confirmation) {
                        return error(ui, text);
                    }
                    let path = st.path.clone();
                    st.store.set_password(&path, Some(&new))?;
                    close(st, ui);
                    ui.set_file_protected(true);
                    done(if mode == SET {
                        Msg::PasswordSet
                    } else {
                        Msg::PasswordChanged
                    })
                }
                REMOVE => {
                    if !st.store.password_matches(&current) {
                        return error(ui, tr("Mot de passe actuel incorrect."));
                    }
                    let path = st.path.clone();
                    st.store.set_password(&path, None)?;
                    close(st, ui);
                    ui.set_file_protected(false);
                    done(Msg::PasswordRemoved)
                }
                _ => {
                    close(st, ui);
                    Ok(None)
                }
            }
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_password_rules() {
        assert!(check_new("court", "court").is_some());
        assert!(check_new("assez long", "assez lonG").is_some());
        assert!(check_new("assez long", "assez long").is_none());
        // Les caractères comptent, pas les octets.
        assert!(check_new("éééééé", "éééééé").is_some());
    }
}
