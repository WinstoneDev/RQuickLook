# Recette de RQuickLook

## Référence CLI

Entrée README.md. Résultat attendu dans fixtures/expected.txt sur une extraction propre. Sans arguments, attendre le code 2. Pour la démo, vérifier les libellés, la navigation au clavier, le zoom 200 %, les valeurs vides et la réinitialisation après rechargement.

## Scénarios cibles à automatiser

- [ ] Sélection — Une réponse A après B est ignorée. Espace dans un champ texte reste natif.
- [ ] Fenêtre — Tester bureau, onglets de l’Explorateur, double écran 150 %, disparition de la cible.
- [ ] Rendu — Une image démesurée passe en fiche informative. Aucune macro ni ressource distante.
- [ ] Documents — PDF corrompu et archive récursive ne ferment pas l’hôte.
- [ ] Distribution — Désinstallation sans raccourci résiduel. Mesurer p95 sous 150 ms à chaud pour 64 Kio locaux.

## Mesures

Compiler en release. Noter OS, CPU, mémoire et taille du jeu de données. Séparer démarrage à froid et 30 répétitions à chaud. Rapporter médiane, p95, mémoire maximale et erreurs.
