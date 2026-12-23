# Journal des modifications

Format : [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/), numérotation
[SemVer](https://semver.org/lang/fr/).

## [Non publié]

_Chaque pull request incrémente la version de patch dans `Cargo.toml` et ajoute ici sa section datée (`## [x.y.z] - AAAA-MM-JJ`) : elle sert de description à la release. `cargo test` (lancé par la CI) le vérifie._

## [0.2.0] - 2026-12-23

Grande version : import depuis d'autres applications, lecture des factures, coût réel, dossier de vente, niveau « Petit parc », et des sauvegardes plus sûres.

### Ajouté

- **Import d'un historique** (Fichier → Importer un historique) : exports de Fuelio, Drivvo et Simply Auto, ou tableau CSV. Un aperçu montre ce qui sera ajouté, les doublons sont laissés de côté et l'import s'annule d'un clic.
- **Lecture des factures** : une facture jointe à un entretien remplit la date, le compteur, le garage, le total et les travaux. Les PDF contenant du texte sont lus aussitôt, les photos et les scans avec le moteur de lecture déjà utilisé pour la carte grise. Tout se passe sur votre ordinateur.
- **Coût total réel** (onglet Récap) : décote, loyers et revente s'ajoutent aux dépenses courantes. Un budget annuel peut être suivi.
- **Dossier de vente en PDF** : fiche, photos, prix demandé, historique et factures jointes.
- **Calendrier des échéances**, exportable vers un agenda (.ics).
- **Travaux à prévoir** avec devis joint, et **documents et garanties** avec rappel avant leur fin.
- **Niveau d'options « Petit parc »** : conducteurs, trajets et frais kilométriques, états des lieux, sinistres, stock de pièces. Le niveau « Particulier » reste celui de départ.
- **Recherche générale** (Ctrl+F) et **tableau de tous les véhicules**.
- **Fenêtre Réglages** qui rassemble les options des menus.
- **« Fait »** sur une échéance : l'entretien s'ouvre prérempli.
- **Carte grise en PDF** : elle s'affiche et peut être lue automatiquement.
- **Contrôle pollution des utilitaires** : Rouage rappelle ce contrôle, à passer un an après chaque contrôle technique. Il se note dans l'onglet Contrôles techniques avec l'option « Contrôle pollution ». Les utilitaires électriques ne sont pas concernés.
- **Second dossier pour les copies de sécurité** (Fichier → Sécurité du fichier) : autre disque, clé USB ou dossier synchronisé. S'il est introuvable, Rouage prévient.
- **Copie à la fermeture** si le fichier a changé, en plus de celle de l'ouverture.
- **Journal d'erreurs** et **Signaler un problème** dans le menu Aide. Le journal reste sur votre ordinateur.

### Modifié

- **Tableau des entretiens triable** par colonne.
- **Facture en haut de la saisie d'un entretien**, puisqu'elle remplit le reste.
- **Copies de sécurité espacées** : les 4 derniers jours, puis une par semaine (3) et une par mois (3), au lieu des 10 derniers jours. Au premier lancement, les copies en trop sont effacées.
- **Copie de sécurité impossible** : un message le dit, au lieu d'un échec silencieux.
- **Rappels au démarrage de l'ordinateur** : ils se règlent maintenant fichier par fichier. Un fichier protégé donne un rappel neutre au lieu d'être ignoré.

### Corrigé

- **Photos de téléphone couchées** : elles s'affichent dans le bon sens. Les miniatures déjà enregistrées sont refaites à la première ouverture.
- **Kilométrage** : un relevé daté dans le futur, ou inférieur à celui de l'achat, est refusé. Il bloquait ensuite les vrais relevés.
- **Fichier abîmé** : Rouage propose de restaurer la dernière copie, au lieu de demander un mot de passe.

### Sécurité

- Les pièces jointes ouvertes puis laissées en clair dans le dossier temporaire par un plantage sont effacées au lancement suivant.

### À savoir

Un fichier ouvert avec cette version ne s'ouvre plus avec une version plus ancienne. Une copie d'avant la conversion est gardée à côté de lui.

## [0.1.33] - 2026-12-22

Première étape de la version 0.2 « Fiabilité » : des chiffres justes et des fichiers mieux protégés.

### Corrigé

- **Entretien sans « Prix total »** : la somme de ses lignes compte maintenant aussi dans le Récap, les Statistiques, le coût au km et le tableau annuel du PDF. Elle y valait 0 €.
- **Statistiques** : la page s'ouvre sur l'année en cours et non plus sur l'année suivante quand un contrat d'assurance s'y termine. La prime des mois à venir ne gonfle plus le total ni la moyenne par mois.
- **Contrôle technique des bus et cars** : tous les 6 mois, au lieu d'un an.
- **Copie du fichier pendant que Rouage est ouvert** (cloud, clé USB) : les dernières saisies sont toujours dans le `.rge`, plus dans un fichier voisin `-wal`. Les fichiers existants sont convertis à l'ouverture.
- **« Enregistrer sous » et « Nouveau fichier »** : le fichier remplacé n'est effacé qu'une fois le nouveau écrit en entier. Il reste intact si le disque est plein.

### Modifié

- **Fichier introuvable ou illisible au lancement** : Rouage dit pourquoi et propose de réessayer, d'ouvrir un autre fichier ou d'en créer un. Il n'ouvre plus un autre fichier sans le dire, et ne s'arrête plus sans fenêtre.
- **Un fichier, une fenêtre** : Rouage refuse d'ouvrir un fichier déjà ouvert dans une autre fenêtre, et prévient s'il semble encore ouvert sur un autre ordinateur. Lancer Rouage une seconde fois ramène la fenêtre existante au premier plan. Un petit fichier caché `.~lock.…` est posé à côté du `.rge` pendant qu'il est ouvert.

### Sécurité

- **Pièces jointes** : seuls les PDF et les images s'ouvrent directement. Pour tout autre type (programme, script…), Rouage propose de l'enregistrer.

## [0.1.32] - 2026-12-09

La mise à jour automatique ne revient plus à l'ancienne version au lancement suivant.

### Corrigé

- **Mise à jour qui « ne tenait pas »** : sur un Rouage installé avec le MSI (dans `C:\Program Files\Rouage`), la mise à jour automatique téléchargeait le Setup.exe, qui installait une seconde copie à part (dans `%LOCALAPPDATA%\Rouage`) sans retirer la première. Rouage redémarrait bien dans la nouvelle version, mais les raccourcis (menu Démarrer, Bureau, barre des tâches) relançaient l'ancienne : il fallait remettre à jour à chaque lancement. Désormais, chaque installation se met à jour avec son propre installateur : MSI par le MSI, Setup.exe par le Setup.exe, toujours sur place.
- **Version portable** (`rouage.exe` lancé seul) : la mise à jour n'installe plus rien à côté ; Rouage signale la nouvelle version et ouvre la page de téléchargement.
- Le lancement au démarrage de l'ordinateur suit l'exécutable réellement utilisé, au lieu de pointer encore vers une ancienne copie.

### Si vous avez déjà deux copies de Rouage

Cette version ne peut pas supprimer elle-même une copie déjà en double. Dans Paramètres → Applications, désinstallez toutes les lignes « Rouage », puis installez `Rouage_0.1.32_x64-setup.exe`. Vos fichiers `.rge` ne sont pas touchés.

## [0.1.31] - 2026-12-07

Nouveau véhicule : un assistant pose une question par écran, comme des diapositives.

### Ajouté

- **Assistant de création d'un véhicule** : au lieu d'un long formulaire, huit écrans courts (type, nom, marque et modèle, immatriculation, énergie, carte grise, achat, récapitulatif), avec un fil d'étapes en haut. Le type et l'énergie se choisissent d'un clic sur de grandes cases ; Entrée passe à la question suivante, « Précédent » revient en arrière et chaque étape déjà vue reste cliquable dans le fil.
- Seul le nom est obligatoire : sur une étape facultative laissée vide, le bouton devient « Passer », et « Aller au résumé » saute directement à la fin. Le récapitulatif montre toutes les réponses, chaque ligne ramène à sa question, puis « Créer le véhicule ».
- Aperçu de la plaque pendant la saisie de l'immatriculation.

### Modifié

- **Échap ou « Annuler » pendant la création** demandent confirmation si quelque chose a déjà été saisi (« Abandonner la saisie ? »), au lieu de tout perdre sans prévenir.
- La fiche d'un véhicule existant garde son formulaire complet sur une page.

## [0.1.30] - 2026-12-07

Clic droit partout : les actions d'une ligne sont à portée de souris.

### Ajouté

- **Menu du clic droit sur un véhicule** (barre latérale) : le véhicule est d'abord sélectionné, puis le menu propose « Ouvrir la fiche », « Nouvel entretien », « Noter le kilométrage », « Exporter le carnet du véhicule (PDF)… », « Archiver » ou « Désarchiver » et « Supprimer le véhicule… », avec les mêmes libellés que le menu Véhicule.
- **Menu du clic droit sur les lignes** des entretiens, contrôles techniques, pleins, amendes, dépenses, pneus, contrats d'assurance, alertes, relevés kilométriques et contacts : « Modifier… », « Ouvrir » la pièce jointe et « Supprimer… ». Une suppression se rattrape avec « Annuler » (Ctrl+Z), comme depuis la fiche. Une action impossible reste visible mais grisée, avec la raison (« aucune facture jointe », « fermez d'abord la fiche ouverte »…).
- **Menu du clic droit sur une photo** : ouvrir, exporter, choisir comme principale, avancer, reculer, retirer.
- **Menu du clic droit dans les champs de saisie** : Couper, Copier, Coller, Tout sélectionner (Couper et Copier grisés sans sélection ou dans un mot de passe). Aussi avec la touche Menu du clavier, ou Maj+F10 sous Windows.

### Modifié

- La confirmation de suppression d'un véhicule nomme l'action sur son bouton : « Supprimer le véhicule » au lieu de « Supprimer ».
- **Désinstallation** : la case « Effacer aussi réglages et sauvegardes (%APPDATA%\Rouage) » apparaît enfin (elle était prévue mais jamais affichée). Décochée par défaut ; vos fichiers de véhicules ne sont jamais effacés.
- L'installateur et les notes de release parlent des fichiers `.rge` (et non plus `.rouage`).

## [0.1.29] - 2026-12-05

Ergonomie, deuxième passe : « Annuler » après une suppression, saisies protégées, fenêtre étroite.

### Ajouté

- **Annuler une suppression** : après avoir supprimé un entretien, un contrôle technique, un plein, une amende, une dépense, des pneus, un contrat, une règle d'alerte, la carte grise, un relevé, une photo, un contact ou un véhicule, la barre d'état propose « Annuler » pendant 15 secondes (aussi Ctrl+Z, ou Fichier → Annuler la suppression). Tout revient : lignes de détail, relevé kilométrique, facture ou procès-verbal joint, photo principale, contact cité par les fiches.
- **Saisie commencée protégée** : fermer une fenêtre de saisie (Échap, croix, Annuler) ou quitter un entretien, un contrôle technique ou une fiche de contact après l'avoir modifié demande « Abandonner la saisie ? » ; « Continuer la saisie » (ou Échap) y revient. Sans modification, la fenêtre se ferme directement.
- Les messages d'erreur de la barre d'état ont une croix pour les effacer.

### Modifié

- **Suppressions sans question** : grâce à « Annuler », supprimer ne demande plus de confirmation (ni second clic « Confirmer la suppression »), sauf pour un véhicule entier.
- **Contour du champ actif en bleu** (et sélection du texte en bleu clair) : le rouge restait réservé aux erreurs et à l'action principale.
- **Barre d'état** : un message de réussite s'efface au bout de 6 secondes ; un message d'erreur reste jusqu'à sa croix, au changement de page ou d'onglet, ou au message suivant.
- **Fenêtre étroite (moins de 1200 px, jusqu'au minimum de 980 px)** : barre latérale resserrée, vignettes de chiffres sans icône (les valeurs ne sont plus coupées), « Noter le kilométrage » réduit à son icône, vignette « Photos » masquée dans l'en-tête, colonnes du carburant et du kilométrage resserrées : plus rien ne déborde ni n'est coupé.
## [0.1.28] - 2026-12-05

Rouage plus léger et plus rapide à ouvrir.

### Modifié

- **Installateur et version portable plus petits** : l'exécutable est compilé pour la taille (environ 40 % de moins), sauf la lecture de carte grise et le décodage des photos, qui gardent toute leur vitesse.
- **Démarrage plus rapide** : l'écran de chargement s'affiche 0,6 seconde au lieu de 1,6 seconde (un clic l'efface toujours tout de suite).

## [0.1.27] - 2026-12-04

Ergonomie : saisie plus rapide au clavier, suppressions protégées, onglets toujours visibles.

### Ajouté

- **Ctrl+S et Ctrl+Entrée enregistrent les fenêtres de saisie** (plein, amende, dépense, pneus, assurance, règle d'alerte), comme les formulaires en pleine page.
- **Onglet suivant / précédent** : Ctrl+Page suivante et Ctrl+Page précédente (menu Véhicule).
- **Récap vide** : boutons « Nouvel entretien », « Nouveau plein » et « Noter le kilométrage » pour commencer.
- Liste des raccourcis : Ctrl+D (À venir), Ctrl+Entrée, Ctrl+Page suivante / précédente.

### Modifié

- **Fenêtres de saisie** : le curseur est placé dans le premier champ utile (le compteur pour un plein, la date déjà remplie), contenu sélectionné ; un clic à côté de la fenêtre ne la ferme plus et ne fait plus perdre la saisie.
- **Suppressions** : dans les fenêtres de saisie, « Supprimer » demande un second clic (« Confirmer la suppression », 4 secondes) ; supprimer un relevé de kilométrage ou retirer une photo demande une confirmation.
- **Onglets du véhicule** : quand la fenêtre est trop étroite pour les afficher tous (dès 1280 px en français), les marges se resserrent puis les icônes disparaissent ; « Papiers » et « Fiche » ne sont plus coupés.
- **Kilométrage** : le champ du compteur reçoit le curseur à l'ouverture de l'onglet (et avec Ctrl+K depuis un autre onglet), puis se vide après chaque relevé noté.
- Les touches affichées (Maj, Entrée, Échap) sont traduites dans l'interface anglaise (Shift, Enter, Esc).

### Corrigé

- Échap ne fermait pas une fenêtre de saisie quand le curseur était dans un champ.
- Les raccourcis (Ctrl+1…9, Ctrl+K, Ctrl+L…) changeaient la page derrière une fenêtre ouverte : ils sont inactifs tant qu'elle est ouverte.

## [0.1.26] - 2026-12-04

Animations de l'interface : courtes, sobres, dans la charte Atelier.

### Ajouté

- **Transitions** : changer de page (véhicule, À venir, carnet d'adresses, statistiques, saisie) ou d'onglet fait apparaître le contenu en fondu (180 ms) ; le soulignement de l'onglet choisi se déploie depuis son centre.
- **Fenêtres de dialogue** : à l'ouverture, le voile se fond et la fenêtre monte de quelques pixels ; à la fermeture, le voile s'efface au lieu de disparaître d'un coup.
- **Boutons, lignes de liste, onglets, champs** : survol et appui en fondu (120 ms) ; une ligne cliquée se marque pendant l'appui.
- **Bandeau de mise à jour** : se déplie depuis le haut de la fenêtre.
- **Messages de la barre d'état** : chaque message (même répété) glisse en place sur une pastille verte, rouge ou bleue qui s'estompe : c'est le retour visuel d'un enregistrement.
- **Graphiques** : la courbe du kilométrage se dessine de gauche à droite, les barres des statistiques et du Récap montent depuis la ligne de base (300 ms).
- **Affichage → Animations** : décocher coupe toutes les animations (réglage enregistré). Si les « Effets d'animation » de Windows sont désactivés (Accessibilité → Effets visuels), Rouage n'en joue aucune.

### Modifié

- Les animations n'utilisent que des fondus et des déplacements : le rendu logiciel (PC sans accélération graphique) reste fluide.

## [0.1.25] - 2026-12-04

Logo, onglet Récap, statistiques enrichies, graphique du kilométrage et ouverture des fichiers par double-clic.

### Ajouté

- **Onglet « Récap »** (premier onglet du véhicule, Ctrl+0) : le tableau de bord de la voiture. Dépenses totales depuis le début, coût moyen par mois et par an, coût au kilomètre et aux 100 km, distance moyenne par an et par mois, dépenses de l'année comparées à la même période de l'année précédente, consommation moyenne et coût du carburant aux 100 km, plus grosse dépense, répartition par poste et par année (avec la distance de chaque année).
- **Graphique de l'évolution du kilométrage** : courbe de tous les relevés du compteur (entretiens, pleins, contrôles techniques, saisies, kilométrage à l'achat), graduations rondes, date et compteur au survol. Dans l'onglet Récap et, pour un véhicule, dans la page Statistiques.
- **Statistiques** : comparaison avec l'année précédente (à la même date pour l'année en cours), consommation moyenne de l'année avec le nombre de pleins et le prix moyen du litre, plus grosse dépense de l'année, dépenses et distance de chaque année (« D'une année sur l'autre »).
- **Double-clic sur un fichier `.rge`** : si Rouage est déjà ouvert, le fichier s'ouvre dans la fenêtre existante, qui passe au premier plan, au lieu d'ouvrir une seconde fenêtre. Un fichier protégé demande son mot de passe comme depuis Ouvrir. Si le fichier double-cliqué est introuvable ou illisible, Rouage s'ouvre sur le dernier fichier et le signale.

### Modifié

- **Logo « Roue dentée »** de la charte partout : icône de `rouage.exe` (Explorateur, barre des tâches, raccourcis, fichiers `.rge`), de la fenêtre, du Setup.exe ; images des pages de l'installateur (NSIS et MSI). L'ancienne icône bleue disparaît. Pour rester lisible sur une barre des tâches sombre, l'icône a le centre de la roue en blanc.
- Raccourcis : Ctrl+0 ouvre le Récap, Ctrl+1 à 9 les autres onglets comme avant.

## [0.1.24] - 2026-12-03

Accessibilité et finitions : version 1.

### Ajouté

- Lecteurs d'écran (Narrateur, NVDA, Orca) : chaque ligne des listes (entretiens, contrôles, pleins, amendes, frais, contrats, pneus, échéances, relevés) est annoncée avec son contenu et s'ouvre par l'action par défaut ; les champs de saisie portent leur intitulé ; les vignettes de chiffres clés se lisent d'un bloc ; les fenêtres de dialogue sont nommées par leur titre ; les choix « Amendes / Autres frais » et « Historique / Pneus » sont des onglets.

### Modifié

- README à jour des fonctions de la version 1.
- Périodicités du contrôle technique revérifiées sur service-public.fr (voiture : 4 ans puis 2 ans ; deux-roues : 5 ans puis 3 ans, avec le calendrier de transition ; contre-visite : 2 mois) : rien à changer.

## [0.1.23] - 2026-12-03

Guide d'utilisation intégré.

### Ajouté

- **Aide → Guide d'utilisation** (F1) : huit rubriques pour prendre Rouage en main (premiers pas, entretiens et factures, alertes et échéances, carte grise, carburant, assurance et frais, statistiques et exports, sauvegarde et sécurité, réglages), en français et en anglais.

### Modifié

- F1 ouvre désormais le guide ; les raccourcis clavier restent dans le menu Aide et dans le guide.

## [0.1.22] - 2026-12-03

Rappels au démarrage de l'ordinateur.

### Ajouté

- **Affichage → Rappels au démarrage de l'ordinateur** : Rouage se lance discrètement à l'ouverture de la session, vérifie les échéances du dernier fichier ouvert et les signale par une notification du système, sans ouvrir de fenêtre. Rien ne s'affiche s'il n'y a pas d'échéance dépassée ou proche.
- Windows : entrée « Rouage » des programmes au démarrage de l'utilisateur (registre `HKCU\…\Run`) ; Linux : `~/.config/autostart/rouage.desktop` ; macOS : agent de lancement dans `~/Library/LaunchAgents`.
- Un fichier protégé par mot de passe n'est pas lu au démarrage (le mot de passe n'est pas connu).

## [0.1.21] - 2026-12-03

Mot de passe du fichier.

### Ajouté

- **Fichier → Sécurité du fichier → Protéger par mot de passe…** : tout le fichier est chiffré (SQLCipher, AES-256), photos, factures et cartes grises comprises. Le mot de passe est demandé à chaque ouverture, au lancement comme depuis Ouvrir, les fichiers récents ou un glisser-déposer.
- **Changer le mot de passe…** et **Retirer le mot de passe…**, après saisie du mot de passe actuel.
- Le fichier est réécrit à côté, vérifié, puis mis à la place de l'original : un échec laisse l'original intact, et aucune copie en clair ne reste sur le disque. Les copies de sécurité d'un fichier protégé sont chiffrées elles aussi.
- 8 caractères au moins, saisi deux fois ; la boîte de dialogue prévient qu'un mot de passe oublié ne se récupère pas et demande de confirmer qu'il est noté.

## [0.1.20] - 2026-12-03

Interface en anglais.

### Ajouté

- **Affichage → Langue** : Français ou English. Le changement est immédiat, sans redémarrer, et retenu pour les lancements suivants. Les menus, les listes, les échéances, les notifications et les exports suivent la langue choisie.
- En anglais, les nombres et les montants s'écrivent à l'anglaise (« €1,234.50 », « 98,010 km », « 5.4 l/100 km ») et la saisie accepte le point décimal et la virgule des milliers. Les dates restent au format jour/mois/année.

## [0.1.19] - 2026-12-03

Exports CSV et PDF.

### Ajouté

- **Fichier → Exporter le journal (CSV)** : tous les événements de tous les véhicules (entretiens, contrôles, pleins, contrats d'assurance, amendes, autres frais) dans un tableau, une ligne par événement : véhicule, date, type, kilométrage, libellé, détail et montant. Séparateur « ; » et encodage reconnus par Excel et LibreOffice.
- **Fichier → Exporter le carnet du véhicule (PDF)** : un carnet A4 à imprimer ou à remettre à l'acheteur, avec l'identité du véhicule, l'historique des entretiens et des contrôles techniques, les pneus et les dépenses par année (avec le coût au km). Polices embarquées, en-têtes de tableau répétés d'une page à l'autre, pages numérotées.

## [0.1.18] - 2026-12-03

Statistiques.

### Ajouté

- Section **Statistiques** dans la barre latérale (et menu Affichage, Ctrl+T), pour un véhicule ou pour tous, année par année :
  - total de l'année et moyenne mensuelle, distance parcourue d'après les relevés du compteur, coût au kilomètre et aux 100 km ;
  - histogramme des dépenses par mois, montant au survol ; la prime d'assurance est répartie au prorata des jours couverts ;
  - répartition par poste (entretien, contrôle technique, carburant, assurance, amendes, autres frais) avec la part de chacun ;
  - comparaison des véhicules quand tous sont affichés.

## [0.1.17] - 2026-12-03

Pneus.

### Ajouté

- Vue **Pneus** dans l'onglet Entretiens (à côté de l'historique) : chaque jeu avec dimension, saison (été, hiver, 4 saisons), marque, modèle, code DOT, date et compteur de montage et de démontage, prix, profondeur mesurée et notes. Les jeux montés passent en premier, avec la distance parcourue et l'âge lu dans le code DOT.
- Un nouveau jeu monté démonte automatiquement celui qui l'était, au même jour et au même compteur (changement été / hiver).
- Alerte **Pneus** dans À venir et la notification pour le jeu monté : sous 3 mm de profondeur (bientôt), à 1,6 mm, le minimum légal (dépassé), à partir de 6 ans (contrôle conseillé) et de 10 ans (remplacement) ; un clic ouvre la vue Pneus.

## [0.1.16] - 2026-12-03

Amendes et autres frais.

### Ajouté

- Onglet **Frais** (Ctrl+4 ; les onglets suivants passent à Ctrl+5 … 9), en deux vues :
  - **Amendes** : date, lieu, motif, montant, points retirés, conducteur, statut (à payer, payée, contestée) et avis de contravention joint. La date limite avant majoration est proposée à la date de l'infraction + 45 jours et suit la date tant qu'elle n'a pas été corrigée à la main. En tête : montant à payer, total des amendes et points retirés.
  - **Autres frais** : péages, stationnement, lavage, taxes, accessoires ou autre, avec montant, détail et justificatif joint ; total de l'année et total général.
- Alerte **Amende à payer** dans À venir et dans la notification, 10 jours avant la date limite ; un clic ouvre la vue Amendes.

## [0.1.15] - 2026-12-03

Assurance.

### Ajouté

- L'onglet Carte grise devient **Papiers**, avec deux vues : Carte grise et **Assurance** (aussi dans le menu Véhicule → Assurance). Chaque contrat garde l'assureur (repris du carnet d'adresses), le numéro, la formule, les dates, la prime, la franchise et l'attestation jointe ; il est marqué à venir, en cours ou terminé.
- Un nouveau contrat prend la suite du dernier : même assureur et même formule, début le lendemain de la fin du précédent, pour un an.
- Alerte **Fin de l'assurance** dans À venir et dans la notification, 30 jours avant la fin du dernier contrat ; un clic ouvre la vue Assurance.

## [0.1.14] - 2026-12-03

Pleins et consommation.

### Ajouté

- Onglet **Carburant** (Ctrl+3 ; Alertes, Kilométrage, Photos, Carte grise et Fiche passent à Ctrl+4 … 8) : chaque plein ou recharge avec date, compteur, quantité en litres ou kWh, montant, station et plein complet ou partiel. Saisie rapide par le menu Véhicule → Nouveau plein (Ctrl+L), avec le dernier relevé en rappel et la station du dernier plein proposée.
- Consommation calculée d'un plein complet au suivant (les pleins partiels entre les deux sont additionnés), affichée à chaque plein et en moyenne ; coût aux 100 km, prix au litre (ou au kWh), dépenses totales. Litres et kWh sont calculés séparément pour les hybrides rechargeables.
- Chaque plein ajoute un relevé au compteur (refusé s'il le fait reculer), qui alimente les alertes au kilométrage.

## [0.1.13] - 2026-12-03

Lecture automatique de la carte grise.

### Ajouté

- Bouton **Lire le scan** dans l'onglet Carte grise : les rubriques sont reconnues sur la photo ou le scan (image) et remplies, sans être enregistrées ; celles qui sont douteuses portent la mention « à vérifier » ou s'affichent en rouge, à contrôler face au scan avant d'enregistrer. Une rubrique déjà saisie à la main n'est jamais remplacée.
- La lecture se fait sur l'ordinateur, hors ligne, avec le moteur [ocrs](https://github.com/robertknight/ocrs) (Rust, licence MIT/Apache). Ses deux modèles (12 Mo) sont téléchargés une seule fois, après accord, et vérifiés par empreinte SHA-256 ; le scan n'est envoyé nulle part.
- Préparation de l'image : orientation EXIF des photos de téléphone, taille ramenée entre 1 100 et 2 200 pixels, contraste étiré ; une image couchée ou à l'envers est retournée automatiquement.
- Analyse du texte : plusieurs rubriques par ligne, code seul suivi de sa valeur à la ligne, codes abîmés (« 0.1 », « X1 », « 3 » pour B…), confusions O/0, I/1, S/5 corrigées selon le format attendu (immatriculation, VIN, dates, nombres), genre J.1 et énergie P.3 contrôlés.

### Mesures

Outil `cargo run --release -p rouage-ocr --example bench`, sur 30 cartes de test générées (spécimens sans valeur, 15 rubriques chacune) :

| Jeu | Rubriques exactes | Erreurs signalées « à vérifier » | Temps par carte |
| --- | --- | --- | --- |
| 15 cartes nettes | 188 / 225 (83,6 %) | 22 sur 31 | 0,45 s |
| 15 cartes abîmées (flou, bruit, rotation, JPEG) | 160 / 225 (71,1 %) | 24 sur 35 | 0,56 s |

Moteur retenu : ocrs, intégrable au programme sans installation séparée. Tesseract demanderait d'installer un programme et ses données de langue à côté de Rouage sous Windows ; la comparaison chiffrée avec lui n'a pas pu être faite (paquet indisponible dans l'environnement de test), l'outil de mesure la prévoit (`--tesseract`). Ces chiffres viennent de cartes synthétiques : ils seront à confirmer sur de vraies photos.

## [0.1.12] - 2026-12-03

Carte grise.

### Ajouté

- Onglet **Carte grise** (Ctrl+6 ; la fiche passe à Ctrl+7) : les 35 rubriques du certificat d'immatriculation (A à Z), regroupées par thème, à côté du scan d'origine. Le scan (photo ou PDF) est joint par bouton ou par glisser-déposer sur l'onglet, conservé intact dans le fichier, et s'affiche avec un zoom jusqu'à 400 % pour vérifier chaque rubrique.
- Contrôle des formats : immatriculation (SIV ou ancienne FNI), VIN, dates et nombres ; les rubriques au format inattendu sont signalées en rouge.
- **Reporter sur la fiche** : immatriculation, marque, modèle, VIN, 1re immatriculation, énergie (P.3) et type de véhicule (J.1) sont recopiés dans la fiche du véhicule.
- Sans contrôle technique saisi, la date X.1 de la carte grise sert d'échéance du prochain contrôle.

## [0.1.11] - 2026-12-03

Notifications.

### Ajouté

- Notification système à l'ouverture d'un fichier : un résumé des échéances dépassées et proches (quatre au plus, puis « … et N autre(s) »).
- Bouton **Plus tard** sur chaque échéance de la page À venir : elle passe en sourdine pendant 7 jours (ni pastille, ni compteur, ni notification), avec la date du rappel ; **Réactiver** annule. Les sourdines expirées sont effacées à l'ouverture.
- Menu Affichage → **Notifications au lancement** pour les couper (réglage conservé entre les sessions).

## [0.1.10] - 2026-12-03

Tableau de bord « À venir ».

### Ajouté

- Page **À venir** (barre latérale, menu Affichage ou Ctrl+D), affichée à l'ouverture d'un fichier qui contient des véhicules : échéances dépassées, proches puis à jour de tous les véhicules actifs, les plus urgentes d'abord, avec leur nombre. Un clic ouvre le véhicule sur l'onglet Alertes ou Contrôles techniques.
- Pastille rouge (dépassé) ou orange (bientôt) à côté de chaque véhicule de la barre latérale, et compteur des échéances urgentes à côté de « À venir ».

## [0.1.9] - 2026-12-03

Règles d'alerte.

### Ajouté

- Onglet **Alertes** (Ctrl+3) : le contrôle technique et des règles d'entretien par véhicule, en temps et/ou en kilométrage (la première limite atteinte compte), avec préavis en jours et en km, et état « à jour », « bientôt », « dépassé » ou « à renseigner ».
- Règles conseillées en un clic : vidange (1 an ou 15 000 km), courroie de distribution (6 ans ou 120 000 km), liquide de frein (2 ans), pneus (6 ans ou 40 000 km), filtres à air et d'habitacle, liquide de refroidissement, bougies. Chaque valeur reste modifiable selon le carnet du constructeur.
- Chaque règle suit le dernier entretien comportant une ligne de sa catégorie (à défaut, l'achat du véhicule) ; la date d'échéance tient compte du rythme de roulage des 90 derniers jours.

### Modifié

- Raccourcis des onglets : Ctrl+1 à Ctrl+6.

## [0.1.8] - 2026-12-03

Contrôles techniques (jalon 2).

### Ajouté

- Onglet **Contrôles techniques** (Ctrl+2) : historique et saisie de chaque contrôle (date, compteur, centre choisi dans le carnet d'adresses, résultat favorable / contre-visite / défaillance critique, défaillances, prix, procès-verbal joint ou déposé sur la fenêtre). Le compteur du contrôle s'ajoute aux relevés kilométriques.
- Prochaine échéance du contrôle technique, mise en évidence en orange à moins de 60 jours et en rouge une fois dépassée : date inscrite sur le procès-verbal, sinon calculée selon les règles de service-public.gouv.fr (voiture et utilitaire : 4 ans puis tous les 2 ans ; moto : 5 ans puis tous les 3 ans, avec le calendrier de transition des motos immatriculées avant 2022 ; camion et bus : chaque année ; contre-visite : 2 mois).
- Fiche du véhicule : date de 1re mise en circulation (rubrique B de la carte grise), base du premier contrôle.

### Modifié

- Les raccourcis des onglets deviennent Ctrl+1 à Ctrl+5.

## [0.1.7] - 2026-12-03

Sécurité du fichier (fin du jalon 1).

### Ajouté

- Copie de sécurité automatique : chaque jour, à l'ouverture, Rouage copie le fichier dans son dossier de réglages (`sauvegardes/`) et garde les 10 dernières copies. Menu Fichier → Sécurité du fichier → Copies de sécurité… ouvre ce dossier.
- Vérification d'intégrité à chaque ouverture (structure SQLite et liens entre tables). Si le fichier semble endommagé, une fenêtre le signale et propose de restaurer la dernière copie, recopiée à côté du fichier sous un nouveau nom (le fichier abîmé n'est pas modifié). Vérification possible à tout moment depuis le menu.
- Compactage du fichier (menu Fichier → Sécurité du fichier) : récupère la place laissée par les photos et pièces jointes supprimées.

## [0.1.6] - 2026-12-03

Glisser-déposer.

### Ajouté

- Glisser-déposer de fichiers depuis l'explorateur sur la fenêtre : les images vont dans les photos du véhicule affiché, un PDF ouvre un nouvel entretien avec ce PDF pour facture, et pendant la saisie d'un entretien le fichier devient sa facture. Déposer un fichier `.rge` l'ouvre. Un voile indique ce que le dépôt va faire.

## [0.1.5] - 2026-12-03

Nouvelle interface et carnet d'adresses.

### Ajouté

- Carnet d'adresses (barre latérale, menu Affichage ou Ctrl+G) : garages, centres de contrôle technique, assureurs et autres contacts, avec téléphone, e-mail, adresse et notes ; recherche sans tenir compte des accents, filtre par catégorie, nombre de fiches qui citent chaque contact. Supprimer un contact conserve les entretiens qui le citaient.
- Saisie d'un entretien : le garage se choisit dans le carnet d'adresses (flèche du champ) ou se tape librement ; un nouveau nom est ajouté au carnet.

- Nouvelle interface aux couleurs de la charte « Atelier » (graphite, rouille, polices Archivo et Inter embarquées) : barre latérale des véhicules avec recherche, page véhicule avec chiffres clés (kilométrage, dernier entretien, dépenses, photos) et onglets, tableaux d'entretiens et de relevés, galerie de photos en grille, formulaires en sections, états vides explicites et confirmations dans des fenêtres dédiées.
- Barre de menus : **Fichier** (nouveau, ouvrir, fichiers récents, enregistrer, enregistrer sous, afficher dans le dossier, quitter), **Véhicule**, **Affichage** et **Aide** (raccourcis clavier, à propos).
- Raccourcis clavier : Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Maj+S, Ctrl+Q, Ctrl+Maj+N (véhicule), Ctrl+E (entretien), Ctrl+K (kilométrage), Ctrl+1 à 4 (onglets), Ctrl+F (recherche), F1 (aide), Échap (annuler).
- Thème sombre, au choix ou selon le système (menu Affichage → Thème), mémorisé avec les fichiers récents.
- Page d'accueil avec les actions principales et les fichiers récents ; Rouage rouvre le dernier fichier utilisé.

### Modifié

- Les fichiers Rouage portent l'extension `.rge`, associée à Rouage par l'installateur Windows. Les fichiers `.rouage` existants s'ouvrent toujours, et `mes-vehicules.rouage` reste le fichier par défaut s'il existe.

## [0.1.4] - 2026-12-03

Écran de chargement.

### Ajouté

- Écran de chargement au démarrage : le logo Rouage tourne, engrené avec une petite roue dentée, puis s'efface en fondu (un clic le passe).

## [0.1.3] - 2026-12-03

Gestion des véhicules et carnet d'entretien (jalon 1).

### Ajouté

- Fiche véhicule complète : type, nom, marque, modèle, immatriculation, VIN, énergie, unité km/miles, achat (date, prix, compteur), avec contrôle en direct de l'immatriculation et du VIN ; archivage et suppression avec confirmation.
- Photos : galerie par véhicule (légendes, ordre, photo principale affichée dans la liste), miniatures enregistrées dans le fichier, ouverture de l'original avec l'application par défaut et export.
- Entretiens : historique chronologique (date, km, garage, type, prix, notes), lignes de détail par catégorie (vidange, filtres, freins…), facture PDF ou photo jointe, recherche.
- Kilométrage : relevés automatiques depuis les entretiens, saisie rapide du km actuel ; un relevé qui ferait reculer le compteur est refusé.
- Copie de sécurité automatique (`<nom>.avant-schema-N.rouage`) avant toute migration d'un fichier existant.

### Corrigé

- L'interface anglaise (`ROUAGE_LANG=en`) s'affiche réellement en anglais ; un test vérifie que chaque libellé a sa traduction.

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
