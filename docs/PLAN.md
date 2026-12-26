# RQuickLook · Feuille de route

Explorateur Windows 11 → sélection unique → Espace → aperçu centré sur le bon écran. Les flèches suivent la sélection et Échap restitue le focus. Ne jamais interrompre le renommage.

## P1 · Sélection

Créer SelectionSource avec fenêtre active, mode édition et chemin. Écrire un faux fournisseur et un réducteur fermé / chargement / visible.

**Validation** — Une réponse A après B est ignorée. Espace dans un champ texte reste natif.

- [x] Métier et cas d’erreur testés
- [x] Parcours intégré et accessible au clavier
- [x] Documentation et limites mises à jour

**État** — Livré. 17 tests de comportement dans tests/session.rs, F2 puis Espace vérifié dans l’Explorateur.

## P2 · Fenêtre

Implémenter un hôte Windows et un adaptateur Shell COM sur thread dédié. Observer la sélection sans lire le presse-papiers.

**Validation** — Tester bureau, onglets de l’Explorateur, double écran 150 %, disparition de la cible.

- [x] Métier et cas d’erreur testés
- [ ] Parcours intégré et accessible au clavier
- [x] Documentation et limites mises à jour

**État** — Livré sauf double écran : bureau, onglets et disparition de la cible vérifiés à 200 %. Le centrage sur un second écran à 150 % n’est testé que par calcul, faute de matériel.

## P3 · Rendu

Créer PreviewProvider avec probe, budget et cancel. Séparer décodage bitmap, texte UTF-8/16 et métadonnées.

**Validation** — Une image démesurée passe en fiche informative. Aucune macro ni ressource distante.

- [x] Métier et cas d’erreur testés
- [x] Parcours intégré et accessible au clavier
- [x] Documentation et limites mises à jour

**État** — Livré. Aucun moteur HTML ni macro dans l’hôte.

## P4 · Documents

Isoler PDF et miniatures dans un processus limité. Ajouter zoom, page, rotation, thème et surlignage du code.

**Validation** — PDF corrompu et archive récursive ne ferment pas l’hôte.

- [x] Métier et cas d’erreur testés
- [x] Parcours intégré et accessible au clavier
- [x] Documentation et limites mises à jour

**État** — Livré. Coloration approximative par choix. Voir les limites dans HANDOFF.md.

## P5 · Distribution

Ajouter démarrage optionnel, raccourci configurable, exclusion de dossiers et cache LRU invalidé par date et taille.

**Validation** — Désinstallation sans raccourci résiduel. Mesurer p95 sous 150 ms à chaud pour 64 Kio locaux.

- [x] Métier et cas d’erreur testés
- [x] Parcours intégré et accessible au clavier
- [x] Documentation et limites mises à jour

**État** — Livré. Désinstallation testée dans une racine jetable. p95 de 54 ms pour 64 Kio.
