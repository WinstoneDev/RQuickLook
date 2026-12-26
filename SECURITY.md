# Sécurité · RQuickLook

Les extensions mentent. Interdire l’exécution des fichiers et le rendu HTML actif. Éviter de réveiller un fichier cloud à la demande sans accord.

Aucun audit externe n’a été réalisé. Signaler une faille en privé par [ce formulaire](https://github.com/WinstoneDev/RQuickLook/security/advisories/new), jamais dans un ticket public. Fournir version, environnement, reproduction synthétique et impact sans joindre de données privées.

## Vérifier un téléchargement

Les fichiers sont compilés par GitHub Actions depuis l’étiquette publiée.

~~~powershell
Get-FileHash .\RQuickLook-0.7.0-setup-x64.exe   # comparer à SHA256SUMS.txt
gh attestation verify .\RQuickLook-0.7.0-setup-x64.exe --repo WinstoneDev/RQuickLook
~~~

## Ce qui est en place

- Le noyau interdit le code `unsafe`. Il traite texte, en-têtes, sommaires ZIP et réponses du décodeur.
- Images, PDF et vignettes sont décodés dans un processus jetable : intégrité basse, privilèges retirés, 768 Mio, dix secondes, aucun processus enfant, deux poignées héritées (le fichier en lecture et la sortie).
- Pour les images et les PDF, ce processus vit dans un AppContainer sans capacité : ni fichiers de l’utilisateur, ni réseau.
- L’hôte traite la réponse de ce processus comme hostile et borne les tailles avant d’allouer.
- `rquicklook-host --self-test` vérifie ces restrictions sur la machine.
- La reconnaissance du texte des PDF se fait dans ce même conteneur, sans réseau.
- Les vidéos, les sons et les GIF animés sont lus dans le même conteneur, avec deux poignées de plus (mémoire d’images et commandes) et 2 Gio au plus. Ce processus vit le temps de l’aperçu.
- Mises à jour : seul `github.com` est contacté, en HTTPS, sans cookie ni donnée sur l’utilisateur. L’installateur n’est lancé que si son empreinte SHA-256 est celle publiée avec la version. `updates = off` supprime toute connexion.
- Aucun autre accès réseau, aucune ouverture du fichier par son application, aucun moteur HTML.
- Les caractères qui inversent le sens de lecture sont neutralisés dans les noms et les textes.

## Limites connues

- Si Windows refuse de lancer le conteneur, le décodage se replie sur l’intégrité basse seule : écriture refusée, mais lecture et réseau possibles. `--self-test` échoue alors.
- Un décodeur compromis pourrait écrire dans le dossier propre au conteneur (`%LOCALAPPDATA%\Packages\RQuickLook.Decoder`). L’application n’y lit rien.
- Les vignettes (Office, vidéos au codec absent) restent hors du conteneur, à intégrité basse, car leurs extensions ouvrent elles-mêmes le fichier. Elles passent par les extensions du Shell installées, dont certaines s’exécutent hors du bac à sable, comme dans l’Explorateur.
- Le presse-papiers n’est écrit que par une copie explicite. Il n’est jamais lu.
- Le crochet clavier voit passer les frappes de la session. Il ne conserve que l’instant de la dernière lettre et ne transmet rien. Les fenêtres lancées en administrateur lui échappent.
- L’exécutable n’est pas signé. L’empreinte d’une mise à jour vient du même endroit que le fichier : elle détecte un téléchargement abîmé, pas une prise de contrôle du compte GitHub du projet.
