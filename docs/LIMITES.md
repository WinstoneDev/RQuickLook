# Limites connues

## Fonctions

- Le texte ne peut être ni sélectionné, ni copié, ni recherché.
- GIF : première image seulement. Les profils de couleur ICC sont ignorés.
- Au-delà de 1 Mio, seul le début d’un texte s’affiche.
- La boîte « Ouvrir un fichier » des applications n’est pas prise en charge.
- L’interface existe en français uniquement.
- Désinstaller une copie posée avec `--install` laisse un fichier `.old` dans `%TEMP%` : un programme actif ne peut pas s’effacer. L’installateur n’a pas cette limite.

Les limites de sécurité sont dans [SECURITY.md](../SECURITY.md).

## Pas encore vérifié

- Second écran à 150 % et changement d’échelle entre écrans.
- Lecteur d’écran réel et contraste élevé. Seule la lecture par UI Automation a été contrôlée.
- Vrai fichier OneDrive en ligne uniquement : l’attribut a été simulé.
- Vignettes de documents Office.
- Windows 10.

## Suite prévue

1. Valider le second écran à 150 %.
2. Sélection et copie du texte.
3. AppContainer pour le processus isolé, première ouverture à froid, signature de l’exécutable.
