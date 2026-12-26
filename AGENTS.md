# RQuickLook

- Travailler par lot validable. Conserver les changements locaux existants et la compatibilité des exemples.
- Exécuter cargo fmt --check, cargo test --locked et node --check demo/app.js. Vérifier aussi manuellement tout parcours visuel modifié.
- Garder le noyau déterministe et les frontières testables. Justifier chaque dépendance par une fonction, une licence et un coût.
- Les extensions mentent. Interdire l’exécution des fichiers et le rendu HTML actif. Éviter de réveiller un fichier cloud à la demande sans accord.
- Toute nouvelle donnée persistante nécessite une stratégie de migration et de récupération. Ne pas enregistrer d’identifiants ou de données personnelles dans Git.
- Ajouter un test qui échoue avant chaque correction. Documenter les compromis et le prochain lot dans HANDOFF.md.
