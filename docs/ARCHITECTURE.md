# Architecture proposée pour RQuickLook

## Contrat cible

Selection {generation, path, editable, monitor} → Preview {generation, kind, truncated, payload}. Le chemin reste côté natif. Le navigateur de démonstration utilise uniquement les fichiers choisis.

Le noyau est une bibliothèque Rust sans dépendance tierce. src/main.rs traduit les arguments en appel à run puis fournit un statut 0 ou 2. Garder ce client comme outil de diagnostic. Extraire des types métier et des erreurs typées avant tout formatage. Préserver les exemples actuels avec des tests de régression.

## Découpage cible

- domain contient règles et types, sans accès implicite au réseau, au disque ou à l’horloge.
- application orchestre les cas d’usage, l’annulation et les ports injectables. Premier cas à implémenter — Créer SelectionSource avec fenêtre active, mode édition et chemin. Écrire un faux fournisseur et un réducteur fermé / chargement / visible.
- adapters porte les entrées/sorties. Privilégier un adaptateur Windows natif derrière une interface Rust et un faux pour les tests Linux. Comparer un hôte léger natif et Tauri 2 sur le temps de démarrage et le focus.
- UI présente un état explicite vide, en cours, prêt ou en erreur. Remplacer les calculs JS de démonstration par des commandes typées vers le domaine. Ne jamais exposer de commande shell arbitraire.

## Évolution

Implémenter un hôte Windows et un adaptateur Shell COM sur thread dédié. Observer la sélection sans lire le presse-papiers.

Avant de changer de stack, consigner le besoin, les solutions mesurées, le coût de maintenance et la marche arrière. Conserver un fonctionnement autonome sans compte commun. Pour un échange avec un autre projet, versionner le format et tester l’absence du pair.
