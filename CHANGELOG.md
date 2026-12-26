# Journal des versions

Format inspiré de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/). Versions selon [SemVer](https://semver.org/lang/fr/).

## [0.7.0] - 2026-12-26

### Ajouté

- Lecture des sons : MP3, AAC, M4A, FLAC, WAV, et OGG selon les codecs de Windows. La pochette s’affiche s’il y en a une.
- Volume réglable, vitesse de 0,5 à 2 fois, et sous-titres SRT ou VTT placés à côté de la vidéo.
- Animation des GIF. Entrée la suspend. Le réglage « Effets d’animation » de Windows est respecté.
- Sélection et copie du texte des PDF, y compris numérisés, grâce à la reconnaissance de texte de Windows.
- Sélection au clavier dans les textes : Maj + flèches, Origine, Fin et Page, avec Ctrl pour aller par mot ou jusqu’au bout.
- Aperçu dans les boîtes « Ouvrir » et « Enregistrer sous » des applications.

### Corrigé

- Lecteurs d’écran : les boutons, les curseurs et le texte ligne à ligne sont exposés. Seul un bloc unique l’était.
- Contraste élevé : le bouton survolé et les boutons inactifs prennent les couleurs prévues par Windows.
- Démarrage automatique : une désactivation depuis le Gestionnaire des tâches est reconnue, et levée quand on réactive l’option.
- Le menu ouvert au clavier apparaît près de l’icône de la zone de notification.

## [0.6.0] - 2026-12-26

### Ajouté

- Lecture des vidéos dans l’aperçu, avec le son : MP4, MOV, MKV, WebM, AVI et WMV selon les codecs de Windows. Pause d’un clic, barre de lecture, flèches pour avancer ou reculer de cinq secondes, `M` pour couper le son. Ce choix est conservé.
- Mise à jour automatique : une vérification par jour auprès de GitHub, empreinte contrôlée, installation silencieuse quand aucun aperçu n’est ouvert. Se désactive depuis la zone de notification ou avec `updates = auto, notify, off`. La version portable prévient seulement.
- La recherche ignore les accents : « ete » trouve « été ».

### Sécurité

- Les vidéos sont décodées dans l’AppContainer, sans accès aux autres fichiers ni au réseau.
- L’application contacte désormais `github.com` pour ses mises à jour, sauf réglage contraire. Elle n’envoie aucune donnée sur les fichiers ou l’utilisateur.

## [0.5.0] - 2026-12-26

### Ajouté

- Interface en anglais. La langue suit celle de Windows : français, sinon anglais. Elle se change depuis le menu de la zone de notification ou avec `language = auto, fr, en` dans la configuration.

## [0.4.0] - 2026-12-26

### Ajouté

- Recherche dans les textes avec Ctrl+F ou la loupe : résultats encadrés, compteur, F3 et Maj+F3 pour passer de l’un à l’autre. La sélection sert de requête.
- Le bouton Copier signale un presse-papiers occupé par un autre programme.

## [0.3.0] - 2026-12-26

### Ajouté

- Sélection du texte à la souris : glisser, double-clic pour un mot, triple-clic pour une ligne, Maj + clic pour étendre.
- Copie avec Ctrl+C ou le bouton Copier. Sans sélection, tout l’extrait affiché est copié. Ctrl+A sélectionne tout.

### Sécurité

- Images et PDF sont décodés dans un AppContainer sans aucune capacité : un fichier piégé ne peut plus lire les autres fichiers de l’utilisateur ni joindre le réseau. Le conteneur est retiré à la désinstallation.

## [0.2.1] - 2026-12-26

### Corrigé

- Espace ouvre l’aperçu dès l’ouverture d’un dossier, quand Windows met un élément en évidence sans le sélectionner. Il fallait auparavant cliquer sur un fichier ou appuyer deux fois.

## [0.2.0] - 2026-12-26

Première version publique.

### Ajouté

- Aperçu avec Espace depuis l’Explorateur et le bureau, suivi de la sélection, fermeture avec Échap.
- Texte et code colorés, images, PDF, sommaire des archives ZIP, dossiers, vignettes Windows.
- Décodage des images, PDF et vignettes dans un processus isolé.
- Accord demandé avant de télécharger un fichier présent en ligne uniquement.
- Thèmes clair, sombre et contraste élevé. Raccourci, dossiers exclus et cache configurables.
- Programmes d’installation et archives portables pour x64, ARM64 et x86.

### Corrigé

- La démonstration web ne retient plus Espace sur les boutons et les champs.

[0.7.0]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.7.0
[0.6.0]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.6.0
[0.5.0]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.5.0
[0.4.0]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.4.0
[0.3.0]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.3.0
[0.2.1]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.2.1
[0.2.0]: https://github.com/WinstoneDev/RQuickLook/releases/tag/v0.2.0
