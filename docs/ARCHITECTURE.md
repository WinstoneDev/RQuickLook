# Architecture de RQuickLook

## Contrat

Selection {generation, path, editable, monitor} → Preview {generation, kind, truncated, payload}. Le chemin reste côté natif. Le navigateur de démonstration utilise uniquement les fichiers choisis.

Deux champs s’y ajoutent : `Selection.window` pour rendre le focus, `Preview.details` pour le nom, la taille et la date.

## Parcours d’une touche

~~~text
keyboard (thread du crochet)  Toggle
   → window (thread d’interface)  Session::apply → Resolve{génération}
   → explorer (thread COM)        Selection → Load{Request}
   → thread de chargement         Engine → fournisseur → [processus isolé]
   → window                       Loaded{génération} → Present
~~~

Chaque demande porte une génération. Le réducteur ignore toute réponse qui n’est pas la dernière attendue, donc aucun verrou ne protège l’ordre d’arrivée.

## Noyau (`src/*.rs`, sans `unsafe`, testé partout)

| Module | Rôle |
| --- | --- |
| selection, preview | Contrat, port `SelectionSource`, faux fournisseur |
| session | Réducteur pur : fermé, chargement, visible, échec |
| keys | Sort de chaque touche selon ce qui a le focus |
| provider | Port `PreviewProvider`, budget, annulation, port `Decoder` |
| sniff, text, archive, highlight | Lecture des contenus |
| layout, marking, search | Découpage du texte, géométrie, zoom, sélection, recherche |
| lang | Langue courante ; chaque texte porte ses deux versions |
| cache, config, wire | LRU, configuration versionnée, échange avec le processus isolé |

## Hôte Windows (`src/host`)

| Module | Rôle |
| --- | --- |
| window | Messages, exécution des effets, commandes |
| content, paint | Vues et primitives Direct2D |
| explorer, keyboard | Sélection par COM, crochet clavier |
| sandbox, worker, selftest | Processus restreint, décodage, contrôle du confinement |
| tray, install, clipboard, accessibility | Zone de notification, installation, copie, UI Automation |

`src/main.rs` reste l’outil de diagnostic multiplateforme : statut 0 ou 2.

## Règles

- Une nouvelle règle va dans le noyau avec son test. L’hôte ne fait que traduire.
- Un nouveau format binaire se décode dans `worker`, jamais dans l’hôte.
- L’hôte n’appelle rien de bloquant sur le thread d’interface ni dans le crochet.
- Avant de changer de stack, consigner besoin, mesures, coût et marche arrière dans DECISIONS.md.
- Pour un échange avec un autre projet, versionner le format et tester l’absence du pair.
