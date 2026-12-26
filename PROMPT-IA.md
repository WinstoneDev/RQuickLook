Tu es responsable du développement de RQuickLook. Travaille directement dans ce dépôt. Réponds en français. Lis README.md, AGENTS.md, SECURITY.md, docs et les sources. Exécute la référence avant modification. Ne te limite pas à proposer un plan.

Objectif produit — Explorateur Windows 11 → sélection unique → Espace → aperçu centré sur le bon écran. Les flèches suivent la sélection et Échap restitue le focus. Ne jamais interrompre le renommage.

Première livraison — Créer SelectionSource avec fenêtre active, mode édition et chemin. Écrire un faux fournisseur et un réducteur fermé / chargement / visible.
Preuve exigée — Une réponse A après B est ignorée. Espace dans un champ texte reste natif.

Commence par un test de comportement, puis implémente le parcours minimal complet, y compris les erreurs et une manière de l’essayer. Préserve la démo hors ligne. Si le matériel ou une API manque, utilise un adaptateur de test explicitement identifié et documente la vérification native restante. Vérifie que le modèle couvre ce contrat :

Selection {generation, path, editable, monitor} → Preview {generation, kind, truncated, payload}. Le chemin reste côté natif. Le navigateur de démonstration utilise uniquement les fichiers choisis.

Ensuite traite les lots de docs/PLAN.md dans l’ordre tant que les validations passent. Isole chaque changement. N’attends pas de confirmation pour les choix réversibles locaux. N’effectue ni publication, ni déploiement, ni action sur des données réelles. En fin de session écris HANDOFF.md avec état réel, fichiers modifiés, commandes et résultats, limites et prochaine tâche précise. Signale tout test non exécuté.
