# Participer

Merci de votre intérêt. Les tickets et propositions sont bienvenus en français ou en anglais.

## Signaler un problème

Utiliser un [modèle de ticket](https://github.com/WinstoneDev/RQuickLook/issues/new/choose). Ne joindre que des fichiers synthétiques, jamais de données privées. Pour une faille, suivre [SECURITY.md](SECURITY.md).

## Proposer une modification

1. Ouvrir un ticket avant un changement important.
2. Écrire d’abord un test qui échoue, puis la correction.
3. Placer les règles dans le noyau (`src/*.rs`, sans `unsafe`) et garder `src/host` pour les appels Windows. Voir [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
4. Décoder tout nouveau format binaire dans le processus isolé.
5. Justifier une nouvelle dépendance dans [docs/DECISIONS.md](docs/DECISIONS.md).

Avant d’envoyer :

~~~sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node --test demo/app.test.js
~~~

Pour un changement visible, refaire les scénarios concernés de [docs/RECETTE.md](docs/RECETTE.md) et joindre une capture. Si README.md change, recopier son contenu dans `fixtures/expected.txt` : un test compare les deux.

## Publier une version

1. Mettre à jour `version` dans Cargo.toml, lancer `cargo check`, compléter CHANGELOG.md.
2. Pousser l’étiquette `vX.Y.Z`. Elle doit correspondre à Cargo.toml.
3. Le flux *Release* compile, installe et désinstalle chaque architecture, puis publie les fichiers avec leurs empreintes.
