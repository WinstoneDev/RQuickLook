# Sécurité · RQuickLook

Les extensions mentent. Interdire l’exécution des fichiers et le rendu HTML actif. Éviter de réveiller un fichier cloud à la demande sans accord.

Aucun audit externe n’a été réalisé. Signaler une faille en privé par [ce formulaire](https://github.com/WinstoneDev/RQuickLook/security/advisories/new), jamais dans un ticket public. Fournir version, environnement, reproduction synthétique et impact sans joindre de données privées.

## Vérifier un téléchargement

Les fichiers sont compilés par GitHub Actions depuis l’étiquette publiée.

~~~powershell
Get-FileHash .\RQuickLook-0.2.1-setup-x64.exe   # comparer à SHA256SUMS.txt
gh attestation verify .\RQuickLook-0.2.1-setup-x64.exe --repo WinstoneDev/RQuickLook
~~~

## Ce qui est en place

- Le noyau interdit le code `unsafe`. Il traite texte, en-têtes, sommaires ZIP et réponses du décodeur.
- Images, PDF et vignettes sont décodés dans un processus jetable : intégrité basse, privilèges retirés, 768 Mio, dix secondes, aucun processus enfant, deux poignées héritées (le fichier en lecture et la sortie).
- L’hôte traite la réponse de ce processus comme hostile et borne les tailles avant d’allouer.
- `rquicklook-host --self-test` vérifie ces restrictions sur la machine.
- Aucun accès réseau, aucune ouverture du fichier par son application, aucun moteur HTML.
- Les caractères qui inversent le sens de lecture sont neutralisés dans les noms et les textes.

## Limites connues

- L’intégrité basse empêche l’écriture, pas la lecture : un décodeur compromis pourrait lire d’autres fichiers de l’utilisateur. Un AppContainer irait plus loin.
- Les vignettes passent par les extensions du Shell installées, dont certaines s’exécutent hors du bac à sable, comme dans l’Explorateur.
- Le crochet clavier voit passer les frappes de la session. Il ne conserve que l’instant de la dernière lettre et ne transmet rien. Les fenêtres lancées en administrateur lui échappent.
- L’exécutable n’est pas signé.
