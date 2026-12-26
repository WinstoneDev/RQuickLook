# Limites connues

## Fonctions

- La recherche ignore la casse et les accents (« œ » ne vaut pas « oe ») et porte sur l’extrait affiché. Coller dans la barre n’est pas possible : le presse-papiers n’est jamais lu.
- La sélection se fait à la souris ou avec Ctrl+A, pas avec Maj + flèches.
- Le texte d’un PDF ne peut pas être sélectionné.
- Une rangée est dessinée et sélectionnable jusqu’à 4096 octets. Ctrl+A copie bien toute la ligne.
- Vidéos : seuls les codecs installés dans Windows sont lus. Sinon, ou sur les éditions N, une vignette ou une fiche s’affiche. Pas de sous-titres, de vitesse ni de réglage fin du volume. Une vidéo s’ouvre en 0,8 s environ, 1,3 s en 4500 × 3000.
- Une image de vidéo est réduite à 3,7 millions de pixels au plus avant l’affichage.
- Les fichiers audio seuls ne sont pas lus.
- GIF : première image seulement. Les profils de couleur ICC sont ignorés.
- Au-delà de 1 Mio, seul le début d’un texte s’affiche.
- La boîte « Ouvrir un fichier » des applications n’est pas prise en charge.
- L’interface existe en français et en anglais. L’outil de diagnostic et `--self-test` restent en français.
- Désinstaller une copie posée avec `--install` laisse un fichier `.old` dans `%TEMP%` : un programme actif ne peut pas s’effacer. L’installateur n’a pas cette limite.

Les limites de sécurité sont dans [SECURITY.md](../SECURITY.md).

## Pas encore vérifié

- Vidéos HEVC, protégées, à pixels non carrés ou en HDR.
- Second écran à 150 % et changement d’échelle entre écrans.
- Lecteur d’écran réel et contraste élevé. Seule la lecture par UI Automation a été contrôlée.
- Vrai fichier OneDrive en ligne uniquement : l’attribut a été simulé.
- Vignettes de documents Office.
- Windows 10.

## Suite prévue

1. Valider le second écran à 150 % (matériel nécessaire).
2. Première ouverture à froid : une seule mesure, 175 ms.
3. Signature de l’exécutable (certificat nécessaire).
