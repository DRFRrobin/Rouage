# Journal des modifications

Format : [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/), numérotation
[SemVer](https://semver.org/lang/fr/).

## [Non publié]

_Chaque pull request incrémente la version de patch dans `Cargo.toml` et ajoute ici sa section datée (`## [x.y.z] - AAAA-MM-JJ`) : elle sert de description à la release. `cargo test` (lancé par la CI) le vérifie._

## [0.1.2] - 2026-12-03

### Corrigé

- La release ne trouvait pas le Setup.exe et le MSI : cargo-packager les écrivait dans `app/dist/` au lieu de `dist/`. Le chemin de sortie est maintenant absolu (release et compilation).

## [0.1.1] - 2026-12-03

Première release publiée.

### Modifié

- La release est publiée même sans clé de signature. Dans ce cas, Rouage signale la nouvelle version au lancement et ouvre la page de téléchargement ; l'installation reste manuelle.
- Dès que les secrets de signature sont ajoutés au dépôt, la release suivante est signée et Rouage installe lui-même ses mises à jour, sans autre changement. La clé publique est intégrée à la compilation (secret `ROUAGE_UPDATER_PUBKEY`) au lieu du fichier `app/updater.pub`.

## [0.1.0] - 2026-12-03

Première version : squelette de Rouage et chaîne de release Windows.

### Ajouté

- Squelette de l'application (Rust, interface Slint) et fichier unique `.rouage`.
- Fichier unique `.rouage` (SQLite) : schéma complet (véhicules, carte grise, entretiens, CT, alertes, pleins, assurance, amendes, pneus, dépenses), pièces jointes intactes et dédupliquées.
- Calcul des alertes en temps et/ou en distance, validation VIN et immatriculation, lecture des rubriques de carte grise.
- Fenêtre en français : liste et ajout de véhicules ; traduction anglaise intégrée (`ROUAGE_LANG=en`).
- Release automatique : Setup.exe, MSI et version portable publiés à chaque changement de version.
- Mise à jour automatique : au lancement, Rouage vérifie la dernière release et propose d'installer la nouvelle version (installateur signé et vérifié).
