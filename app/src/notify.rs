//! Notifications du système (centre de notifications Windows, notifications du bureau ailleurs).

/// Affiche une notification en arrière-plan ; une erreur (service absent…) est ignorée.
pub fn show(title: String, body: String) {
    std::thread::spawn(move || show_blocking(&title, &body));
}

/// Affiche une notification et attend qu'elle soit transmise au système.
pub fn show_blocking(title: &str, body: &str) {
    if let Err(e) = notify_rust::Notification::new()
        .appname("Rouage")
        .summary(title)
        .body(body)
        .show()
    {
        crate::journal::note(&format!("notification impossible : {e}"));
    }
}
