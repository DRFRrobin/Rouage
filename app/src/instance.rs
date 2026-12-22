//! Une seule fenêtre Rouage : un double-clic sur un fichier `.rge` alors que Rouage est déjà
//! ouvert fait ouvrir ce fichier par la fenêtre existante, au lieu d'en lancer une seconde.
//!
//! La première instance écoute sur un canal local (tube nommé sous Windows, socket abstraite sous
//! Linux) propre à l'utilisateur. Une instance lancée ensuite s'y connecte, envoie le chemin de son
//! fichier (ou une ligne vide) et s'arrête. Si personne n'écoute, elle continue comme une instance normale.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Name, Stream, ToNsName, prelude::*,
};

/// Nom du canal : un par utilisateur (les tubes nommés de Windows sont communs à la machine).
fn channel_name() -> std::io::Result<Name<'static>> {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    let user: String = user
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("fr.rouage.app.{user}.sock").to_ns_name::<GenericNamespaced>()
}

/// Confie `path` à la fenêtre Rouage déjà ouverte ; sans fichier, lui demande de se montrer. `true` : c'est fait, cette instance peut
/// s'arrêter ; `false` : aucune fenêtre n'écoute.
pub fn hand_over(path: Option<&Path>) -> bool {
    let Ok(name) = channel_name() else {
        return false;
    };
    let Ok(mut stream) = Stream::connect(name) else {
        return false;
    };
    // Chemin absolu : l'autre instance n'a pas le même dossier courant.
    let path = path
        .map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()))
        .unwrap_or_default();
    allow_foreground();
    let line = format!("{}\n", path.to_string_lossy());
    stream.write_all(line.as_bytes()).is_ok() && stream.flush().is_ok()
}

/// Écoute les fichiers envoyés par les instances suivantes ; `on_file` est appelé (dans un fil
/// d'exécution à part) pour chacun, avec `None` pour une instance lancée sans fichier.
pub fn listen(on_file: impl Fn(Option<PathBuf>) + Send + 'static) {
    let Ok(name) = channel_name() else { return };
    let listener = match ListenerOptions::new().name(name).create_sync() {
        Ok(l) => l,
        Err(e) => {
            // Une autre fenêtre écoute déjà (lancée sans fichier) : rien de grave.
            eprintln!("canal entre instances indisponible : {e}");
            return;
        }
    };
    std::thread::spawn(move || {
        for conn in listener.incoming().filter_map(Result::ok) {
            let mut line = String::new();
            if BufReader::new(conn).read_line(&mut line).is_ok() {
                let path = line.trim_end_matches(['\r', '\n']);
                on_file((!path.is_empty()).then(|| PathBuf::from(path)));
            }
        }
    });
}

/// Windows ne laisse un programme passer au premier plan que si celui qui a la main l'y
/// autorise : l'instance lancée par le double-clic donne cette autorisation à la fenêtre existante.
#[cfg(windows)]
fn allow_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    // SAFETY : simple appel système, sans pointeur.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(not(windows))]
fn allow_foreground() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_name_is_valid() {
        assert!(channel_name().is_ok());
    }
}
