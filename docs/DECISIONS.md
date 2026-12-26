# Décisions

## Hôte natif plutôt que Tauri 2

**Choix** : Win32, Direct2D et DirectWrite. **Raisons** : aucun moteur HTML, donc ni script ni ressource distante possibles, et un résident à 2 Mio. **Coût** : l’interface est dessinée à la main, accessibilité comprise. **Non fait** : aucun prototype Tauri n’a été mesuré ; le choix repose sur la suppression du moteur HTML et sur les mesures de l’hôte natif. **Marche arrière** : `session`, `provider` et `layout` ignorent la technologie d’affichage.

## Rendu logiciel

Direct2D en mode logiciel, mesuré contre le mode matériel (mémoire privée, écran 2880 × 1800) :

| Contenu | Logiciel | Matériel |
| --- | --- | --- |
| Texte | 37 Mio | 46 Mio |
| Image 2400 × 1600 | 57 Mio | 91 Mio |

La fluidité du zoom sur de très grands écrans n’a pas été comparée. Une constante dans `paint.rs` suffit pour changer.

Une vidéo fait exception et passe par la carte graphique. Mesures à 60 images/s, vidéo 1400 × 756, part d’un cœur pour l’hôte :

| Fenêtre | Logiciel | Matériel |
| --- | --- | --- |
| Taille réelle | 28 % | 15 % |
| Plein écran | 144 % | 12 % |

Coût : environ 40 Mio et 250 ms à l’ouverture.

## Vidéo par Media Foundation

**Choix** : `IMFMediaEngine` dans l’AppContainer, images copiées dans une mémoire partagée. **Raisons** : codecs et synchronisation du son fournis par Windows, aucun décodeur à livrer, et un fichier hostile reste confiné. **Coût** : une copie par image ; `mfplat.dll` manque aux éditions N, d’où son chargement différé. **Écarté** : partager une texture entre les deux processus, plus rapide mais ouvrant au processus isolé un accès au pilote graphique de l’hôte.

## Texte des PDF par reconnaissance

**Choix** : `Windows.Media.Ocr` sur l’image de la page, dans l’AppContainer. **Raisons** : `Windows.Data.Pdf` ne donne pas le texte ; un lecteur de PDF complet (PDFium, 5 Mio environ) serait une dépendance lourde et une surface d’attaque de plus. La reconnaissance lit aussi les pages numérisées. **Coût** : des erreurs possibles et une demi-seconde environ, après l’affichage et sans le retarder. **Marche arrière** : `Decoder::words` est le seul point de contact.

## Boîtes « Ouvrir »

Ces boîtes n’offrent pas l’interface COM de l’Explorateur. Injecter du code dans l’application est exclu : le dossier vient donc de la barre d’adresse et le nom de l’élément sélectionné, puis le fichier est cherché sur le disque. En cas de doute, aucun fichier n’est choisi.

## Mise à jour automatique

L’adresse `releases/latest` redirige vers la version : ni API, ni jeton, ni JSON. WinHTTP évite une pile réseau embarquée. L’installateur Inno Setup déjà testé fait le remplacement et rouvre l’application, même après un échec. Une version tentée n’est pas reproposée avant trois jours, sinon un échec tournerait en boucle. **Limite assumée** : sans certificat, la confiance repose sur HTTPS et le compte GitHub du projet.

## Un processus par décodage

Un processus neuf coûte environ 20 ms et ne garde aucun état d’un fichier à l’autre. Un processus conservé serait plus rapide mais un fichier hostile pourrait influencer le suivant.

## AppContainer pour les images et les PDF

L’intégrité basse seule laissait un décodeur compromis lire les fichiers de l’utilisateur et joindre le réseau ; `--self-test` l’a confirmé avant le changement. Coût mesuré : environ 4 ms par image et 28 ms par PDF. Windows exige un profil enregistré, créé au premier décodage, sans donnée utile : il est recréé s’il manque et supprimé par `--clean`, qu’appelle le désinstalleur.

## Couleur unique du texte sélectionné

Aucun fond assez visible ne gardait un contraste de 4,5 avec toutes les couleurs syntaxiques. Le texte sélectionné prend donc une seule couleur, ce qui convient aussi au contraste élevé.

## Deux langues sans dépendance

`tr(français, anglais)` là où le texte sert : pas de fichier de traduction à charger, et l’oubli d’une langue ne compile pas. La langue est la seule donnée globale du noyau ; elle ne change aucun résultat, seulement les textes. Au-delà de deux ou trois langues, passer à des catalogues.

## Crochet clavier

Seul moyen d’intercepter Espace sans injecter de code dans l’Explorateur. La touche n’est retenue que si une liste de fichiers a le focus ; tout doute la laisse native. Une lettre tapée dans la seconde précédente la laisse aussi native, pour la recherche par nom.

## Configuration en texte versionné

`clé = valeur`, sans dépendance. Une version future reste lisible : les lignes inconnues sont conservées. Écriture à côté puis renommage, sauvegarde `.bak`, fichier illisible mis de côté en `.corrupt`.

## Installateurs

Inno Setup 6 : assistant classique, une installation par utilisateur, licence libre, absent de l’application. Un fichier par architecture garde des téléchargements de 3 Mio. L’intégration continue installe une version figée et vérifiée par empreinte. Le runtime C est lié dans l’exécutable (`.cargo/config.toml`), donc rien d’autre à installer.

`--install` reste disponible pour la version portable et refuse d’agir sur une copie gérée par l’installateur.

## Dépendances

| Paquet | Fonction | Licence | Coût |
| --- | --- | --- | --- |
| windows 0.62, windows-core, windows-future, windows-numerics | Déclarations des API Windows, maintenues par Microsoft | MIT ou Apache-2.0 | Compilation ; seul le code utilisé est lié |
| winresource 0.1 (compilation) | Icône, version, manifeste | MIT | Absent de l’exécutable |

Le noyau n’a aucune dépendance. `windows` 0.62 est retenu plutôt que 0.101, plus récent : migration à prévoir dans un lot séparé.
