# Recette de RQuickLook

## Référence CLI

Entrée README.md. Résultat attendu dans fixtures/expected.txt sur une extraction propre. Sans arguments, attendre le code 2. Pour la démo, vérifier les libellés, la navigation au clavier, le zoom 200 %, les valeurs vides et la réinitialisation après rechargement.

## Scénarios

Automatisés par `cargo test --locked` :

- [x] Sélection — Une réponse A après B est ignorée. Espace dans un champ texte reste natif.
- [x] Rendu — Une image démesurée passe en fiche informative. Aucune macro ni ressource distante.
- [x] Documents — PDF corrompu et archive récursive ne ferment pas l’hôte.
- [x] Distribution — Désinstallation sans raccourci résiduel.

À refaire à la main avant une version, sur des fichiers synthétiques :

- [x] Espace, trois flèches, Échap dans un dossier. L’Explorateur garde le focus.
- [x] F2 puis Espace : aucun aperçu ne s’ouvre.
- [x] Une lettre puis Espace aussitôt : recherche par nom, aucun aperçu.
- [x] Activer l’aperçu, puis Échap : le focus revient à la fenêtre source.
- [x] Deux onglets : l’aperçu correspond à l’onglet affiché.
- [x] Fichier du bureau. Fermeture de l’Explorateur pendant l’aperçu.
- [x] Raccourci personnalisé. Dossier exclu.
- [x] Texte : glisser, double-clic, triple-clic, Maj + clic, défilement automatique, Ctrl+A et Ctrl+C.
- [x] Ctrl+F : casse, espaces, retour arrière, émoji, aucun résultat, F3. Échap ferme la barre, puis l’aperçu.
- [x] Langue : bascule depuis le menu dans les deux sens, choix conservé, fiches et erreurs traduites.
- [x] Vidéo : lecture, pause, déplacement, fin, plein écran, vidéo pivotée. Son mesuré en sortie, actif puis coupé.
- [x] Vitesse, volume, sous-titres. Sons WAV, MP3, M4A et FLAC.
- [x] GIF animé : images partielles, transparence, pause.
- [x] PDF : glisser sur des mots, Ctrl+A, page pivotée, changement de page.
- [x] Maj + flèches, avec et sans Ctrl, défilement compris.
- [x] Mise à jour : lancer le workflow « Mise à jour automatique » après la publication.
- [x] Dans le conteneur : PNG, JPEG, BMP, GIF, TIFF, WebP, HEIC, AVIF et PDF.
- [ ] Second écran à 150 % : centrage et netteté.
- [x] Contraste élevé. Attention : le quitter recharge le thème enregistré, fond d’écran compris ; noter le fond avant.
- [x] Menu de la zone de notification : chaque option, dans les deux langues.
- [ ] Écoute avec un vrai lecteur d’écran.
- [ ] Espace dans une boîte « Ouvrir ».
- [ ] Démarrage après une vraie ouverture de session.
- [ ] Véritable fichier OneDrive en ligne uniquement.

## Mesures

Compiler en release. Noter OS, CPU, mémoire et taille du jeu de données. Séparer démarrage à froid et 30 répétitions à chaud. Rapporter médiane, p95, mémoire maximale et erreurs.

Résultats dans MESURES.md.
