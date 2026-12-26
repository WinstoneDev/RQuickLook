# Limites connues

## Fonctions

- La recherche ignore la casse et les accents (« œ » ne vaut pas « oe ») et porte sur l’extrait affiché. Coller dans la barre n’est pas possible : le presse-papiers n’est jamais lu.
- Texte des PDF : il est reconnu sur l’image de la page, moins d’une seconde après son affichage. Une erreur de lecture est possible, l’ordre suit les lignes (deux colonnes peuvent se mêler) et il faut une langue de reconnaissance installée dans Windows. La recherche n’y est pas disponible.
- Une rangée est dessinée et sélectionnable jusqu’à 4096 octets. Ctrl+A copie bien toute la ligne.
- Vidéos : seuls les codecs installés dans Windows sont lus. Sinon, ou sur les éditions N, une vignette ou une fiche s’affiche. Sous-titres : fichier SRT ou VTT du même nom, sans mise en forme ; ceux intégrés à la vidéo ne sont pas lus. Une vidéo s’ouvre en 0,8 s environ, 1,3 s en 4500 × 3000.
- Une image de vidéo est réduite à 3,7 millions de pixels au plus avant l’affichage.
- Les profils de couleur ICC sont ignorés.
- Au-delà de 1 Mio, seul le début d’un texte s’affiche.
- Boîtes « Ouvrir » et « Enregistrer sous » : seules celles de Windows sont reconnues, dans un vrai dossier (pas dans une recherche ni une bibliothèque). Si Windows masque les extensions et que deux fichiers ne diffèrent que par elle, l’aperçu ne sait pas lequel choisir.
- L’interface existe en français et en anglais. L’outil de diagnostic et `--self-test` restent en français.
- Désinstaller une copie posée avec `--install` laisse un fichier `.old` dans `%TEMP%` : un programme actif ne peut pas s’effacer. L’installateur n’a pas cette limite.

Les limites de sécurité sont dans [SECURITY.md](../SECURITY.md).

## Pas encore vérifié

- Vidéos HEVC, protégées, à pixels non carrés ou en HDR.
- Second écran à 150 % et changement d’échelle entre écrans.
- Écoute avec un vrai lecteur d’écran. L’arbre UI Automation et ses commandes ont été contrôlés.
- Boîte « Ouvrir » : la reconnaissance du fichier choisi a été contrôlée, pas l’appui réel sur Espace.
- Démarrage après une vraie ouverture de session.
- Fichiers OGG et pochettes.
- Vrai fichier OneDrive en ligne uniquement : l’attribut a été simulé.
- Vignettes de documents Office.
- Windows 10.

## Suite prévue

1. Valider le second écran à 150 % (matériel nécessaire).
2. Première ouverture à froid : une seule mesure, 175 ms.
3. Signature de l’exécutable (certificat nécessaire).
