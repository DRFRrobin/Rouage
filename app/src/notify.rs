//! Notifications du système (centre de notifications Windows, notifications du bureau ailleurs).

/// Affiche une notification en arrière-plan ; une erreur (service absent…) est ignorée.
pub fn show(title: String, body: String) {
    std::thread::spawn(move || {
        if let Err(e) = notify_rust::Notification::new()
            .appname("Rouage")
            .summary(&title)
            .body(&body)
            .show()
        {
            eprintln!("notification impossible : {e}");
        }
    });
}
