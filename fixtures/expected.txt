# RQuickLook · Aperçu instantané

Explorateur Windows 11 → sélection unique → Espace → aperçu centré sur le bon écran. Les flèches suivent la sélection et Échap restitue le focus. Ne jamais interrompre le renommage.

## Essayer la version 0.1

Ouvrir demo/index.html dans Edge ou Chrome récent. Aucun serveur requis. Les entrées disparaissent au rechargement. Utiliser des exemples non sensibles. Le prototype JS et le moteur Rust fonctionnent séparément. La connexion à une interface de production reste à faire.

Avec Rust stable récent et les outils de compilation de la plateforme, depuis la racine extraite :

~~~sh
cargo test --locked --offline
cargo run --locked -- README.md
cargo run --locked -- --help
cargo build --release --locked
~~~

Selection {generation, path, editable, monitor} → Preview {generation, kind, truncated, payload}. Le chemin reste côté natif. Le navigateur de démonstration utilise uniquement les fichiers choisis.

## Reprendre le développement

Donner le dossier entier à l’agent et coller PROMPT-IA.md. AGENTS.md fixe le cadre. docs/PLAN.md détaille les cinq lots et leurs critères. Le code actuel couvre seulement les fonctions de src/lib.rs et la démo. Aucun service en arrière-plan ni installation automatique.

Licence MIT proposée. Vérifier la titularité et le nom du projet avant publication.
