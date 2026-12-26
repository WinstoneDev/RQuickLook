
### Quel fichier choisir ?

| Ordinateur | Installateur | Sans installation |
| --- | --- | --- |
| La plupart des PC (Intel, AMD) | `setup-x64.exe` | `portable-x64.zip` |
| PC ARM (Snapdragon) | `setup-arm64.exe` | `portable-arm64.zip` |
| Windows 10 en 32 bits | `setup-x86.exe` | `portable-x86.zip` |

L’exécutable n’est pas signé : Windows SmartScreen peut afficher un avertissement. Empreintes dans `SHA256SUMS.txt`. Vérifier la provenance : `gh attestation verify FICHIER --repo WinstoneDev/RQuickLook`.
