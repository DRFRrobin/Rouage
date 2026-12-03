# Rouage

Carnet d'entretien de tous vos véhicules (voiture, moto, utilitaire, camion, bus, remorque…),
dans **un seul fichier** `.rouage` qui contient tout : historique d'entretiens, factures PDF,
photos, carte grise scannée, contrôles techniques, pleins, assurances, amendes.

Application de bureau en Rust avec une interface [Slint](https://slint.dev), en français
(anglais prévu). Fonctionne hors ligne ; aucune donnée ne quitte votre ordinateur.

> État : version 0.1, squelette. Voir le plan de développement pour la suite.

## Fonctions prévues

- Plusieurs véhicules, photos, immatriculation, carte grise avec OCR (scan original conservé).
- Entretiens : date, km, garage, type, prix, facture PDF.
- Alertes : contrôle technique, vidange en temps et/ou en distance depuis la dernière, assurance…
- Pleins et consommation, assurance, amendes, pneus, statistiques de dépenses.
- Protection par mot de passe (chiffrement SQLCipher), plus tard.

## Organisation du code

| Dossier | Rôle |
|---|---|
| `app/` | Exécutable `rouage` : interface Slint (`app/ui/`), traductions |
| `crates/rouage-core` | Types métier, calcul des alertes, validation (VIN, immatriculation) |
| `crates/rouage-storage` | Le fichier `.rouage` : SQLite, migrations, pièces jointes |
| `crates/rouage-ocr` | Lecture de la carte grise (moteur OCR interchangeable) |
| `lang/` | Traductions gettext (`lang/en/LC_MESSAGES/rouage.po`) |
| `packaging/` | Fichiers de l'installateur Windows |

## Compiler et lancer

```sh
cargo run -p rouage                     # ouvre ~/mes-vehicules.rouage
cargo run -p rouage -- chemin/vers/fichier.rouage
ROUAGE_LANG=en cargo run -p rouage      # interface en anglais
cargo test --workspace
```

Sous Linux, Slint a besoin de `libfontconfig1-dev` et `libxkbcommon-dev`.

## Releases

Chaque pull request incrémente la version de patch dans `Cargo.toml` (racine) et ajoute sa section
datée dans `CHANGELOG.md` ; `cargo test` le vérifie. Une fois fusionnée dans `main`, la CI construit
l'installateur Windows (Setup.exe, MSI) et la version portable, puis publie la release `v<version>`.

### Mise à jour automatique

Au lancement, Rouage lit `latest.json` sur la dernière release GitHub. Si une version plus récente
existe, un bandeau propose de l'installer ; l'installateur téléchargé est vérifié avec la clé publique
`app/updater.pub` avant d'être lancé. `ROUAGE_NO_UPDATE=1` désactive la vérification.

Le workflow de release signe l'installateur avec la clé privée correspondante, rangée dans deux secrets
du dépôt (Settings → Secrets and variables → Actions) :

| Secret | Contenu |
|---|---|
| `CARGO_PACKAGER_SIGN_PRIVATE_KEY` | contenu du fichier de clé privée (une ligne en base64) |
| `CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD` | son mot de passe |

Sans eux, le workflow de release s'arrête.

Mise en place, une seule fois, sur votre PC :

```sh
cargo install cargo-packager --locked
cargo packager signer generate --path rouage.key   # demande un mot de passe
```

Copiez le contenu de `rouage.key` et le mot de passe dans les deux secrets, et le contenu de
`rouage.key.pub` dans `app/updater.pub` (tant que ce fichier contient `A_REMPLACER…`, l'application
ne cherche pas de mise à jour). Rangez la clé privée dans un gestionnaire de mots de passe ;
elle ne doit jamais être commitée. Ne perdez pas cette clé : sans elle, les versions déjà
installées ne pourront plus accepter de mise à jour. Changer de clé oblige les versions
déjà installées à être mises à jour une fois à la main.
