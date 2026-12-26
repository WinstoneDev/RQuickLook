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

## Un processus par décodage

Un processus neuf coûte environ 20 ms et ne garde aucun état d’un fichier à l’autre. Un processus conservé serait plus rapide mais un fichier hostile pourrait influencer le suivant.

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
