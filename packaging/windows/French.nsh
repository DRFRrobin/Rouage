; Textes français de l'installateur NSIS de Rouage, repris de cargo-packager 0.11.8
; (src/package/nsis/languages/French.nsh) et adaptés comme dans Pointo : choix « Réinstaller ou
; réparer » quand la même version est installée, « Mettre à jour » quand une version plus ancienne
; l'est, et rappel que les fichiers de véhicules (.rge, ou .rouage pour les anciens) sont conservés.
; Attention : la clé « choowHowToInstall » est bien écrite ainsi dans le gabarit de cargo-packager.
LangString addOrReinstall ${LANG_FRENCH} "Réinstaller ou réparer ${PRODUCTNAME} ${VERSION} (vos fichiers .rge ne sont pas touchés)"
LangString alreadyInstalled ${LANG_FRENCH} "Déjà installé."
LangString alreadyInstalledLong ${LANG_FRENCH} "${PRODUCTNAME} ${VERSION} est déjà installé. Choisissez « Réinstaller ou réparer » pour remettre le programme en état, ou « Désinstaller ». Vos fichiers de véhicules (.rge) sont toujours conservés. Cliquez sur Suivant pour continuer."
LangString appRunning ${LANG_FRENCH} "${PRODUCTNAME} est en cours d'exécution. Veuillez fermer l'application avant de réessayer."
LangString appRunningOkKill ${LANG_FRENCH} "${PRODUCTNAME} est en cours d'exécution.$\nCliquez sur OK pour fermer l'application."
LangString chooseMaintenanceOption ${LANG_FRENCH} "Veuillez choisir l'option de maintenance à effectuer."
LangString choowHowToInstall ${LANG_FRENCH} "Veuillez choisir l'emplacement d'installation de ${PRODUCTNAME}."
LangString createDesktop ${LANG_FRENCH} "Créer un raccourci sur le bureau."
LangString dontUninstall ${LANG_FRENCH} "Installer par-dessus sans retirer l'ancienne version"
LangString dontUninstallDowngrade ${LANG_FRENCH} "Ne pas désinstaller (revenir à une ancienne version sans désinstallation est désactivé pour cet installateur)"
LangString failedToKillApp ${LANG_FRENCH} "La fermeture de ${PRODUCTNAME} a échoué. Veuillez fermer l'application et réessayer."
LangString newerVersionInstalled ${LANG_FRENCH} "Une version plus récente de ${PRODUCTNAME} est déjà installée. Il n'est pas recommandé d'installer une ancienne version. Pour le faire quand même, désinstallez d'abord la version actuelle. Choisissez l'opération à effectuer, puis cliquez sur Suivant pour continuer."
LangString older ${LANG_FRENCH} "ancienne"
LangString olderOrUnknownVersionInstalled ${LANG_FRENCH} "La version $R4 de ${PRODUCTNAME} est installée. Choisissez « Mettre à jour » pour la remplacer par la version ${VERSION} (recommandé). Vos fichiers de véhicules (.rge) sont toujours conservés. Cliquez sur Suivant pour continuer."
LangString silentDowngrades ${LANG_FRENCH} "Revenir à une version antérieure est désactivé pour cet installateur. Impossible de continuer avec l'installation silencieuse, veuillez utiliser l'interface graphique à la place.$\n"
LangString unableToUninstall ${LANG_FRENCH} "Impossible de désinstaller le programme !"
LangString uninstallApp ${LANG_FRENCH} "Désinstaller ${PRODUCTNAME}"
LangString uninstallBeforeInstalling ${LANG_FRENCH} "Mettre à jour : retirer l'ancienne version puis installer la ${VERSION} (recommandé)"
LangString unknown ${LANG_FRENCH} "inconnue"
; Case de la désinstallation (décochée par défaut), sur une seule ligne d'environ 60 caractères. Elle efface
; exactement le dossier `appdataPaths` de app/Cargo.toml : réglages, fichiers récents, copies de
; sécurité (sauvegardes\) et modèles de lecture de carte grise (ocr\). Les fichiers .rge restent où ils sont.
LangString deleteAppData ${LANG_FRENCH} "Effacer aussi réglages et sauvegardes (%APPDATA%\Rouage)"
