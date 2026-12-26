<div align="center">

# RQuickLook

**Appuyez sur Espace dans l’Explorateur Windows : l’aperçu du fichier s’affiche aussitôt.**

[![Vérifications](https://github.com/WinstoneDev/RQuickLook/actions/workflows/check.yml/badge.svg)](https://github.com/WinstoneDev/RQuickLook/actions/workflows/check.yml)
[![Version](https://img.shields.io/github/v/release/WinstoneDev/RQuickLook)](https://github.com/WinstoneDev/RQuickLook/releases/latest)
[![Licence MIT](https://img.shields.io/badge/licence-MIT-0a766d)](LICENSE)

[Télécharger](https://github.com/WinstoneDev/RQuickLook/releases/latest) · [English](README.en.md) · [Signaler un problème](https://github.com/WinstoneDev/RQuickLook/issues)

![Une image et un fichier de code affichés par RQuickLook](docs/images/apercu.png)

</div>

## Pourquoi

- **Rapide** : un texte de 64 Kio s’affiche en 54 ms au 95e centile sur la machine de développement.
- **Discret** : environ 2 Mio de mémoire au repos. Pas de navigateur embarqué, pas de compte, aucune donnée envoyée.
- **Prudent** : images, PDF, sons et vidéos sont décodés dans un processus isolé, sans accès à vos autres fichiers ni au réseau. HTML et SVG s’affichent comme du code.
- **Respectueux du clavier** : l’Explorateur garde le focus. Espace reste un espace pendant un renommage ou une recherche.

Les conditions de mesure sont dans [docs/MESURES.md](docs/MESURES.md).

## Installer

Choisir le fichier adapté dans la [dernière version](https://github.com/WinstoneDev/RQuickLook/releases/latest) :

| Ordinateur | Installateur | Sans installation |
| --- | --- | --- |
| La plupart des PC (Intel, AMD) | `RQuickLook-…-setup-x64.exe` | `RQuickLook-…-portable-x64.zip` |
| PC ARM (Snapdragon) | `RQuickLook-…-setup-arm64.exe` | `RQuickLook-…-portable-arm64.zip` |
| Windows 10 en 32 bits | `RQuickLook-…-setup-x86.exe` | `RQuickLook-…-portable-x86.zip` |

L’assistant propose le dossier, les raccourcis et le démarrage avec Windows. Aucun droit d’administrateur n’est demandé. La désinstallation se fait dans Paramètres > Applications.

L’application se met ensuite à jour seule : une vérification par jour auprès de GitHub, désactivable depuis la zone de notification. La version portable prévient seulement.

![Assistant d’installation](docs/images/installation.png)

> L’exécutable n’est pas signé. Windows SmartScreen peut afficher un avertissement au premier lancement. Chaque version fournit `SHA256SUMS.txt` et une attestation de provenance pour vérifier le téléchargement, voir [SECURITY.md](SECURITY.md).

Développé et essayé sur Windows 11. Windows 10 (1809 ou plus) est accepté par l’installateur mais n’a pas été testé.

## Utiliser

| Touche | Effet |
| --- | --- |
| Espace | Ouvrir ou fermer l’aperçu, dans l’Explorateur, sur le bureau et dans les boîtes « Ouvrir » et « Enregistrer sous » |
| Flèches | Changer de fichier dans l’Explorateur, l’aperçu suit |
| Échap | Fermer et rendre le focus |

Après un clic dans l’aperçu ou Alt+Tab : flèches et Page pour défiler ou changer de page, `+` `-` `0` pour le zoom, `R` pivoter, `W` retour à la ligne, `T` thème, Tab pour parcourir les boutons.

- **Texte** : sélectionner à la souris, avec Maj + flèches ou Ctrl+A, puis copier avec Ctrl+C. Ctrl+F cherche, F3 passe au résultat suivant.
- **PDF** : glisser sur les mots pour les sélectionner, Ctrl+C pour copier.
- **Vidéo et son** : clic ou Entrée pour la pause, flèches gauche et droite pour se déplacer de cinq secondes, haut et bas ou molette pour le volume, `M` pour couper le son, `<` `>` pour la vitesse, `S` pour les sous-titres.

L’icône de la zone de notification permet de mettre en pause, de suivre le thème de Windows, d’activer le démarrage et les mises à jour automatiques, et d’ouvrir la configuration : raccourci, langue, son, dossiers exclus, taille du cache.

## Formats

| | |
| --- | --- |
| ![PDF](docs/images/pdf.png) | ![Archive](docs/images/archive.png) |

- **Texte et code** : UTF-8, UTF-16 et Windows-1252, coloration légère d’une quinzaine de langages. Extrait limité à 1 Mio.
- **Images** : PNG, JPEG, GIF animés, BMP, WebP, TIFF, icônes, et HEIF si le codec Windows est installé.
- **PDF** : page par page, avec zoom, rotation et copie du texte.
- **Archives ZIP et dossiers** : sommaire, sans rien extraire.
- **Vidéos** : lecture avec le son, selon les codecs de Windows (MP4, MOV, MKV, WebM, AVI, WMV).
- **Sons** : MP3, AAC, M4A, FLAC, WAV, et OGG selon les codecs de Windows, avec la pochette.
- **Sous-titres** : fichier SRT ou VTT du même nom, à côté de la vidéo.
- **Documents Office** : vignette de Windows, sinon une fiche informative.

Le type vient du contenu, jamais de l’extension. Un fichier présent en ligne uniquement n’est téléchargé qu’après accord.

Pas encore possible : chercher dans un PDF, lire les sous-titres intégrés à une vidéo. Voir [docs/LIMITES.md](docs/LIMITES.md).

## Compiler

Avec Rust 1.88 ou plus et les outils C++ de Visual Studio :

~~~sh
cargo build --release --locked
target/release/rquicklook-host --preview README.md
target/release/rquicklook-host
~~~

Créer les installateurs demande [Inno Setup 6](https://jrsoftware.org/isinfo.php) :

~~~powershell
./scripts/package.ps1 -Arch x64
~~~

Un outil de diagnostic en ligne de commande et une démonstration web hors ligne (`demo/index.html`) accompagnent l’application :

~~~sh
cargo run --locked -- README.md
~~~

## Participer

[CONTRIBUTING.md](CONTRIBUTING.md) explique comment proposer une modification. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) décrit le code, [docs/DECISIONS.md](docs/DECISIONS.md) les choix, [CHANGELOG.md](CHANGELOG.md) les versions.

Distribué sous [licence MIT](LICENSE).
