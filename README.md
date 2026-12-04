# Rouage

Carnet d'entretien de tous vos véhicules (voiture, moto, utilitaire, camion, bus, remorque…),
dans **un seul fichier** `.rge` qui contient tout : historique d'entretiens, factures PDF,
photos, carte grise scannée, contrôles techniques, pleins, assurances, amendes.

Application de bureau en Rust avec une interface [Slint](https://slint.dev), en français et en
anglais. Fonctionne hors ligne ; aucune donnée ne quitte votre ordinateur.

> État : version 1 (0.1.25). Le guide d'utilisation est dans l'application (menu Aide, F1).

## Fonctions

- Plusieurs véhicules, photos, immatriculation, carte grise avec OCR (scan original conservé).
- Entretiens : date, km, garage, opérations et prix, facture PDF ou photo jointe ; relevés de kilométrage.
- Alertes : contrôle technique, vidange et autres entretiens en temps et/ou en distance, fin
  d'assurance, amendes à payer, pneus usés ou trop vieux ; page « À venir », notifications au
  lancement et, en option, au démarrage de l'ordinateur.
- Pleins et consommation, assurance, amendes, autres frais, pneus.
- Onglet « Récap » par véhicule : dépenses depuis le début, coût par mois et au km, distance par
  an, consommation, courbe du kilométrage, répartition par poste et par année.
- Statistiques de dépenses (par mois, par poste, coût au km, consommation, comparaison avec
  l'année précédente) ; exports CSV et carnet PDF.
- Double-clic sur un fichier `.rge` : il s'ouvre dans Rouage, dans la fenêtre déjà ouverte s'il y
  en a une.
- Copies de sécurité quotidiennes, vérification du fichier, protection par mot de passe
  (chiffrement SQLCipher).
- Thème clair ou sombre, interface en français ou en anglais, animations discrètes (désactivables dans Affichage).

## Organisation du code

| Dossier | Rôle |
|---|---|
| `app/` | Exécutable `rouage` : interface Slint (`app/ui/`), traductions |
| `app/ui/theme.slint` | Charte graphique : couleurs (clair et sombre), polices, rayons, logo |
| `app/ui/widgets.slint` | Composants de base (boutons, champs, listes déroulantes, onglets…) |
| `app/ui/pages/` | Écrans : accueil, véhicule, entretiens, pleins, frais, statistiques, guide, dialogues |
| `crates/rouage-core` | Types métier, calcul des alertes, statistiques, validation (VIN, immatriculation) |
| `crates/rouage-storage` | Le fichier `.rge` : SQLite (SQLCipher), migrations, pièces jointes |
| `crates/rouage-ocr` | Lecture de la carte grise (moteur OCR interchangeable) |
| `lang/` | Traductions gettext (`lang/en/LC_MESSAGES/rouage.po`) |
| `packaging/` | Fichiers de l'installateur Windows |

## Changer de charte graphique

Toutes les couleurs, polices et images du logo sont dans `app/ui/theme.slint` (une variante claire
et une sombre). Les écrans n'utilisent aucune couleur en dur : modifier ce fichier suffit. Les
polices sont embarquées depuis `app/ui/fonts/` (sous-ensembles latins, licence SIL OFL).

## Compiler et lancer

```sh
cargo run -p rouage                     # rouvre le dernier fichier, sinon ~/mes-vehicules.rge
cargo run -p rouage -- chemin/vers/fichier.rge
ROUAGE_LANG=en cargo run -p rouage      # interface en anglais (sinon : menu Affichage → Langue)
cargo run -p rouage -- --echeances      # mode « rappels au démarrage » : notification, sans fenêtre
cargo test --workspace
```

Sous Linux, Slint a besoin de `libfontconfig1-dev` et `libxkbcommon-dev`.

## Releases

Chaque pull request incrémente la version de patch dans `Cargo.toml` (racine) et ajoute sa section
datée dans `CHANGELOG.md` ; `cargo test` le vérifie. Une fois fusionnée dans `main`, la CI construit
l'installateur Windows (Setup.exe, MSI) et la version portable, puis publie la release `v<version>`.

### Mise à jour

Au lancement, Rouage cherche une version plus récente sur les releases GitHub. Deux modes, choisis
par le workflow de release selon les secrets présents (Settings → Secrets and variables → Actions) :

| Mode | Secrets | Ce que fait Rouage |
|---|---|---|
| Non signé (actuel) | aucun | lit `version.json`, affiche un bandeau et ouvre la page de téléchargement |
| Signé | les trois ci-dessous | lit `latest.json`, télécharge l'installateur, vérifie sa signature et l'installe |

| Secret | Contenu |
|---|---|
| `CARGO_PACKAGER_SIGN_PRIVATE_KEY` | contenu du fichier de clé privée |
| `CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD` | son mot de passe |
| `ROUAGE_UPDATER_PUBKEY` | contenu du fichier `.pub` (intégré à l'application à la compilation) |

Créer la clé, une seule fois, sur votre PC :

```sh
cargo install cargo-packager --locked
cargo packager signer generate --path rouage.key   # demande un mot de passe
```

Rangez la clé privée et son mot de passe dans un gestionnaire de mots de passe : sans eux, les versions
installées en mode signé ne pourront plus se mettre à jour seules. Ne la commitez jamais.
`ROUAGE_NO_UPDATE=1` désactive la vérification au lancement.
