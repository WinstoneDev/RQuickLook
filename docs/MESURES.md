# Mesures · 26 décembre 2026

Windows 11 (26300), Intel Core Ultra 7 258V, 32 Gio, écran 2880 × 1800 à 200 %, version release. Durée entre l’appui sur Espace et la fin du dessin, lecture de la sélection dans l’Explorateur comprise. 30 répétitions, sans erreur.

| Contenu | Médiane | p95 | Maximum |
| --- | --- | --- | --- |
| Texte 64 Kio | 34 ms | 54 ms | 72 ms |
| Texte 1 Mio | 38 ms | 85 ms | 114 ms |
| Image 2400 × 1600 | 18 ms | 31 ms | 99 ms |
| PDF de 3 pages | 17 ms | 25 ms | 310 ms |

Coût de l’AppContainer (0.3.0), avec `--preview`, lancement compris, médiane de 8 ouvertures :

| Fichier | 0.2.1 | 0.3.0 |
| --- | --- | --- |
| PNG 600 × 400 | 63 ms | 68 ms |
| JPEG 3840 × 2400 | 140 ms | 140 ms |
| PDF de 3 pages | 285 ms | 313 ms |

Dans le premier tableau, le maximum correspond en général à la première ouverture, sans cache. Première ouverture après lancement de l’application (une seule mesure) : 175 ms.

| État | Mémoire privée |
| --- | --- |
| Résident, avant tout aperçu | 2,2 Mio |
| Texte affiché | 34 à 37 Mio |
| Image 2400 × 1600 affichée | 57 Mio |
| Masqué juste après une image, cache plein | 99 Mio |
| Une minute après la fermeture | 4,3 Mio |

Le processus isolé n’est pas compté : il vit quelques dizaines de millisecondes.

## Reproduire

`rquicklook-host --trace latences.txt` ajoute une durée par ouverture, sans nom de fichier.
