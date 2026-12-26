# RQuickLook · Feuille de route

Explorateur Windows 11 → sélection unique → Espace → aperçu centré sur le bon écran. Les flèches suivent la sélection et Échap restitue le focus. Ne jamais interrompre le renommage.

## P1 · Sélection

Créer SelectionSource avec fenêtre active, mode édition et chemin. Écrire un faux fournisseur et un réducteur fermé / chargement / visible.

**Validation** — Une réponse A après B est ignorée. Espace dans un champ texte reste natif.

- [ ] Métier et cas d’erreur testés
- [ ] Parcours intégré et accessible au clavier
- [ ] Documentation et limites mises à jour

## P2 · Fenêtre

Implémenter un hôte Windows et un adaptateur Shell COM sur thread dédié. Observer la sélection sans lire le presse-papiers.

**Validation** — Tester bureau, onglets de l’Explorateur, double écran 150 %, disparition de la cible.

- [ ] Métier et cas d’erreur testés
- [ ] Parcours intégré et accessible au clavier
- [ ] Documentation et limites mises à jour

## P3 · Rendu

Créer PreviewProvider avec probe, budget et cancel. Séparer décodage bitmap, texte UTF-8/16 et métadonnées.

**Validation** — Une image démesurée passe en fiche informative. Aucune macro ni ressource distante.

- [ ] Métier et cas d’erreur testés
- [ ] Parcours intégré et accessible au clavier
- [ ] Documentation et limites mises à jour

## P4 · Documents

Isoler PDF et miniatures dans un processus limité. Ajouter zoom, page, rotation, thème et surlignage du code.

**Validation** — PDF corrompu et archive récursive ne ferment pas l’hôte.

- [ ] Métier et cas d’erreur testés
- [ ] Parcours intégré et accessible au clavier
- [ ] Documentation et limites mises à jour

## P5 · Distribution

Ajouter démarrage optionnel, raccourci configurable, exclusion de dossiers et cache LRU invalidé par date et taille.

**Validation** — Désinstallation sans raccourci résiduel. Mesurer p95 sous 150 ms à chaud pour 64 Kio locaux.

- [ ] Métier et cas d’erreur testés
- [ ] Parcours intégré et accessible au clavier
- [ ] Documentation et limites mises à jour
