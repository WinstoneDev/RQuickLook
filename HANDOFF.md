# Reprise · 26 décembre 2026

## État réel

Les cinq lots de docs/PLAN.md sont implémentés en version 0.2.0. L’application fonctionne dans l’Explorateur Windows 11. Un point de validation de P2 reste ouvert : le double écran à 150 %.

## Commandes et résultats

| Commande | Résultat |
| --- | --- |
| `cargo fmt --check` | conforme |
| `cargo clippy --locked --all-targets -- -D warnings` | aucun avertissement |
| `cargo test --locked` | 60 réussis, 0 échec, en x64 et en x86 |
| `scripts/test-setup.ps1` | installation, mise à jour et désinstallation réussies en x64 et x86 |
| `node --check demo/app.js` | conforme |
| `node --test demo/app.test.js` | 3 réussis |
| `rquicklook-host --self-test` | confinement vérifié |

Le parcours natif a été joué par script sur des fichiers synthétiques. La liste est dans docs/RECETTE.md, les chiffres dans docs/MESURES.md.

## Fichiers

- Nouveau : `src/*.rs` du noyau (sauf `lib.rs` et `main.rs`), `src/host/`, `build.rs`, `assets/`, tests hors `domain.rs`, `docs/DECISIONS.md`, `docs/MESURES.md`.
- Réécrit : `src/lib.rs` (mêmes fonctions `preview` et `run`), `README.md` et sa copie `fixtures/expected.txt`, `SECURITY.md`, `docs/ARCHITECTURE.md`.
- Corrigé : `demo/app.js`, qui retenait Espace sur les boutons et les champs.
- Inchangé : `src/main.rs`, `tests/domain.rs`, `AGENTS.md`, `PROMPT-IA.md`, `LICENSE`.

## Non exécuté

- Double écran et changement d’échelle entre écrans.
- Lecteur d’écran réel et contraste élevé. Seule la lecture par UI Automation a été contrôlée.
- Menu de la zone de notification à la souris.
- Redémarrage de Windows avec le démarrage automatique : seule la valeur du registre est contrôlée.
- Windows 10.
- Vrai fichier OneDrive : l’attribut a été simulé avec `attrib +O`.
- Vignettes de documents Office. Une vidéo a donné une image blanche, identique hors du bac à sable.

## Limites et compromis

- Le texte ne peut être ni sélectionné, ni copié, ni recherché.
- GIF : première image. Couleurs : profils ICC ignorés.
- Au-delà de 1 Mio, seul le début d’un texte s’affiche.
- La boîte « Ouvrir un fichier » des applications n’est pas prise en charge.
- Après une désinstallation lancée par le programme installé, une copie `.old` reste dans `%TEMP%` : un programme actif ne peut pas s’effacer.
- Sécurité : voir les limites de SECURITY.md.

## Prochaine tâche

Valider le second écran à 150 %, puis lot P6 : sélection et copie du texte. Commencer dans `src/layout.rs` par une fonction pure qui convertit un point en position de texte, avec ses tests (tabulations, caractères larges, lignes repliées), avant de toucher à `src/host/content.rs`.

Publication : voir CONTRIBUTING.md. L’état de la CI fait foi pour ARM64 et Linux.

Ensuite : AppContainer pour le processus isolé, première ouverture à froid (175 ms), signature de l’exécutable.
